package dev.saturn.client;

import android.content.Context;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipInputStream;

/**
 * The native libraries a Java version needs, built for Android rather than for Linux.
 *
 * This is the piece that decides whether a Java version shows a picture. The game's own
 * jars carry `natives-linux`, and those are glibc - measured, not remembered:
 * `liblwjgl.so` from `lwjgl-3.4.3-natives-linux.jar` needs `libc.so.6` and symbol
 * versions `GLIBC_2.4` to `GLIBC_2.28`, and JNA's jar ships `com/sun/jna/linux-x86-64/`
 * and nothing for Android. A phone has bionic, so none of those files can be loaded, and
 * what the game reports is only that it could not find a library it is actually holding.
 *
 * Two kinds of file are fetched here, and the difference between them is the reason a
 * first attempt failed rather than worked:
 *
 *   - LWJGL's own glue (`liblwjgl.so` and its module siblings) has to match the LWJGL
 *     version in the game's classpath. Built against another one, it loads and then says
 *     `Incompatible Java and native library versions detected`, because the Java side
 *     calls into a function the older native does not have.
 *   - The third-party libraries LWJGL wraps (FreeType, shaderc, SPIRV-Cross, TinyFD, SDL)
 *     are not LWJGL-versioned, so any recent Android build works - but they have to be
 *     staged under the names LWJGL looks them up by, which are not the names they are
 *     published under.
 *
 * Nothing is copied into this repository. Every file comes from its own project's
 * published release at run time, the same way the Java runtime does, and what each one
 * allows is its own business upstream of us.
 */
public final class Natives {
    private static final String NERION = "https://github.com/feeldev12/"
            + "nerion-android-lwjgl-build/releases/download/";
    /** The build of LWJGL 3.4.3 for Android, as its own zip of already-named libraries. */
    private static final String FLAME = "https://github.com/FlameLaunchers/"
            + "FlameLauncher-SDL3/releases/download/";
    /** Where JNA publishes its Android archive, beside the jar the game already has. */
    private static final String JNA = "https://repo1.maven.org/maven2/net/java/dev/jna/jna/";

    /**
     * The published LWJGL glue, by the version it was built against.
     *
     * A zip is one file holding libraries already named the way LWJGL looks for them; a
     * tag is the set of per-architecture files to fetch one by one. Where a version has no
     * entry, the start says so instead of loading something that will refuse to work.
     */
    private static final String[][] GLUE = {
        {"3.4.3", "zip", FLAME + "lwjgl-v3.4.3-1/lwjgl-android-%s.zip", "arm64-v8a"},
        {"3.4.1", "tag", NERION + "lwjgl-3.4.1-android/", "arm64-v8a,x86_64,arm,x86"},
        {"3.3.3", "tag", NERION + "lwjgl-3.3.3-android/", "arm64-v8a,x86_64,arm,x86"},
    };

    /** The glue libraries, by the name each publisher gives them. */
    private static final String[] GLUE_LIBRARIES = {
        "lwjgl", "lwjgl_opengl", "lwjgl_stb", "lwjgl_vma", "lwjgl_spng", "lwjgl_tinyfd",
    };

    /**
     * The libraries LWJGL wraps, as `<published name, name LWJGL looks for>`.
     *
     * Getting these two the wrong way round is invisible until the game asks for a shader
     * compiler: the file on the disk is right and the one being searched for is not.
     */
    private static final String[][] WRAPPED = {
        {"freetype", "libfreetype.so"},
        {"shaderc", "libshaderc_shared.so"},
        {"spirv-cross", "libspvc.so"},
    };

    /** The SDL runtime, for the versions whose window comes from SDL rather than GLFW. */
    private static final String SDL = FLAME + "sdl3-v3.4.16-3/libSDL3-android-%s.so";

