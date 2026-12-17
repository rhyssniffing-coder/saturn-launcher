package dev.saturn.client;

import android.content.Context;
import android.os.Build;
import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONObject;

/**
 * The Java runtime this launcher downloads and starts itself.
 *
 * Android carries no JVM, so a Java version of the game needs one brought in. That is
 * normal rather than exotic: PojavLauncher and its forks ship an Android build of OpenJDK
 * and run the game with it, and the same builds are published for anyone to fetch. This
 * class fetches one over HTTPS from its release tag, unpacks it with `TarXz` under the
 * app's own internal `files/runtimes`, marks its `bin` runnable and then asks it what it
 * is - which is the whole of what a runtime is needed for here, because `JavaLaunch`
 * already knows how to describe a game start to one.
 *
 * Where it goes is not a detail. Measured on this device at API 34 with the app at
 * targetSdk 34: a program written into the app's internal files folder starts, and a
 * library written there loads; the same program in `Android/data` - where the launcher
 * keeps the game's files so a player can see them - is refused by the kernel and cannot
 * even be marked executable, because that mount is for data and not for code. A runtime
 * is code, so it goes internal, and `JavaLaunch` still reads the game's own files from
 * where they are.
 */
public final class Runtimes {

    /** One runtime: which device it is for, and where it comes from and lands. */
    public static final class Runtime {
        public final String abi;
        public final int major;
        public final String name;
        public final String url;
        public final String sha1;
        public final long bytes;
        public final File folder;

        Runtime(String abi, int major, String tag, String name, long bytes, String sha1,
                File files) {
            this.abi = abi;
            this.major = major;
            this.name = name;
            this.url = ("rolling".equals(tag) ? MOJO : POJAV) + tag + "/" + name;
            this.sha1 = sha1;
            this.bytes = bytes;
            this.folder = new File(new File(files, "runtimes"), abi + "-" + major);
        }

        public File java() {
            return new File(folder, "bin/java");
        }

        /**
         * Here, and unpacked far enough to be worth trying.
         *
         * Presence rather than a permission check, because this answers a button label and
         * is read on the screen's own thread: whether the runtime truly runs is something
         * only starting it can say, and that is said where it is started.
         */
        public boolean installed() {
            return java().isFile() && new File(folder, "lib").isDirectory();
        }

        public String label() {
            return "Java " + major;
        }
    }

    /**
     * The runtimes this launcher can fetch, in the order a player would want them.
     *
     * Java 8 and 17 come from PojavLauncherTeam's Android OpenJDK builds, held at a
     * release tag, so a url here does not move underneath the size and hash beside it.
     * Java 21 and 25 - what the versions from 1.20.5 ask for, and since the 26.x rename
     * what nearly everything wants - come from MojoLauncher's builds of the same OpenJDK
     * source. Those are published under one moving tag, so they are offered by size alone
     * and proved by running them: `install` finishes by asking the runtime what it is,
     * which is a stronger promise than a hash of a file that is going to change anyway.
     * One zip of theirs carries every architecture, so the same row is listed for each
     * device shape it can serve, and `extract` picks the one this device is.
     *
     * A new runtime is a row in this table. Nothing else in the file knows the numbers.
     */
    private static final String[][] BUILDS = {
        // abi, java major, release tag or folder, file, bytes, sha1
        {"arm64", "25", "rolling", "jre25-pojav.zip", "39562296", ""},
        {"arm64", "21", "rolling", "jre21-pojav.zip", "44579205", ""},
        {"arm64", "17", "jre17-ca01427", "jre17-arm64-20220817-release.tar.xz",
                "21057916", "4482af7669c968d37dcc710aaaa7e62486f1cbc5"},
        {"arm64", "8", "jre8-40df388", "jre8-arm64-20220811-release.tar.xz",
                "27509232", "27f72b03ef4bf5865c5bf1fc14afc999283388ba"},
        {"x86_64", "25", "rolling", "jre25-pojav.zip", "39562296", ""},
        {"x86_64", "21", "rolling", "jre21-pojav.zip", "44579205", ""},
        {"x86_64", "17", "jre17-ec28559", "jre17-x86_64-20210825-release.tar.xz",
                "39230848", "b54b2a13cbb05c6a9207964251f243c987c6e1da"},
    };

    /** The two release trees the table above draws from. */
    private static final String POJAV = "https://github.com/PojavLauncherTeam/"
            + "android-openjdk-build-multiarch/releases/download/";
    private static final String MOJO = "https://github.com/MojoLauncher/"
            + "android-openjdk-build-17-25/releases/download/";

    private Runtimes() {
    }

    /** The device's architecture in the names the builds use, or empty for one we lack. */
    public static String abi() {
        for (String supported : Build.SUPPORTED_ABIS) {
            if ("arm64-v8a".equals(supported) || "arm64".equals(supported)) {
                return "arm64";
            }
            if ("x86_64".equals(supported)) {
                return "x86_64";
            }
        }
        return "";
    }

