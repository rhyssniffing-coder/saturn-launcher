package dev.saturn.client;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.widget.ImageView;
import java.io.File;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * The mod loaders the picker offers, and where each one's list of builds comes from.
 *
 * A loader is a fact about a folder of files, not a switch in the game: it says which
 * jar sits on the classpath and which mod format the instance will accept. Saturn's own
 * engine reads Fabric-format mods natively, through the behaviour runtime, so a Fabric
 * row means something the Rust game can act on. A Forge row does not, and this file
 * says so per loader rather than letting a screen guess.
 *
 * Every list here is the loader's own published one - Fabric's and Quilt's meta
 * services, the Maven `maven-metadata.xml` the Forge and NeoForge builds are released
 * to, and Forge's promotions file for what it calls recommended. Nothing is mirrored
 * and nothing is invented: a build appears here because its authors listed it.
 */
public final class Loaders {
    /** The Saturn engine's own port of a Minecraft version, which is what PLAY can run. */
    public static final String SATURN = "saturn";

    /**
     * What this build of Saturn can do with a family of files.
     *
     * Three answers, because two would be a lie: the engine starts a profile, it starts
     * none of a loader's profile but reads that loader's mod jars anyway, or it waits for
     * a Java runtime the APK does not carry.
     */
    public enum State {
        /** PLAY starts it. */
        PLAYABLE,
        /** The profile is staged, but this family's mod jars load natively. */
        MODS_ONLY,
        /** Nothing here runs until the APK can run Java. */
        STAGED;

        /** The word a card or a row ends with, kept short enough to fit a card. */
        public String badge() {
            switch (this) {
                case PLAYABLE: return "PLAYS";
                case MODS_ONLY: return "MODS LOAD";
                default: return "STAGED";
            }
        }
    }

    /** One loader as the picker shows it. */
    public static final class Loader {
        public final String id;
        public final String label;
        /** One line under the name: what choosing it does to the instance. */
        public final String blurb;
        /** The mark drawn for it, and the colour its card is rimmed with. */
        public final int art;
        public final int accent;
        /** What this build can do with a profile carrying this loader. */
        public final State state;

        Loader(String id, String label, String blurb, int art, int accent, State state) {
            this.id = id;
            this.label = label;
            this.blurb = blurb;
            this.art = art;
            this.accent = accent;
            this.state = state;
        }
    }

    /**
     * The loaders, in the order a player reads them: what works first.
     *
     * Fabric and Quilt get the middle answer rather than a plain no. Their loader is a
     * Java thing the engine never starts, but a mod written for it is read here
     * natively, through the porter and the behaviour runtime, which is the fact a player
     * choosing a mod format actually cares about.
     *
     * OptiFine is the one entry with no machine-readable list of its own - it is handed
     * out as an installer you agree to on their site - so it is offered as a folder you
     * place yourself rather than a download.
     */
    public static final Loader[] ALL = {
        new Loader(SATURN, "Saturn", "The native port. Runs with no Java on the device.",
                R.drawable.art_saturn, 0xFF8FB4D4, State.PLAYABLE),
        new Loader("vanilla", "Vanilla", "Mojang's own files, nothing added.",
                R.drawable.art_vanilla, 0xFF74B98E, State.PLAYABLE),
        new Loader("fabric", "Fabric", "Its profile waits for a Java runtime. Mods written "
                        + "for it load natively from the instance's mods folder.",
                R.drawable.art_fabric, 0xFFE3A0A0, State.MODS_ONLY),
        new Loader("quilt", "Quilt", "Fabric-format mods, a different loader. Same answer.",
                R.drawable.art_quilt, 0xFF9FC7E8, State.MODS_ONLY),
        new Loader("neoforge", "NeoForge", "The modern Forge fork. Needs a Java runtime.",
                R.drawable.art_neoforge, 0xFFC0ADF4, State.STAGED),
        new Loader("forge", "Forge", "The long-standing loader. Needs a Java runtime.",
                R.drawable.art_forge, 0xFFE8B87A, State.STAGED),
        new Loader("optifine", "OptiFine", "Performance and zoom. Place its folder yourself.",
                R.drawable.art_optifine, 0xFF8FD4C8, State.STAGED),
    };

    public static Loader byId(String id) {
        for (Loader loader : ALL) {
            if (loader.id.equals(id)) {
                return loader;
            }
        }
        return ALL[0];
    }