    /** MobileGlues: the LGPL desktop-GL-on-GLES renderer, fetched as its published APK. */
    private static final String MOBILEGLUES = "https://github.com/MobileGL-Dev/"
            + "MobileGlues-release/releases/download/V2.0.0/MobileGlues_2.0.0.apk";

    private Natives() {
    }

    /**
     * Where they live: on internal storage, which is the only mount here that allows a
     * library to be loaded. External storage is mounted for data, and a library asked for
     * there is refused before it is read.
     */
    public static File folder(Context context, String lwjgl) {
        return new File(context.getFilesDir(),
                "natives/" + Runtimes.abi() + "/" + (lwjgl.isEmpty() ? "any" : lwjgl));
    }

    /** Whether the core is here well enough to be worth starting the game. */
    public static boolean ready(Context context, String lwjgl) {
        return new File(folder(context, lwjgl), "liblwjgl.so").isFile();
    }

    /**
     * Fetch what is missing for the LWJGL version the game is going to run.
     *
     * @param lwjgl the version in the version file's own library list, which is the only
     *              thing that decides whether a staged library will be accepted
     */
    /**
     * Fetch what is missing for the LWJGL version the game is going to run.
     *
     * @param lwjgl the version in the version file's own library list, which is the only
     *              thing that decides whether a staged library will be accepted
     * @return null when everything the game needs is here, or the one thing that is not.
     *         A missing library is said and the start goes ahead anyway: the game's own
     *         crash report names the file it wanted, which is a better answer than this
     *         launcher guessing that a start is pointless.
     */
    public static String stage(Context context, String lwjgl, Mojang.Progress progress,
            AtomicBoolean cancel) throws IOException {
        String abi = assetAbi();
        if (abi == null) {
            return "no Android build of the game's libraries is published for this device ("
                    + Runtimes.abi() + ")";
        }
        File here = folder(context, lwjgl);
        here.mkdirs();
        String[] glue = glueFor(lwjgl, abi);
        if (glue == null) {
            return "no Android build of LWJGL " + lwjgl + " is published for " + abi
                    + ". Published: " + builds();
        }
        if ("zip".equals(glue[1])) {
            unzip(context, String.format(glue[2], abi), here, progress, cancel);
        } else {
            List<Mojang.Item> needed = new ArrayList<>();
            for (String library : GLUE_LIBRARIES) {
                File target = new File(here, "lib" + library + ".so");
                if (whole(target)) {
                    continue;
                }
                needed.add(new Mojang.Item(glue[2] + "lib" + library + "-" + abi + ".so",
                        "", -1, target));
            }
            List<Mojang.Item> failed = fetch(needed, progress, cancel);
            // Some bindings (spng, vma) are not published for every ABI, and the game
            // loads them only if it uses them. A missing optional module is not a reason
            // to stop: ready() below verifies the one library the game cannot start
            // without, and the rest are fetched best-effort.
            if (!failed.isEmpty() && !whole(new File(here, "liblwjgl.so"))) {
                return "the game's core libraries did not arrive (" + failed.size()
                        + " of " + needed.size() + ")";
            }
        }
        if (!ready(context, lwjgl)) {
            return "the game's core native library is not in " + path(context, lwjgl);
        }
        wrapped(context, NERION + "lwjgl-3.4.1-android/", abi, lwjgl, progress, cancel);
        sdl(context, abi, lwjgl, progress, cancel);
        window(context, lwjgl);
        audio(context, lwjgl);
        return renderer(context, lwjgl, progress, cancel);
    }

    /**
     * Our own window shim, under the name the game's LWJGL dlopens.
     *
     * No one publishes a `libglfw.so` for Android - the launchers that show Java Minecraft
     * on a phone each carry their own, built from sources they do not let anyone reuse - so
     * this one is ours, shipped in the APK's lib dir. It is staged as a symlink, not a
     * copy: Jvm.attachWindow has already loaded it, and the linker dedupes by realpath, so
     * the game's dlopen of libglfw.so resolves to that same instance and shares the Surface
     * the launcher handed down. A copy would be a second instance with an empty window.
     */
    private static void window(Context context, String lwjgl) throws IOException {
        link(new File(context.getApplicationInfo().nativeLibraryDir, "libsaturn_glfw.so"),
                new File(folder(context, lwjgl), "libglfw.so"), "window");
    }

