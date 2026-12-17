package dev.saturn.client;

import org.json.JSONArray;
import org.json.JSONObject;
import java.io.File;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;

/**
 * The command that starts a Java version of the game.
 *
 * Every Java profile says for itself how it is run: which class holds `main`, which jars
 * go on the classpath and in what order, which natives to point `java.library.path` at,
 * which asset index to hand the game, and what arguments to pass - and the arguments
 * depend on rules about the operating system and on which features the launcher claims to
 * support. Mojang's own launcher reads all of this out of the version file rather than
 * hard-coding a command per release, and so does this: a version that changes how it
 * starts needs a newer file here, not a new build of the launcher.
 *
 * Three shapes have to be understood, because old versions still use the oldest one.
 * Before 1.13 the game arguments are a single string, `minecraftArguments`, with `${...}`
 * placeholders. From 1.13 they are `arguments.game` and `arguments.jvm`, arrays whose
 * entries are either a string or an object with a `rules` list and the value under
 * `value`. And a loader profile - Fabric, Quilt, Forge - carries `inheritsFrom`: it names
 * its own main class and its own libraries and defers everything else to the vanilla
 * version underneath. All three are read here, and the chain is folded so a loader
 * profile launches with its parent's asset index, natives and client jar.
 *
 * What this file does NOT do is provide a Java runtime. Android has none: the game needs
 * one downloaded per architecture, and LWJGL's desktop OpenGL calls need a translation
 * layer under them. That is what PojavLauncher and its forks spend most of their code on,
 * and it is why `command()` here takes the runtime's path rather than assuming one.
 */
public final class JavaLaunch {

    /** What a run needs to know that the version file cannot say. */
    public static final class Settings {
        public String java;
        public String player = "Player";
        public String uuid = "00000000-0000-0000-0000-000000000000";
        /** Offline on purpose: an assembled command has to run even with no account. */
        public String accessToken = "0";
        public String clientId = "";
        public String xboxToken = "";
        public String userType = "legacy";
        public String versionType = "release";
        public String launcherName = "Saturn";
        public String launcherVersion = "1.0";
        public long maxMemoryMb = 1024;
        /** Where this profile's saves live; empty means the launcher's own instances folder. */
        public String gameDir = "";
        /**
         * A folder of Android-built LWJGL libraries, which the game is told to look in
         * before it tries to unpack anything from its own jars. Empty means it uses the
         * natives in the jars - which on Android are Linux ones that cannot be loaded.
         */
        public String libraryPath = "";
        /**
         * The folder holding an Android-built `libjnidispatch.so`. The game loads JNA
         * before it does anything else, and the jar it ships has only desktop builds of
         * that library, so without this the start dies in JNA's own loader.
         */
        public String jnaPath = "";
        /** Feature flags the game checks, e.g. isCustomResolution, hasSupportedGraphicsCarpet. */
        public final List<String> enabledFeatures = new ArrayList<>();

        public Settings(String java) {
            this.java = java;
        }
    }

    /** A version file that cannot be understood, with the reason a player can act on. */
    public static class LaunchException extends Exception {
        public LaunchException(String message) {
            super(message);
        }
    }

    private JavaLaunch() {
    }