    /**
     * Put a family's mark on a view, the way the desktop launcher draws it.
     *
     * Saturn wears the same app icon as the desktop launcher, Minecraft wears the
     * install's own `pack.png` when there is one, and the loader families wear their
     * projects' own logos. Those are pictures with colours of their own, so they are
     * never tinted; only the line-drawn icons the launcher falls back to are.
     */
    static void mark(ImageView view, int art, int colour) {
        mark(view, art, colour, null);
    }

    static void mark(ImageView view, int art, int colour, File versionDir) {
        Bitmap pack = pack(versionDir);
        if (pack != null) {
            view.setImageBitmap(pack);
            view.clearColorFilter();
            return;
        }
        view.setImageResource(art);
        if (coloured(art)) {
            view.clearColorFilter();
        } else {
            view.setColorFilter(colour);
        }
    }

    private static boolean coloured(int art) {
        return art == R.drawable.art_saturn || art == R.drawable.art_vanilla
                || art == R.drawable.art_fabric || art == R.drawable.art_forge
                || art == R.drawable.art_quilt || art == R.drawable.art_neoforge;
    }

    /** The pack.png of an installed version, decoded once per file and timestamp. */
    private static final java.util.Map<String, Bitmap> packs =
            new java.util.concurrent.ConcurrentHashMap<>();

    private static Bitmap pack(File versionDir) {
        if (versionDir == null) {
            return null;
        }
        File file = new File(versionDir, "pack.png");
        if (!file.isFile()) {
            return null;
        }
        String key = file.getPath() + ":" + file.lastModified();
        Bitmap saved = packs.get(key);
        if (saved != null) {
            return saved;
        }
        Bitmap made = BitmapFactory.decodeFile(file.getPath());
        if (made != null) {
            packs.put(key, made);
        }
        return made;
    }

    /** One loader release, ready to be laid down beside a Minecraft version. */
    public static final class Build {
        /** The folder and the profile id this becomes: `fabric-loader-0.20.1-26.3`. */
        public final String id;
        public final String loader;
        /** The loader's own version string. */
        public final String version;
        /** The Minecraft version it sits on. */
        public final String game;
        public final String jar;
        /** Where the finished profile JSON lives, when the loader publishes one. */
        public final String profile;
        /** Whether the loader calls this one stable, which is how it says so. */
        public final boolean stable;

        Build(String id, String loader, String version, String game, String jar,
                String profile, boolean stable) {
            this.id = id;
            this.loader = loader;
            this.version = version;
            this.game = game;
            this.jar = jar;
            this.profile = profile;
            this.stable = stable;
        }
    }

    private Loaders() {
    }

    /** Where one loader's artifacts are kept. */
    private static String maven(String loader) {
        switch (loader) {
            case "fabric": return "https://maven.fabricmc.net/";
            case "quilt": return "https://meta.quiltmc.org/";
            case "neoforge": return "https://maven.neoforged.net/releases/";
            case "forge": return "https://maven.minecraftforge.net/";
            default: return "";
        }
    }

    /** A Maven coordinate, `group:artifact:version`, as the path that holds it. */
    static String path(String coordinate, String version) {
        String[] parts = coordinate.split(":");
        if (parts.length != 3) {
            return null;
        }
        return parts[0].replace('.', '/') + "/" + parts[1] + "/" + version + "/"
                + parts[1] + "-" + version + ".jar";
    }

    /**
     * The builds of one loader for one Minecraft version, newest first.
     *
     * Fabric and Quilt publish a list per game version, which is one call and gives the
     * profile location with it. Forge and NeoForge publish one flat list of everything they
     * have ever made, and the two of them name themselves differently - see
     * {@link #gameOf}. Saturn, Vanilla and OptiFine have no loader build to add at all.
     */
    public static List<Build> builds(String loader, String game) throws Exception {
        switch (loader) {
            case "fabric":
                return meta("https://meta.fabricmc.net/v2/versions/loader/" + game,
                        "https://meta.fabricmc.net/v2/versions/loader/" + game + "/",
                        "fabric-loader");
            case "quilt":
                return meta("https://meta.quiltmc.org/v3/versions/loader/" + game,
                        "https://meta.quiltmc.org/v3/versions/loader/" + game + "/",
                        "quilt-loader");
            case "neoforge":
                return maven(NEO, "https://maven.neoforged.net/releases/",
                        "net.neoforged:neoforge:", "neoforge", game);
            case "forge":
                return maven(FORGE, "https://maven.minecraftforge.net/",
                        "net.minecraftforge:forge:", "forge", game);
            default:
                return new ArrayList<>();
        }
    }