    /**
     * The audio shim, under the name the game's LWJGL dlopens.
     *
     * There is no OpenAL on a phone. Our own libopenal.so reports no device, so the game
     * catches its own "failed to open device" and turns sound off instead of dying inside
     * the OpenAL class initializer. Staged the same way as the window shim.
     */
    private static void audio(Context context, String lwjgl) throws IOException {
        link(new File(context.getApplicationInfo().nativeLibraryDir, "libsaturn_openal.so"),
                new File(folder(context, lwjgl), "libopenal.so"), "audio");
    }

    /** A shim under the name the game's LWJGL asks for, pointing at the APK's copy. */
    private static void link(File source, File target, String what) throws IOException {
        if (!source.isFile()) {
            return;
        }
        target.delete();
        try {
            android.system.Os.symlink(source.getAbsolutePath(), target.getAbsolutePath());
        } catch (android.system.ErrnoException e) {
            throw new IOException("could not link the " + what + " shim: " + e.getMessage(), e);
        }
    }

    /**
     * The GL renderer, the way the Java-on-Android launchers do it.
     *
     * A phone has GLES, not the desktop OpenGL a Java version asks for. MobileGlues is an
     * LGPL implementation of desktop GL on top of GLES 3.x: loaded into the linker's global
     * group before the game starts, its gl* names are the ones LWJGL's undefined symbols
     * bind to, and it converts the game's desktop GLSL to GLSL ES on the way through. It is
     * fetched as its own project's published APK at run time and dynamically loaded, never
     * copied into this repository, which is what its licence allows. The APK holds every
     * architecture; the one this device runs is extracted beside the glue so the runtime
     * bridge can dlopen it by the library path the game is started with.
     *
     * @return null when the renderer is here, or the one thing that is not - said, not
     *         fatal: the start goes ahead and the game's own log names what it could not load.
     */
    private static String renderer(Context context, String lwjgl, Mojang.Progress progress,
            AtomicBoolean cancel) {
        String abi = Runtimes.abi();
        String lib = "arm64".equals(abi) ? "arm64-v8a"
                : "x86_64".equals(abi) ? "x86_64" : null;
        if (lib == null) {
            return "no MobileGlues build for this device (" + abi + ")";
        }
        File here = folder(context, lwjgl);
        File target = new File(here, "libmobileglues.so");
        if (!whole(target)) {
            here.mkdirs();
            File apk = new File(here, "mobileglues.apk");
            try {
                List<Mojang.Item> one = new ArrayList<>();
                one.add(new Mojang.Item(MOBILEGLUES, "", -1, apk));
                if (!fetch(one, progress, cancel).isEmpty()) {
                    return "the GL renderer did not download";
                }
                try (ZipFile bundle = new ZipFile(apk)) {
                    ZipEntry entry = bundle.getEntry("lib/" + lib + "/libmobileglues.so");
                    if (entry == null) {
                        return "MobileGlues has no build for " + lib;
                    }
                    try (InputStream in = bundle.getInputStream(entry)) {
                        copy(in, target);
                    }
                }
                target.setExecutable(true, true);
                if (!whole(target)) {
                    return "the GL renderer did not extract";
                }
            } catch (IOException failed) {
                return "the GL renderer: " + failed.getMessage();
            } finally {
                apk.delete();
            }
        }
        return glLibraries(here, target);
    }