    /**
     * The command line for one installed version, in the official folder layout.
     *
     * @param root the launcher's files folder, holding `versions`, `libraries`, `natives`
     *             and `assets` the way Mojang's launcher arranges them
     * @param id   the version's id, which is also its folder name
     */
    public static List<String> command(File root, String id, Settings settings)
            throws LaunchException, java.io.IOException {
        List<JSONObject> chain = chain(root, id, 0);
        Folders here = new Folders(root, id, chain, settings);
        if (settings.java == null || settings.java.isEmpty()) {
            throw new LaunchException("No Java runtime is set for this device.");
        }
        List<String> command = new ArrayList<>();
        command.add(settings.java);
        if (settings.maxMemoryMb > 0) {
            command.add("-Xmx" + settings.maxMemoryMb + "M");
        }
        if (!settings.libraryPath.isEmpty()) {
            // Before any of the version's own arguments: this is the difference between
            // the game loading a library built for bionic and trying to load the glibc one
            // it shipped in its jar, which it can never do here.
            command.add("-Dorg.lwjgl.librarypath=" + settings.libraryPath);
        }
        if (!settings.jnaPath.isEmpty()) {
            command.add("-Djna.boot.library.path=" + settings.jnaPath);
        }

        List<Object> jvm = arguments(chain, "jvm");
        if (jvm.isEmpty()) {
            // Pre-1.13 files carry no jvm arguments at all, so the classic ones are passed.
            command.add("-Djava.library.path=" + here.natives);
            command.add("-cp");
            command.add(here.classpath);
        }
        for (Object entry : jvm) {
            append(command, entry, settings, here);
        }

        // The version file aims LWJGL's native extraction and JNA's temp files at
        // ${natives_directory}, which is on shared storage - writable, but the linker
        // refuses to dlopen anything from there. Both are aimed back at the internal
        // folder the game's libraries already use, which the linker accepts.
        if (!settings.libraryPath.isEmpty()) {
            command.add("-Dorg.lwjgl.system.SharedLibraryExtractPath=" + settings.libraryPath);
            command.add("-Djna.tmpdir=" + settings.libraryPath);
        }

        String logging = logging(chain, root);
        if (logging != null) {
            command.add(logging);
        }
        command.add(mainClass(chain));
        for (Object entry : gameArguments(chain)) {
            append(command, entry, settings, here);
        }
        return command;
    }

    /**
     * The version file and every file it inherits from, oldest first.
     *
     * A loader profile is two files, and launching only the top one gives a classpath with
     * the loader on it and nothing else. The chain is kept as a list rather than folded
     * into a copy because the two kinds of entry merge in opposite directions: a loader's
     * libraries have to come before the game's, its arguments after.
     */
    static List<JSONObject> chain(File root, String id, int depth)
            throws LaunchException, java.io.IOException {
        if (depth > 7) {
            throw new LaunchException(id + " inherits from too many versions.");
        }
        JSONObject json = read(new File(new File(new File(root, "versions"), id), id + ".json"));
        List<JSONObject> files = new ArrayList<>();
        String parent = json.optString("inheritsFrom", "");
        if (!parent.isEmpty()) {
            files.addAll(chain(root, parent, depth + 1));
        }
        files.add(json);
        return files;
    }