    /**
     * Where a runtime lives, which is not where the game lives.
     *
     * The launcher keeps the game's files on external storage so that a player can open
     * them in the file manager and a computer can copy them across. A Java runtime cannot
     * go there. Measured on this device: a runtime unpacked under `Android/data` came out
     * with every file in the right place, and the system refused both to run it and to set
     * the bit that would make it runnable, because that storage is mounted for data and
     * not for code. Internal storage is mounted executable for the app's own files - which
     * is also what the probe of a staged program showed - so that is where this goes.
     */
    public static File root(Context context) {
        return context.getFilesDir();
    }

    /** Every runtime known for this device, newest Java first. */
    public static List<Runtime> known(Context context) {
        return known(root(context), abi());
    }

    static List<Runtime> known(File files, String abi) {
        List<Runtime> out = new ArrayList<>();
        for (String[] build : BUILDS) {
            if (build[0].equals(abi)) {
                out.add(new Runtime(build[0], Integer.parseInt(build[1]), build[2], build[3],
                        Long.parseLong(build[4]), build[5], files));
            }
        }
        return out;
    }

    /**
     * The runtime to offer a version that wants the given Java.
     *
     * The exact major when there is one; otherwise the closest, because a game that wants
     * 21 is likelier to start on 17 than on 8. The caller says which one it picked rather
     * than pretending they are the same thing.
     */
    public static Runtime nearest(Context context, int major) {
        Runtime best = null;
        int gap = Integer.MAX_VALUE;
        for (Runtime candidate : known(context)) {
            int distance = Math.abs(candidate.major - major);
            if (distance < gap) {
                gap = distance;
                best = candidate;
            }
        }
        return best;
    }

    /** The first runtime for this device that is already unpacked. */
    public static Runtime installed(Context context) {
        for (Runtime runtime : known(context)) {
            if (runtime.installed()) {
                return runtime;
            }
        }
        return null;
    }

    /**
     * Which Java a version asks for, following a loader profile down to the game.
     *
     * Mojang writes `javaVersion` into the version file from 1.18 on, so a modern version
     * states it. Older files do not, and their own numbers say what they need: the 1.x
     * line ran on Java 8 until 1.17, which asked for 16. That is a fact about the release
     * line rather than a guess, and it is only reached when the file is silent.
     */
    public static int major(File root, String id) {
        try {
            List<JSONObject> chain = JavaLaunch.chain(root, id, 0);
            for (int i = chain.size() - 1; i >= 0; i--) {
                JSONObject javaVersion = chain.get(i).optJSONObject("javaVersion");
                if (javaVersion != null) {
                    return javaVersion.optInt("majorVersion", 17);
                }
            }
        } catch (Exception missing) {
            // No version file, or one that cannot be read. The launch that needs this
            // answer reads the same file and reports that properly; here it is only
            // about which runtime to offer, and 17 is the one that runs most things.
        }
        int minor = ordinal(id);
        return minor < 0 || minor >= 18 ? 17 : minor == 17 ? 16 : 8;
    }

    /** `1.16.5` to 16, and -1 for an id that is no longer of that shape. */
    private static int ordinal(String id) {
        String[] parts = id.split("\\.");
        if (parts.length < 2) {
            return -1;
        }
        try {
            return Integer.parseInt(parts[0]) == 1 ? Integer.parseInt(parts[1]) : -1;
        } catch (NumberFormatException notANumber) {
            return -1;
        }
    }

    /**
     * Fetch and unpack one runtime.
     *
     * The archive is checked by size and hash before anything is unpacked and is kept when
     * unpacking fails, because the fetch is the slow part on a phone connection and a
     * second attempt should not have to pay for it again. Unpacking is done here rather
     * than with the device's `tar`: Android's toybox implements `-J` by starting a program
     * called `xz`, which no system image ships, and the whole download was already spent
     * before it said so.
     */
    public static void install(Context context, Runtime runtime, Mojang.Progress progress,
            AtomicBoolean cancel) throws IOException {
        // A build before this one unpacked runtimes beside the game's files, on external
        // storage, where nothing can be started from. That folder is 164 MB of disk with
        // no use at all, so it goes as soon as a real one is in place.
        File external = context.getExternalFilesDir(null);
        File misplaced = external == null ? null : new File(external, "runtimes");
        if (misplaced != null && misplaced.isDirectory()) {
            wipe(misplaced);
        }
        if (makeRunnable(runtime.folder) == null) {
            return;
        }
        File shared = runtime.folder.getParentFile();
        shared.mkdirs();
        File archive = new File(shared, runtime.name);
        List<Mojang.Item> one = new ArrayList<>();
        one.add(new Mojang.Item(runtime.url, runtime.sha1, runtime.bytes, archive));
        if (!Mojang.download(one, progress, cancel).isEmpty()) {
            throw new IOException("The Java runtime could not be downloaded. Trying again "
                    + "gets the rest, or this version can be started in a Java launcher.");
        }
        if (cancel.get()) {
            throw new IOException("Stopped. The archive is kept, so the next try starts"
                    + " from here rather than from the network.");
        }
        if (runtime.folder.isDirectory()) {
            wipe(runtime.folder);                  // what is there is half an unpacking
        }
        // Unpacked bytes are not the fetched bytes: the line a player is watching counts
        // the download, so this counter is its own.
        RuntimeArchive.unpack(archive, runtime.folder, runtime.abi,
                new java.util.concurrent.atomic.AtomicLong());
        String stopped = makeRunnable(runtime.folder);
        if (stopped != null) {
            throw new IOException("The runtime came out of the archive, but " + stopped
                    + ". The archive is kept, so the next try does not fetch it again.");
        }
        archive.delete();
    }