    /**
     * The names LWJGL's desktop Linux OpenGL binding asks the system for.
     *
     * `org.lwjgl.opengl.GL` was built for a desktop and loads its GL library as
     * `libGLX.so.0`, `libGL.so.1` or `libGL.so` - names that do not exist on a phone. Each
     * is staged as a symlink to the renderer, so that lookup lands on MobileGlues and its
     * desktop-GL answer is what the game binds to. Its capability path then reads
     * `glGetString` through the same library, which is why the renderer, not the system's
     * plain GLES, has to be the one that load finds.
     */
    private static String glLibraries(File here, File renderer) {
        for (String name : new String[] {"libGLX.so.0", "libGL.so.1", "libGL.so"}) {
            File link = new File(here, name);
            link.delete();
            try {
                android.system.Os.symlink(renderer.getAbsolutePath(), link.getAbsolutePath());
            } catch (android.system.ErrnoException failed) {
                return "could not link " + name + " to the renderer: " + failed.getMessage();
            }
        }
        return null;
    }

    /** The libraries LWJGL wraps, which do not depend on its own version. */
    private static void wrapped(Context context, String base, String abi, String lwjgl,
            Mojang.Progress progress, AtomicBoolean cancel) throws IOException {
        File here = folder(context, lwjgl);
        List<Mojang.Item> needed = new ArrayList<>();
        for (String[] library : WRAPPED) {
            File target = new File(here, library[1]);
            if (whole(target)) {
                continue;
            }
            needed.add(new Mojang.Item(base + "lib" + library[0] + "-" + abi + ".so",
                    "", -1, target));
        }
        check(fetch(needed, progress, cancel), needed.size());
    }

    /**
     * The SDL runtime, when the version needs one.
     *
     * Versions from the 26.x line open their window through SDL, so this is not optional
     * for them - and it is published for fewer devices than LWJGL is, which is said out
     * loud rather than left as a missing library in a crash report.
     */
    private static void sdl(Context context, String abi, String lwjgl, Mojang.Progress progress,
            AtomicBoolean cancel) throws IOException {
        File target = new File(folder(context, lwjgl), "libSDL3.so");
        if (whole(target) || !"arm64-v8a".equals(abi)) {
            return;
        }
        List<Mojang.Item> needed = new ArrayList<>();
        needed.add(new Mojang.Item(String.format(SDL, abi), "", -1, target));
        check(fetch(needed, progress, cancel), 1);
    }

    /**
     * JNA's dispatch library, which the game loads before LWJGL at all.
     *
     * Mojang's `jna-5.19.1.jar` carries desktop builds only, so the game's own bootstrap
     * dies with `dlopen failed: library "libc.so.6" not found`. JNA publishes an Android
     * archive beside that same jar, and an `.aar` is a zip whose `jni/<abi>/` holds the
     * very same library built for bionic.
     */
    public static void stageJna(Context context, String version, String lwjgl, Mojang.Progress progress,
            AtomicBoolean cancel) throws IOException {
        String abi = assetAbi();
        if (abi == null || version == null || version.isEmpty()) {
            return;
        }
        File here = folder(context, lwjgl);
        File dispatch = new File(here, "libjnidispatch.so");
        if (whole(dispatch)) {
            return;
        }
        here.mkdirs();
        File archive = new File(here, "jna-" + version + ".aar");
        List<Mojang.Item> one = new ArrayList<>();
        one.add(new Mojang.Item(JNA + version + "/jna-" + version + ".aar", "", -1, archive));
        check(fetch(one, progress, cancel), 1);
        try {
            ZipFile bundle = new ZipFile(archive);
            try {
                extract(bundle, "jni/" + androidAbi(abi) + "/libjnidispatch.so", dispatch);
            } finally {
                bundle.close();
            }
        } finally {
            archive.delete();
        }
        if (!whole(dispatch)) {
            throw new IOException("JNA's Android archive had no build for " + abi + ".");
        }
        dispatch.setExecutable(true, true);
    }