    private static final String NEO = "https://maven.neoforged.net/releases/"
            + "net/neoforged/neoforge/maven-metadata.xml";
    private static final String FORGE = "https://maven.minecraftforge.net/"
            + "net/minecraftforge/forge/maven-metadata.xml";

    /** Fabric's and Quilt's shape: an array of entries, each naming its loader. */
    private static List<Build> meta(String list, String profileBase, String artifact)
            throws Exception {
        JSONArray entries = new JSONArray(text(list));
        List<Build> found = new ArrayList<>();
        for (int i = 0; i < entries.length(); i++) {
            JSONObject entry = entries.optJSONObject(i);
            JSONObject loader = entry == null ? null : entry.optJSONObject("loader");
            if (loader == null) {
                continue;
            }
            String version = loader.optString("version");
            if (version.isEmpty()) {
                continue;
            }
            String coordinate = loader.optString("maven",
                    artifactGroup(artifact) + ":" + artifact + ":" + version);
            found.add(new Build(artifact + "-" + version, artifact, version, null,
                    mavenBase(artifact) + path(coordinate, version),
                    profileBase + version + "/profile/json",
                    loader.optBoolean("stable", true)));
        }
        return found;
    }

    private static String artifactGroup(String artifact) {
        return "quilt-loader".equals(artifact) ? "org.quiltmc" : "net.fabricmc";
    }

    private static String mavenBase(String artifact) {
        return "quilt-loader".equals(artifact)
                ? "https://maven.quiltmc.org/repository/release/"
                : "https://maven.fabricmc.net/";
    }

    /**
     * The Forge shape: one Maven metadata file of every release, filtered to the builds
     * that belong to one Minecraft version.
     *
     * The file is XML and Maven gives no JSON for it, so this reads the `<version>` tokens
     * rather than pulling in a parser for one list of strings. Newest first, with the
     * highest build number of a shared game version leading.
     */
    private static List<Build> maven(String listing, String repo, String group,
            String artifact, String game) throws Exception {
        List<Build> found = new ArrayList<>();
        for (String version : releases(listing)) {
            if (!gameOf(artifact, version).equals(game)) {
                continue;
            }
            int dash = version.indexOf('-');
            String build = dash < 0 ? version : version.substring(dash + 1);
            found.add(new Build(artifact + "-" + version, artifact, build, game,
                    repo + path(group + version, version), null,
                    !version.contains("beta") && !version.contains("alpha")
                            && !version.contains("snapshot") && !version.contains("pr")));
        }
        java.util.Collections.sort(found, (a, b) -> compare(b.version, a.version));
        return found;
    }

    /**
     * Which Minecraft version a Forge or NeoForge build belongs to.
     *
     * Forge puts the game number in front of its own, so `1.21.1-52.1.21` is that version.
     * NeoForge does not: it took Minecraft's own numbering into its own, so `21.1.77` is
     * Minecraft 1.21.1 and `26.3.17` is Minecraft 26.3 - the shift happens where Minecraft
     * dropped the leading 1. Reading NeoForge's name as if it were Forge's finds no build
     * for any version, which is the bug this rule exists to stop.
     */
    static String gameOf(String artifact, String version) {
        int dash = version.indexOf('-');
        if (!"neoforge".equals(artifact)) {
            return dash < 0 ? "" : version.substring(0, dash);
        }
        String[] parts = version.split("[^0-9]+");
        if (parts.length < 2) {
            return "";
        }
        int major = digits(parts[0]);
        return major < 26 ? "1." + parts[0] + "." + parts[1]
                : parts[0] + "." + parts[1];
    }

    /** Every `<version>` token in a Maven metadata file, in the order it lists them. */
    private static List<String> releases(String listing) throws Exception {
        List<String> found = new ArrayList<>();
        for (String raw : text(listing).split("<version>")) {
            int end = raw.indexOf('<');
            String version = end < 0 ? "" : raw.substring(0, end).trim();
            if (!version.isEmpty()) {
                found.add(version);
            }
        }
        return found;
    }

    /** Build numbers are not lexicographic: 10 is newer than 9, and 1.10 than 1.9. */
    static int compare(String a, String b) {
        String[] left = a.split("[^0-9A-Za-z]+");
        String[] right = b.split("[^0-9A-Za-z]+");
        for (int i = 0; i < Math.max(left.length, right.length); i++) {
            String one = i < left.length ? left[i] : "";
            String two = i < right.length ? right[i] : "";
            int byDigits = digits(one) - digits(two);
            if (byDigits != 0) {
                return byDigits;
            }
            int byText = one.compareTo(two);
            if (byText != 0) {
                return byText;
            }
        }
        return 0;
    }