    /** The first entry in a file, or the one the deepest file that says it wins. */
    private static JSONObject deepest(List<JSONObject> chain, String key) {
        for (int i = chain.size() - 1; i >= 0; i--) {
            JSONObject found = chain.get(i).optJSONObject(key);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    private static String deepestString(List<JSONObject> chain, String key) {
        for (int i = chain.size() - 1; i >= 0; i--) {
            String value = chain.get(i).optString(key, "");
            if (!value.isEmpty()) {
                return value;
            }
        }
        return "";
    }

    /**
     * The version of a library the version file asks for, as its maven coordinate says it.
     *
     * Needed because the Android build of a native has to match the Java library that will
     * call into it: JNA's archive is published per version, and the game's own file is the
     * only thing that knows which JNA it is shipping. A loader profile inherits the answer
     * from the version under it, so the whole chain is searched.
     */
    static String libraryVersion(List<JSONObject> chain, String coordinate) {
        for (int i = chain.size() - 1; i >= 0; i--) {
            JSONArray libraries = chain.get(i).optJSONArray("libraries");
            if (libraries == null) {
                continue;
            }
            for (int j = 0; j < libraries.length(); j++) {
                String name = libraries.optJSONObject(j) == null ? ""
                        : libraries.optJSONObject(j).optString("name", "");
                if (name.startsWith(coordinate + ":")) {
                    return name.substring(coordinate.length() + 1);
                }
            }
        }
        return "";
    }

    /**
     * The JNA version one installed version ships, for fetching its Android build.
     *
     * Reads the same files as `command()`, so it is asked before the command is built and
     * passed in as a setting rather than looked up twice.
     */
    public static String jnaVersion(File root, String id) throws LaunchException,
            java.io.IOException {
        return libraryVersion(chain(root, id, 0), "net.java.dev.jna:jna");
    }

    /**
     * The LWJGL version one installed version ships.
     *
     * LWJGL's native glue is checked against its own Java side, so a library built for
     * another version loads and then refuses: the game's crash report says `Incompatible
     * Java and native library versions detected` and names the function that is missing.
     * The version file is the only thing that knows which one is right.
     */
    public static String lwjglVersion(File root, String id) throws LaunchException,
            java.io.IOException {
        return libraryVersion(chain(root, id, 0), "org.lwjgl:lwjgl");
    }

    /** The class that holds `main`: the loader's when there is a loader, else the game's. */
    static String mainClass(List<JSONObject> chain) throws LaunchException {
        String main = deepestString(chain, "mainClass");
        if (main.isEmpty()) {
            throw new LaunchException("The version file has no main class.");
        }
        return main;
    }

    /**
     * The classpath, deepest-listed libraries first, in the order the files list them.
     *
     * Order matters more than it looks: a loader's classes have to precede the ones they
     * replace. The client jar is added under the name of the version that actually has the
     * download, which is the vanilla one for a loader profile.
     */
    static String classpath(File root, String id, List<JSONObject> chain) {
        LinkedHashSet<String> parts = new LinkedHashSet<>();
        for (int i = chain.size() - 1; i >= 0; i--) {
            JSONArray libraries = chain.get(i).optJSONArray("libraries");
            if (libraries == null) {
                continue;
            }
            for (int j = 0; j < libraries.length(); j++) {
                File jar = libraryJar(root, libraries.optJSONObject(j));
                if (jar != null) {
                    parts.add(jar.getAbsolutePath());
                }
            }
        }
        parts.add(clientJar(root, id, chain).getAbsolutePath());
        return String.join(File.pathSeparator, parts);
    }

    /** The game's own jar, which a loader profile does not carry and points back to. */
    static File clientJar(File root, String id, List<JSONObject> chain) {
        for (int i = chain.size() - 1; i >= 0; i--) {
            JSONObject downloads = chain.get(i).optJSONObject("downloads");
            if (downloads != null && downloads.has("client")) {
                String held = chain.get(i).optString("id", id);
                return new File(new File(new File(root, "versions"), held), held + ".jar");
            }
        }
        return new File(new File(new File(root, "versions"), id), id + ".jar");
    }

    /** One library's jar on this disk, or null when its rules say it is not for here. */
    static File libraryJar(File root, JSONObject library) {
        if (library == null || !runsHere(library)) {
            return null;
        }
        JSONObject artifact = library.optJSONObject("downloads") == null ? null
                : library.optJSONObject("downloads").optJSONObject("artifact");
        if (artifact != null) {
            String path = artifact.optString("path");
            if (!path.isEmpty()) {
                return new File(new File(root, "libraries"), path);
            }
        }
        // A library with no downloads block is named by its maven coordinate alone, which
        // is how every loader profile lists its own jar.
        String name = library.optString("name", "");
        return name.isEmpty() ? null
                : new File(new File(root, "libraries"), mavenPath(name));
    }

    /** `group:artifact:version` (and an optional classifier) to a maven repository path. */
    static String mavenPath(String coordinate) {
        String[] parts = coordinate.split(":");
        if (parts.length < 3) {
            return coordinate.replace(':', '/');
        }
        String file = parts[1] + '-' + parts[2];
        if (parts.length > 3) {
            file += '-' + parts[3];
        }
        return parts[0].replace('.', '/') + '/' + parts[1] + '/' + parts[2] + '/' + file + ".jar";
    }

    /** Where the natives for this run live, which older versions name per operating system. */
    static String natives(File root, String id, List<JSONObject> chain) {
        JSONObject map = deepest(chain, "natives");
        String key = map == null ? null
                : map.optString("android", map.optString("linux", null));
        File dir = new File(new File(new File(root, "versions"), id), "natives");
        return (key == null ? dir : new File(dir, key)).getAbsolutePath();
    }

    /** The `jvm` or `game` lists of the whole chain, parent's entries first. */
    static List<Object> arguments(List<JSONObject> chain, String which) {
        List<Object> out = new ArrayList<>();
        for (JSONObject file : chain) {
            JSONArray list = file.optJSONObject("arguments") == null ? null
                    : file.optJSONObject("arguments").optJSONArray(which);
            if (list == null) {
                continue;
            }
            for (int i = 0; i < list.length(); i++) {
                Object entry = list.opt(i);
                if (entry != null && entry != JSONObject.NULL) {
                    out.add(entry);
                }
            }
        }
        return out;
    }

    /** The game arguments, falling back to the pre-1.13 single string when there are none. */
    static List<Object> gameArguments(List<JSONObject> chain) {
        List<Object> out = arguments(chain, "game");
        if (!out.isEmpty()) {
            return out;
        }
        for (String piece : deepestString(chain, "minecraftArguments").split("\\s+")) {
            if (!piece.isEmpty()) {
                out.add(piece);
            }
        }
        return out;
    }

    /**
     * Add one entry of an arguments array to the command.
     *
     * A plain string is one argument. An object may carry one argument or a list of them,
     * and the list form is how a version passes several together when a rule holds, so
     * each element becomes its own argument rather than one joined string - an argument
     * joined with a space inside it is a thing the JVM then reads as a single value.
     */
    private static void append(List<String> command, Object entry, Settings settings,
            Folders here) {
        if (entry instanceof JSONObject) {
            JSONObject object = (JSONObject) entry;
            if (!allows(object.optJSONArray("rules"), settings)) {
                return;
            }
            entry = object.opt("value");
        }
        if (entry instanceof JSONArray) {
            JSONArray list = (JSONArray) entry;
            for (int i = 0; i < list.length(); i++) {
                command.add(substitute(list.optString(i), settings, here));
            }
            return;
        }
        if (entry instanceof String) {
            command.add(substitute((String) entry, settings, here));
        }
    }

    /** Whether a library's or an argument's rules let it run on this device. */
    static boolean allows(JSONArray rules, Settings settings) {
        return rules == null || allows(rules, settings, "android", "Android");
    }

    /**
     * Evaluate a rules list the way Mojang's launcher does.
     *
     * Rules are read in order and the first one that matches decides; no match means the
     * entry is not allowed. `allow` is the only action a real version file uses, but the
     * other is defined, so it is honoured rather than guessed at.
     */
    static boolean allows(JSONArray rules, Settings settings, String osName, String osVersion) {
        for (int i = 0; i < rules.length(); i++) {
            JSONObject rule = rules.optJSONObject(i);
            if (rule == null) {
                continue;
            }
            if (matches(rule.optJSONObject("features"), settings.enabledFeatures)
                    && matchesOs(rule.optJSONObject("os"), osName, osVersion)) {
                return !"disallow".equals(rule.optString("action", "allow"));
            }
        }
        return false;
    }

    /** A rule with no `os` block says nothing about the operating system, so it passes. */
    private static boolean matchesOs(JSONObject os, String name, String osVersion) {
        if (os == null) {
            return true;
        }
        String want = os.optString("name", "");
        if (!want.isEmpty() && !want.equals(name)
                && !("linux".equals(want) && "android".equals(name))) {
            return false;
        }
        String arch = os.optString("arch", "");
        if (!arch.isEmpty() && !arch.equals(System.getProperty("os.arch"))) {
            return false;
        }
        String pattern = os.optString("version", "");
        if (pattern.isEmpty()) {
            return true;
        }
        try {
            return osVersion.matches(pattern);
        } catch (java.util.regex.PatternSyntaxException malformed) {
            return false;
        }
    }

    /** Feature flags: a rule asks for one by name, and the launcher says whether it has it. */
    private static boolean matches(JSONObject features, List<String> enabled) {
        if (features == null) {
            return true;
        }
        java.util.Iterator<String> names = features.keys();
        while (names.hasNext()) {
            String key = names.next();
            if (features.optBoolean(key) != enabled.contains(key)) {
                return false;
            }
        }
        return true;
    }

    /** A library is for this device unless its rules say otherwise. */
    static boolean runsHere(JSONObject library) {
        JSONArray rules = library.optJSONArray("rules");
        return rules == null || allows(rules, new Settings(""));
    }

    /** The log4j configuration argument, when a version in the chain ships one. */
    private static String logging(List<JSONObject> chain, File root) {
        JSONObject client = deepest(chain, "logging");
        client = client == null ? null : client.optJSONObject("client");
        JSONObject file = client == null ? null : client.optJSONObject("file");
        if (file == null || client.optString("argument", "").isEmpty()) {
            return null;
        }
        String id = file.optString("id");
        if (id.isEmpty()) {
            return null;
        }
        return client.optString("argument").replace("${path}",
                new File(new File(root, "assets/log_configs"), id).getAbsolutePath());
    }

    /**
     * Where one launched version keeps its files, worked out once instead of per argument.
     *
     * Each of these used to be re-read for every argument the version passed, which meant
     * parsing the version file again for each one.
     */
    private static final class Folders {
        final String versionName;
        final String natives;
        final String assets;
        final String index;
        final String classpath;
        final String gameDir;

        Folders(File root, String id, List<JSONObject> chain, Settings settings) {
            this.versionName = id;
            this.natives = JavaLaunch.natives(root, id, chain);
            this.assets = new File(root, "assets").getAbsolutePath();
            this.classpath = JavaLaunch.classpath(root, id, chain);
            this.gameDir = settings.gameDir.isEmpty()
                    ? new File(root, "instances").getAbsolutePath() : settings.gameDir;
            JSONObject index = deepest(chain, "assetIndex");
            this.index = index == null ? "legacy" : index.optString("id", "legacy");
        }
    }

    /**
     * Fill in the placeholders a version file leaves for the launcher to answer.
     *
     * These are the launcher's own promises: who is playing, where the game's files are,
     * which asset index to read. Every one is filled, including from a setting the caller
     * left empty, because a `${...}` that reaches the game as text is read as a real value
     * - an unreplaced `${clientid}` becomes a client id that happens to look like a bug.
     */
    static String substitute(String text, Settings settings, Folders here) {
        String[][] pairs = {
            {"${auth_player_name}", settings.player},
            {"${version_name}", here.versionName},
            {"${game_directory}", here.gameDir},
            {"${assets_root}", here.assets},
            {"${game_assets}", here.assets},
            {"${assets_index_name}", here.index},
            {"${auth_uuid}", settings.uuid},
            {"${auth_access_token}", settings.accessToken},
            {"${auth_xuid}", settings.xboxToken},
            {"${clientid}", settings.clientId},
            {"${user_type}", settings.userType},
            {"${version_type}", settings.versionType},
            {"${natives_directory}", here.natives},
            {"${launcher_name}", settings.launcherName},
            {"${launcher_version}", settings.launcherVersion},
            {"${classpath}", here.classpath},
            {"${user_properties}", "{}"},
            {"${classpath_separator}", File.pathSeparator},
            {"${os_vendor}", "Android"},
            {"${os_version}", System.getProperty("os.version", "")},
            {"${os_arch}", System.getProperty("os.arch", "aarch64")},
        };
        String out = text;
        for (String[] pair : pairs) {
            if (out.contains(pair[0])) {
                out = out.replace(pair[0], pair[1]);
            }
        }
        return out;
    }

    private static JSONObject read(File file) throws java.io.IOException, LaunchException {
        if (!file.isFile()) {
            throw new LaunchException("The version file " + file.getName()
                    + " is not on this device yet.");
        }
        byte[] raw = java.nio.file.Files.readAllBytes(file.toPath());
        try {
            return new JSONObject(new String(raw, java.nio.charset.StandardCharsets.UTF_8));
        } catch (org.json.JSONException broken) {
            // A half-written file is a thing the player can fix by re-downloading the
            // version, so it is reported as that rather than as a crash.
            throw new LaunchException("The version file " + file.getName()
                    + " is damaged. Re-download the version.");
        }
    }
}