    /** Every library the game asks for by name is looked up in this folder. */
    public static String path(Context context, String lwjgl) {
        return folder(context, lwjgl).getAbsolutePath();
    }

    /**
     * The published build for an LWJGL version on this device, or null when there is none.
     *
     * The architecture is part of the answer, not an afterthought: a version can be
     * published for one phone chip and not the other, and asking for the file that does
     * not exist would report a failed download where the truth is that nobody has built
     * this combination yet.
     */
    private static String[] glueFor(String lwjgl, String abi) {
        for (String[] glue : GLUE) {
            if (glue[0].equals(lwjgl) && glue[3].contains(abi)) {
                return glue;
            }
        }
        return null;
    }

    /**
     * What is published, version by version and architecture by architecture.
     *
     * Worth spelling out in the failure, because the honest reason a phone cannot play a
     * Java version is usually that nobody has built this combination yet - and that is a
     * thing the player can take upstream, unlike a missing library with no name on it.
     */
    private static String builds() {
        StringBuilder names = new StringBuilder();
        for (String[] glue : GLUE) {
            names.append(names.length() == 0 ? "" : "; ").append(glue[0]).append(" for ")
                    .append(glue[3].replace(",", ", "));
        }
        return names.toString();
    }

    /** A zip of already-named libraries, unpacked into the folder as it stands. */
    private static void unzip(Context context, String url, File into,
            Mojang.Progress progress, AtomicBoolean cancel) throws IOException {
        File archive = new File(into, "lwjgl.zip");
        List<Mojang.Item> one = new ArrayList<>();
        one.add(new Mojang.Item(url, "", -1, archive));
        check(fetch(one, progress, cancel), 1);
        try (ZipInputStream entries = new ZipInputStream(
                new java.io.BufferedInputStream(new java.io.FileInputStream(archive),
                        1 << 16))) {
            for (ZipEntry entry = entries.getNextEntry(); entry != null;
                    entry = entries.getNextEntry()) {
                String name = entry.getName();
                if (entry.isDirectory() || !name.endsWith(".so") || name.contains("/")) {
                    continue;
                }
                File target = new File(into, name);
                copy(entries, target);
                target.setExecutable(true, true);
            }
        } finally {
            archive.delete();
        }
    }

    private static void copy(InputStream in, File target) throws IOException {
        byte[] buffer = new byte[1 << 16];
        try (OutputStream out = new java.io.BufferedOutputStream(
                new java.io.FileOutputStream(target), 1 << 16)) {
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                out.write(buffer, 0, read);
            }
        }
    }

    private static void extract(ZipFile archive, String entry, File target)
            throws IOException {
        ZipEntry found = archive.getEntry(entry);
        if (found == null) {
            return;
        }
        try (InputStream in = archive.getInputStream(found)) {
            copy(in, target);
        }
    }

    private static List<Mojang.Item> fetch(List<Mojang.Item> items, Mojang.Progress progress,
            AtomicBoolean cancel) {
        return items.isEmpty() ? items : Mojang.download(items, progress, cancel);
    }

    private static void check(List<Mojang.Item> failed, int of) throws IOException {
        if (!failed.isEmpty()) {
            throw new IOException("The game's native libraries did not all arrive ("
                    + failed.size() + " of " + of + "). Trying again gets the rest.");
        }
    }

    private static boolean whole(File file) {
        return file.isFile() && file.length() > 0;
    }

    /** The ABI string the published files use, or null for a device none are built for. */
    private static String assetAbi() {
        String abi = Runtimes.abi();
        if ("arm64".equals(abi)) {
            return "arm64-v8a";
        }
        return "x86_64".equals(abi) || "arm".equals(abi) ? abi : null;
    }

    /** JNA names the same architecture differently again: `arm64`, not `arm64-v8a`. */
    private static String androidAbi(String abi) {
        return "arm64-v8a".equals(abi) ? "arm64" : "x86_64".equals(abi) ? "x86" : "arm";
    }
}