    /** A piece as a number, or -1 when it is not one, so digits outrank words. */
    private static int digits(String piece) {
        try {
            return Integer.parseInt(piece);
        } catch (NumberFormatException not) {
            return -1;
        }
    }

    private static String text(String url) throws Exception {
        String cached = PAGES.get(url);
        if (cached == null) {
            cached = new String(Mojang.get(url), "UTF-8");
            // A loader's whole release list is one file, and the picker reads it more
            // than once in a visit; keeping it costs a few hundred kilobytes of heap and
            // saves the phone the same download every time a row is opened.
            PAGES.put(url, cached);
        }
        return cached;
    }

    private static final java.util.Map<String, String> PAGES =
            new java.util.concurrent.ConcurrentHashMap<>();

    /**
     * The Minecraft versions a loader publishes anything for, newest first.
     *
     * Fabric and Quilt say the list outright. Forge and NeoForge do not: their one release
     * file names every game version inside each build's own name, so the list is read out
     * of those through the same rule {@link #gameOf} uses, which is the only reason the
     * two loaders agree on what they cover. A loader with no answer here is one the picker
     * must not filter by, and null means exactly that.
     */
    public static List<String> games(String loader) {
        try {
            switch (loader) {
                case "fabric":
                    return gameList("https://meta.fabricmc.net/v2/versions/game");
                case "quilt":
                    return gameList("https://meta.quiltmc.org/v3/versions/game");
                case "neoforge":
                    return covered(NEO, "neoforge");
                case "forge":
                    return covered(FORGE, "forge");
                default:
                    return null;
            }
        } catch (Exception offline) {
            // No list is not a reason to hide every version: the picker shows them all
            // and lets the build fetch say what is actually missing.
            return null;
        }
    }

    /** The distinct game versions in one Maven release file. */
    private static List<String> covered(String listing, String artifact) throws Exception {
        List<String> found = new ArrayList<>();
        for (String version : releases(listing)) {
            String game = gameOf(artifact, version);
            if (!game.isEmpty() && !found.contains(game)) {
                found.add(game);
            }
        }
        java.util.Collections.sort(found, (a, b) -> compare(b, a));
        return found;
    }

    private static List<String> gameList(String url) throws Exception {
        JSONArray entries = new JSONArray(text(url));
        List<String> found = new ArrayList<>();
        for (int i = 0; i < entries.length(); i++) {
            JSONObject entry = entries.optJSONObject(i);
            String version = entry == null ? "" : entry.optString("version");
            if (!version.isEmpty()) {
                found.add(version);
            }
        }
        return found;
    }

    /**
     * What the loader adds to an instance, as files to fetch.
     *
     * The loader's own jar, and its profile where one is published - Fabric and Quilt
     * both hand back a finished version JSON, which is the part every launcher would
     * otherwise have to build itself. Forge and NeoForge ship an installer rather than a
     * profile, so only the installer lands and the profile is written when it is read.
     *
     * Maven keeps a `.sha1` beside every artifact it serves, so a loader jar is checked
     * the same way a Mojang file is rather than trusted because its name looks right.
     */
    public static List<Mojang.Item> install(Build build, File versionsRoot) {
        List<Mojang.Item> files = new ArrayList<>();
        File dir = new File(versionsRoot, id(build));
        files.add(new Mojang.Item(build.jar, sha1(build.jar), -1,
                new File(dir, id(build) + ".jar")));
        if (build.profile != null) {
            files.add(new Mojang.Item(build.profile, "", -1,
                    new File(dir, id(build) + ".json")));
        }
        return files;
    }

    /** The hash Maven publishes beside an artifact, or "" when the list cannot be read. */
    private static String sha1(String jar) {
        try {
            return new String(Mojang.get(jar + ".sha1"), "UTF-8").trim();
        } catch (Exception none) {
            // No published hash is not a reason to refuse the file; it is a reason to
            // say so on the row rather than pretend it was verified.
            return "";
        }
    }

    /** The folder and profile name this build makes: `fabric-loader-0.20.1-26.3`. */
    public static String id(Build build) {
        return build.game == null ? build.id : build.id + "-" + build.game;
    }
}