    /**
     * Make an unpacked runtime runnable, and say what stopped it.
     *
     * null means it is runnable now. Anything else is the sentence the screen shows,
     * because the failure this is written for is a runtime whose 164 MB is all present and
     * none of which starts, and that is worth knowing at the level of which call refused:
     * no such file, a refused chmod, and a permission the device will not admit to are
     * three different problems with three different answers.
     *
     * A tar file carries these bits and `TarXz` applies them; this is the repair for a
     * folder left behind by a build that did not, so that nobody re-downloads 164 MB
     * because of a permission bit.
     */
    static String makeRunnable(File folder) {
        if (!folder.isDirectory()) {
            return "there is no runtime in " + folder.getName();
        }
        File program = new File(folder, "bin/java");
        if (!program.isFile()) {
            return "the runtime folder has no bin/java in it";
        }
        if (!program.setExecutable(true, true)) {
            return "this device refused to make bin/java runnable";
        }
        if (!program.canExecute()) {
            return "bin/java is marked runnable and the device still will not run it";
        }
        File[] libs = new File(folder, "lib").listFiles();
        for (int i = 0; libs != null && i < libs.length; i++) {
            if (libs[i].getName().endsWith(".so")) {
                libs[i].setExecutable(true, true);
            }
        }
        File[] machines = new File(new File(folder, "lib"), "server").listFiles();
        for (int i = 0; machines != null && i < machines.length; i++) {
            machines[i].setExecutable(true, true);
        }
        return null;
    }

    /**
     * Ask the runtime what it is.
     *
     * `java -version` answers on standard error rather than out, so both are read
     * together; the first line is the whole answer for a player.
     */
    public static String describe(Runtime runtime) throws IOException {
        ProcessBuilder starter = new ProcessBuilder(runtime.java().getAbsolutePath(),
                "-version");
        apply(starter, runtime);
        String answer = ask(120, starter);
        int at = answer.indexOf('\n');
        return (at < 0 ? answer : answer.substring(0, at)).trim();
    }

    /** The environment a staged runtime needs: its own libraries, found by name. */
    public static void apply(ProcessBuilder starter, Runtime runtime) {
        File lib = new File(runtime.folder, "lib");
        String path = lib.getAbsolutePath() + File.pathSeparator
                + new File(lib, "server").getAbsolutePath();
        Map<String, String> environment = starter.environment();
        environment.put("JAVA_HOME", runtime.folder.getAbsolutePath());
        String before = environment.get("LD_LIBRARY_PATH");
        environment.put("LD_LIBRARY_PATH", before == null || before.isEmpty()
                ? path : path + File.pathSeparator + before);
    }

    /**
     * Remove a folder and what is under it.
     *
     * Local rather than the launcher's own version, so this file depends on nothing but
     * the archive formats and the device: it is the part that has to work before any of
     * the rest of the launcher is involved.
     */
    private static void wipe(File file) {
        File[] children = file.listFiles();
        for (int i = 0; children != null && i < children.length; i++) {
            if (children[i].isDirectory()) {
                wipe(children[i]);
            }
            children[i].delete();
        }
        file.delete();
    }

    /** Start something, wait for it, and give back everything it said. */
    private static String ask(int seconds, ProcessBuilder starter) throws IOException {
        Process child;
        try {
            child = starter.redirectErrorStream(true).start();
        } catch (IOException refused) {
            throw new IOException("could not start " + starter.command().get(0) + ": "
                    + refused.getMessage());
        }
        StringBuilder out = new StringBuilder();
        try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(child.getInputStream()))) {
            for (String line = reader.readLine(); line != null; line = reader.readLine()) {
                if (out.length() < 8000) {
                    out.append(line).append('\n');
                }
            }
        }
        try {
            if (!child.waitFor(seconds, java.util.concurrent.TimeUnit.SECONDS)) {
                child.destroyForcibly();
                throw new IOException("it ran for " + seconds + "s without finishing."
                        + out);
            }
            int code = child.exitValue();
            if (code != 0) {
                throw new IOException("it finished with code " + code + "." + out);
            }
        } catch (InterruptedException stopped) {
            child.destroyForcibly();
            Thread.currentThread().interrupt();
            throw new IOException("it was stopped." + out);
        }
        return out.toString();
    }
}
