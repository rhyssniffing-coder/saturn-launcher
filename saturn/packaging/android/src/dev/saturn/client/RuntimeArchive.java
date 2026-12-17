package dev.saturn.client;

import java.io.BufferedInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicLong;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * The archive a Java runtime arrives in, whichever shape its publisher chose.
 *
 * There are two, and both matter for the versions a player will ask for. The older builds
 * are one `.tar.xz` per architecture: the file is the runtime. The newer ones - Java 21
 * and 25, which is what every version from 1.20.5 on asks for - are one `.zip` holding the
 * runtime in two halves, a `universal.tar.xz` of everything that does not depend on the
 * processor and a `bin-arm64.tar.xz` of the parts that do. They are rebuilt separately,
 * which is why they ship that way, and a device wants the shared half plus its own and
 * nothing else in the file.
 *
 * Both are read here instead of by asking the device, for the reason `TarXz` gives: Android
 * has no `xz`, and no `unzip` an app is allowed to start.
 */
public final class RuntimeArchive {

    private RuntimeArchive() {
    }

    /**
     * Unpack the runtime in `archive` into `into`.
     *
     * @param abi  the architecture this device is, in the names these bundles use
     * @param done bytes written, so a screen can move while it happens
     */
    public static void unpack(File archive, File into, String abi, AtomicLong done)
            throws IOException {
        if (!archive.getName().endsWith(".zip")) {
            TarXz.unpack(archive, into, done);
            return;
        }
        String own = "bin-" + abi + ".tar.xz";
        into.mkdirs();
        File folder = into.getParentFile();
        List<File> halves = new ArrayList<>();
        try (ZipInputStream bundle = new ZipInputStream(new BufferedInputStream(
                new FileInputStream(archive), 1 << 16))) {
            for (ZipEntry entry = bundle.getNextEntry(); entry != null;
                    entry = bundle.getNextEntry()) {
                String name = entry.getName();
                if (name.contains("/") || !isHalf(name, own)) {
                    continue;              // the other architectures, and the note beside them
                }
                File half = new File(folder, name);
                copy(bundle, half);
                halves.add(half);
            }
        }
        if (halves.size() != 2) {
            for (File half : halves) {
                half.delete();
            }
            throw new IOException("the runtime bundle did not hold this device's two halves"
                    + " of itself (" + own + " and universal.tar.xz)");
        }
        try {
            for (File half : halves) {
                TarXz.unpack(half, into, done);
            }
        } finally {
            for (File half : halves) {
                half.delete();
            }
        }
    }

    /**
     * One entry, written out as its own file.
     *
     * Reading an xz stream straight out of a zip is the clever version, and it is wrong
     * here: the decoder finishes a stream before the entry it is sitting on is finished, and
     * what the next entry then hands over is the tail of the previous one. A file in
     * between costs twenty MB for a moment and is opened the same way as every other
     * archive this class reads.
     */
    private static void copy(InputStream source, File target) throws IOException {
        byte[] buffer = new byte[1 << 16];
        try (OutputStream out = new java.io.BufferedOutputStream(
                new java.io.FileOutputStream(target), 1 << 16)) {
            for (int read = source.read(buffer); read > 0; read = source.read(buffer)) {
                out.write(buffer, 0, read);
            }
        }
    }

    private static boolean isHalf(String name, String own) {
        return name.equals(own) || name.equals("universal.tar.xz");
    }


}
