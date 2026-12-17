package dev.saturn.client;

import android.app.ActivityManager;
import android.content.Context;
import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * A Java version of the game, started by this app instead of handed to another one.
 *
 * The three parts are already elsewhere: `Runtimes` puts a Java runtime on the device,
 * `JavaLaunch` says what the game needs to be started with, and Android lets this app run
 * a program it wrote into its own files folder. This is the seam between them - start the
 * process, then keep reading what it says, because a game that fails to start has to say
 * why somewhere or the player has nothing to report.
 *
 * What it is not is finished. The game draws through LWJGL's desktop OpenGL, and a phone
 * gives GLES, so a Java version started here gets as far as the game's own start-up and
 * then stops when it asks for a window. That is the honest state of this screen, and it is
 * said on it rather than hidden: the value of running a Java version inside the launcher
 * today is the log, which is also the exact list of what still has to be built.
 */
public final class JavaGame {

    /** The process, and everything it has said so far. */
    public static final class Running {
        private static final int TAIL = 6000;
        private final StringBuilder lines = new StringBuilder();
        private final AtomicBoolean stop = new AtomicBoolean();
        private volatile Process child;
        private volatile boolean alive = true;
        private volatile int exit = -1;
        private File logFile;
        private java.io.Writer log;
        private final java.util.concurrent.CountDownLatch finished =
                new java.util.concurrent.CountDownLatch(1);

        /** The end of the log, which is where the reason for a failure sits. */
        public String tail() {
            synchronized (lines) {
                int from = Math.max(0, lines.length() - TAIL);
                return lines.substring(from);
            }
        }

        public boolean alive() {
            return alive;
        }

        /** -1 while it is still running, then the code it left by. */
        public int exit() {
            return exit;
        }

        /** Stop it, which is what Close has to mean: a game left running keeps running. */
        public void stop() {
            stop.set(true);
            Process process = child;
            if (process != null) {
                process.destroy();
            }
        }

        /**
         * Wait for the game to finish, and give back the code it left by.
         *
         * Still running after five minutes counts as fine: a game that is up and being
         * played never exits on its own, and this is not the place to decide that.
         */
        public int await() {
            try {
                finished.await(5, java.util.concurrent.TimeUnit.MINUTES);
            } catch (InterruptedException stopped) {
                Thread.currentThread().interrupt();
            }
            return exit;
        }

        /**
         * The one line worth telling a player.
         *
         * Not simply the last line: the game's logging prints its own configuration as XML
         * on the way out, so the raw end of the transcript can be a closing tag that says
         * nothing. The last line that names a fault is the reason; failing that, the last
         * line that is not machinery.
         */
        public String reason() {
            String all;
            synchronized (lines) {
                all = lines.toString();
            }
            String last = "";
            String fault = "";
            for (String row : all.split("\n")) {
                // The game's logger wraps what the game actually said in XML, so the
                // sentence a player needs is inside the tags rather than being the line.
                String line = row.replaceAll("<[^>]*>", " ").replaceAll("\\s+", " ").trim();
                if (line.isEmpty()) {
                    continue;
                }
                last = line;
                if (line.contains("Exception") || line.contains("Error")
                        || line.contains("error") || line.contains("FATAL")
                        || line.contains("Caused by") || line.contains("Failed")
                        || line.contains("failed") || line.contains("Unable")
                        || line.contains("Could not") || line.contains("cannot")) {
                    fault = line;
                }
            }
            String chosen = fault.isEmpty() ? last : fault;
            if (chosen.isEmpty()) {
                return "it stopped without saying why.";
            }
            return chosen.length() > 200 ? chosen.substring(0, 200) : chosen;
        }

        private void say(String line) {
            synchronized (lines) {
                lines.append(line).append('\n');
                if (logFile != null) {
                    try {
                        if (log == null) {
                            logFile.getParentFile().mkdirs();
                            log = new java.io.BufferedWriter(new java.io.FileWriter(logFile));
                        }
                        log.write(line);
                        log.write('\n');
                        log.flush();
                    } catch (IOException refused) {
                        logFile = null;          // the screen copy is the one that matters
                    }
                }
            }
        }

        private void closeLog() {
            synchronized (lines) {
                if (log != null) {
                    try {
                        log.close();
                    } catch (IOException ignored) {
                        // nothing left to do about it
                    }
                    log = null;
                }
            }
        }
    }

    private JavaGame() {
    }

