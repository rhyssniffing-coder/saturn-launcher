package dev.saturn.client;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * The Java runtime, started inside this process rather than as another program.
 *
 * `JavaLaunch` already knows how to describe a game start, and a child process is the
 * natural way to act on that - but a child has no Android Surface, and every window and
 * every GL context a phone can give belongs to the process that owns the screen. So the
 * command is taken apart here and handed to a runtime loaded into this process instead:
 * the same options, the same classpath, the same main class, the same arguments.
 *
 * The splitting is the interesting part, and it is deliberately small. A start command is
 * the JVM's own shape - options, then `-cp` and its value, then the class to run, then
 * whatever the game is given - so it maps onto `JNI_CreateJavaVM` without any version
 * knowledge: nothing here needs to know which Minecraft it is starting.
 */
public final class Jvm {
    /** Whether this build can start a runtime in-process at all. */
    public static final boolean HERE;
    static {
        boolean loaded = false;
        try {
            System.loadLibrary("saturn_jvm");
            loaded = true;
        } catch (Throwable missing) {
            // An older APK, or a device this was not built for. The start then goes
            // through the child process as before, which is honest: it runs and stops at
            // the window, and says so.
            loaded = false;
        }
        HERE = loaded;
    }

    private Jvm() {
    }

    /** @return 0 when the game reached its own threads, or the reason it did not. */
    public static native int start(String home, String[] options, String mainClass,
            String[] args);

    /** Put the window shim in the linker's global group before the runtime loads. */
    public static native void loadWindow(String path);

    /**
     * Load the window shim into this process so its surface and input calls resolve.
     *
     * The surface arrives before the runtime starts, and `nativeSurface` is implemented in
     * the shim - so the shim has to be registered with this class's loader before the view
     * exists, not only dlopen'd on the game thread afterwards. `loadWindow` still promotes
     * it to the linker's global group later so the game's own libraries bind to its GL.
     */
    public static void attachWindow(android.content.Context context) {
        if (!HERE) {
            return;
        }
        try {
            System.load(new File(context.getApplicationInfo().nativeLibraryDir,
                    "libsaturn_glfw.so").getAbsolutePath());
        } catch (Throwable missing) {
            // The start still proceeds; the game names the window library it cannot find.
        }
    }

    /** The Surface the game's window is drawn into; null takes it away again. */
    public static native void nativeSurface(android.view.Surface surface);

    public static native void nativeKey(int key, int scancode, int action, int mods);

    public static native void nativeChar(int codepoint);

    public static native void nativeButton(int button, int action, int mods);

    public static native void nativeCursor(double x, double y);

    public static native void nativeScroll(double dx, double dy);

    /**
     * -1 until the game has a window, then 1 while it holds the pointer and 0 while a
     * screen owns it.
     *
     * The game asks GLFW to hide and confine the cursor when a world starts and to give it
     * back when a menu opens; the window shim remembers that and answers here, which is how
     * the on-screen controls know whether to answer a touch with a key or with the mouse.
     */
    public static native int nativeCursorMode();

    /**
     * The options that take their value in the next piece of the command line.
     *
     * A JVM option handed to `JNI_CreateJavaVM` has to be one string, so these pairs are
     * joined back together. Missing this turns the value - `java.base/...=ALL-UNNAMED` -
     * into what looks like the class to run, and the start dies on a main class that is
     * really a module name.
     */
    private static final String[] PAIRED = {
        "--add-opens", "--add-exports", "--add-modules", "--limit-modules",
        "--patch-module", "--add-reads", "--enable-native-access", "--sun-cmd",
    };

    /**
     * Start the game described by `command`, in this process.
     *
     * @param home the unpacked runtime, whose `lib/server/libjvm.so` is what gets loaded
     */
    public static int launch(android.content.Context context, File home,
            List<String> command) {
        if (HERE) {
            loadWindow(new File(context.getApplicationInfo().nativeLibraryDir,
                    "libsaturn_glfw.so").getAbsolutePath());
        }
        List<String> options = new ArrayList<>();
        List<String> args = new ArrayList<>();
        String main = null;
        for (int i = 1; i < command.size(); i++) {      // 0 is the runtime's own program
            String piece = command.get(i);
            if (main != null) {
                args.add(piece);
                continue;
            }
            if (piece.equals("-cp") || piece.equals("-classpath") || piece.equals("-p")) {
                if (i + 1 < command.size()) {
                    // A module path is not the same thing, but the game's own start uses
                    // -cp; -p only appears in a version file that means the classpath.
                    options.add("-Djava.class.path=" + command.get(++i));
                }
                continue;
            }
            if (takesValue(piece)) {
                options.add(i + 1 < command.size() ? piece + " " + command.get(++i) : piece);
                continue;
            }
            if (piece.startsWith("-")) {
                options.add(piece);
                continue;
            }
            main = piece;
        }
        if (main == null) {
            return 9;
        }
        return start(home.getAbsolutePath(), options.toArray(new String[0]), main,
                args.toArray(new String[0]));
    }

    private static boolean takesValue(String piece) {
        for (String paired : PAIRED) {
            if (paired.equals(piece)) {
                return true;
            }
        }
        return false;
    }
}