    /**
     * Start one installed version with the runtime the device has.
     *
     * @param files   the launcher's game files, where the version and its libraries live
     * @param gameDir this profile's own folder, which is the same one the native engine is
     *                given - so a Java version and a ported one keep their saves, servers
     *                and options in the same place
     */
    public static Running start(Context context, File files, String id, File gameDir,
            String player) throws IOException {
        Runtimes.Runtime runtime = Runtimes.nearest(context, Runtimes.major(files, id));
        if (runtime == null || !runtime.installed()) {
            throw new IOException("There is no Java runtime on this device yet. Fetch one"
                    + " from Settings - Tools - Java runtime first.");
        }
        JavaLaunch.Settings settings = new JavaLaunch.Settings(
                runtime.java().getAbsolutePath());
        settings.player = player;
        settings.maxMemoryMb = heap(context);
        settings.gameDir = gameDir.getAbsolutePath();
        final List<String> command;
        final String missing;
        try {
            Mojang.ensureVersionFile(files, id);
            // The Android-built natives, fetched the first time and kept after that. The
            // game's own jars carry desktop libraries it can never load here, and the
            // glue has to be built against the LWJGL version in its classpath, so the
            // version file is asked before anything is fetched.
            String lwjgl = JavaLaunch.lwjglVersion(files, id);
            missing = Natives.stage(context, lwjgl, new Mojang.Progress(),
                    new AtomicBoolean());
            settings.libraryPath = Natives.path(context, lwjgl);
            String jna = JavaLaunch.jnaVersion(files, id);
            if (!jna.isEmpty()) {
                Natives.stageJna(context, jna, lwjgl, new Mojang.Progress(),
                        new AtomicBoolean());
                settings.jnaPath = settings.libraryPath;
            }
            command = JavaLaunch.command(files, id, settings);
        } catch (JavaLaunch.LaunchException cannotDescribe) {
            throw new IOException(cannotDescribe.getMessage());
        } catch (Exception couldNotRead) {
            throw new IOException(couldNotRead.getMessage() == null
                    ? couldNotRead.toString() : couldNotRead.getMessage());
        }
        // A window on Android belongs to the process that owns the screen, so a child
        // process can never be given one. When this build can load the runtime here, the
        // game runs in this process against the Surface the launcher hands down; the
        // child process is only the fallback for a build without the in-process bridge.
        if (Jvm.HERE) {
            return inside(context, runtime, command, gameDir, missing);
        }
        ProcessBuilder starter = new ProcessBuilder(command);
        Runtimes.apply(starter, runtime);
        // The libraries load each other: liblwjgl_opengl.so needs liblwjgl.so beside it,
        // and the linker only finds that if the folder is on its path as well as named in
        // the property.
        String before = starter.environment().get("LD_LIBRARY_PATH");
        starter.environment().put("LD_LIBRARY_PATH", settings.libraryPath + File.pathSeparator
                + (before == null ? "" : before));
        Running running = new Running();
        running.logFile = new File(new File(gameDir, "logs"), "saturn-java.log");
        running.say(command.get(0));
        try {
            Process process = starter.redirectErrorStream(true).start();
            running.child = process;
            new Thread(() -> pump(running, process), "saturn-java").start();
        } catch (IOException refused) {
            throw new IOException("The runtime would not start: " + refused.getMessage());
        }
        return running;
    }

    /**
     * Start the game in this process, on its own thread.
     *
     * The thread matters: creating a second VM and calling into it takes the launcher's
     * own main thread down with it if it is asked to wait, and the screen has to keep
     * answering while the game is coming up.
     */
    private static Running inside(Context context, Runtimes.Runtime runtime,
            List<String> command, File gameDir, String missing) {
        Running running = new Running();
        running.logFile = new File(new File(gameDir, "logs"), "saturn-java.log");
        running.say(command.get(0) + " · in this process");
        if (missing != null) {
            running.say("running without: " + missing);
        }
        Thread game = new Thread(() -> {
            running.exit = Jvm.launch(context, runtime.folder, command);
            running.say("the runtime returned " + running.exit);
            running.alive = false;
            running.finished.countDown();
        }, "saturn-game");
        game.setDaemon(true);
        game.start();
        return running;
    }

    /** Read until it stops, and remember how it stopped. */
    private static void pump(Running running, Process process) {
        try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(process.getInputStream()))) {
            for (String line = reader.readLine(); line != null; line = reader.readLine()) {
                running.say(line);
            }
        } catch (IOException closed) {
            running.say("the log stopped: " + closed.getMessage());
        }
        running.closeLog();
        try {
            running.exit = process.waitFor();
        } catch (InterruptedException stopped) {
            Thread.currentThread().interrupt();
        }
        running.alive = false;
        running.finished.countDown();
    }

    /**
     * How much of the phone the game may have.
     *
     * A quarter of the total, with a floor that will not run out of memory in a world and
     * a ceiling that leaves the phone enough to keep its own screens alive. It is not a
     * player's setting yet, so it is worked out here rather than left at a constant that
     * is right on one device and wrong on the next.
     */
    static long heap(Context context) {
        ActivityManager manager = (ActivityManager)
                context.getSystemService(Context.ACTIVITY_SERVICE);
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        manager.getMemoryInfo(memory);
        long quarter = memory.totalMem / 4 / 1048576L;
        return Math.max(768L, Math.min(3072L, quarter));
    }
}
