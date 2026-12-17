package dev.saturn.client;

import java.io.BufferedInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicLong;
import org.tukaani.xz.XZInputStream;

/**
 * A `.tar.xz` opened without asking the device to do it.
 *
 * Android's `tar` is toybox, and toybox implements `-J` by starting a program called `xz`
 * - which the system image does not contain, so unpacking a runtime that way fails with
 * `tar: exec xz: No such file or directory` after the whole 21 MB has arrived. Measured on
 * this device at API 34, and it is the same on the ones around it: xz is a desktop tool
 * that never made it into Android's stripped command set. The answer is not to hope for a
 * device that has it. Both formats are simple enough to read here - one 512-byte header
 * block per file, one LZMA2 stream - so the launcher does it itself and stops depending
 * on what the manufacturer chose to ship.
 *
 * Two things in a tar file are deliberately ignored. Symlinks are skipped rather than
 * followed: in an OpenJDK Android build every single one of them is a `legal/` text file
 * pointing at another licence file, none is under `bin` or `lib`, and creating links would
 * mean trusting an archive to name paths outside the folder it is unpacked into. Owners,
 * groups and times are the packer's rather than this device's, so only the permission bits
 * a file needs to be runnable are carried across.
 */
public final class TarXz {
    private static final int BLOCK = 512;

    private TarXz() {
    }

    /**
     * Unpack an archive into a folder.
     *
     * @param done counter of bytes written, so a screen can move while it happens
     */
    public static void unpack(File archive, File into, AtomicLong done) throws IOException {
        // The second argument to the decoder is the memory it may use, not a buffer: a
        // runtime archive is compressed with a dictionary of tens of megabytes, and -1 lets
        // it have what the file it is reading asks for.
        unpack(new XZInputStream(new BufferedInputStream(
                new FileInputStream(archive), 1 << 16), -1), into, done);
    }

    /**
     * The same, for an xz stream that is already open - which is how a runtime arrives
     * inside one of the multi-architecture bundles, where the archive to read is an entry
     * of a zip rather than a file on disk.
     */
    public static void unpack(InputStream xz, File into, AtomicLong done) throws IOException {
        InputStream source = xz;
        byte[] header = new byte[BLOCK];
        try {
            String longName = null;
            while (readFully(source, header)) {
                if (isEmpty(header)) {
                    return;                     // the archive ends with two empty blocks
                }
                long size = octal(header, 124, 12);
                char type = (char) (header[156] & 0xff);
                if (type == 'L') {
                    longName = text(source, size);
                    pad(source, size);
                    continue;
                }
                String name = longName == null ? name(header) : longName;
                longName = null;
                if (name.isEmpty()) {
                    advance(source, size);      // "./" itself, which every writer includes
                    continue;
                }
                if (!writable(name)) {
                    throw new IOException("the archive names a file that should not be made"
                            + " here: " + name);
                }
                File target = new File(into, name);
                if (type == 'x' || type == 'g') {
                    advance(source, size);      // extended headers: text about the next files
                } else if (type == '5') {
                    target.mkdirs();
                } else if (type == '2' || type == '1') {
                    advance(source, size);      // link: its payload is a path, not a file
                } else {
                    write(source, target, size, done, octal(header, 100, 8));
                }
            }
        } finally {
            source.close();
        }
    }

    /**
     * One file. The mode comes from the archive, because the only ones that matter here
     * are the runtime's own: `bin/java` and the `.so` files it starts with have to be
     * executable or the launch dies before it says anything.
     */
    private static void write(InputStream source, File target, long size, AtomicLong done,
            long mode) throws IOException {
        if (target.getParentFile() != null) {
            target.getParentFile().mkdirs();
        }
        byte[] buffer = new byte[1 << 16];
        long left = size;
        try (OutputStream out = new FileOutputStream(target)) {
            while (left > 0) {
                int read = source.read(buffer, 0, (int) Math.min(buffer.length, left));
                if (read <= 0) {
                    throw new IOException("the archive ended in the middle of "
                            + target.getName());
                }
                out.write(buffer, 0, read);
                left -= read;
                done.addAndGet(read);
            }
        }
        pad(source, size);
        // The archive's own bits are applied, but not insisted on: one refused chmod in
        // the middle of a runtime should not throw away the 160 MB already written. What
        // has to be runnable is checked once at the end, where there is a single answer
        // to give rather than a hundred.
        if ((mode & 0111) != 0) {
            target.setExecutable(true, true);
        }
    }

    private static File place(File into, String name) {
        return name.isEmpty() ? null : new File(into, name);
    }

    /** The name field, with the `./` every tar writer puts on everything taken off. */
    private static String name(byte[] header) {
        String prefix = text(header, 345, 155);
        String file = text(header, 0, 100);
        String whole = prefix.isEmpty() ? file : prefix + "/" + file;
        return whole.startsWith("./") ? whole.substring(2) : whole;
    }

    /**
     * Whether a name out of the archive is something to make on this device.
     *
     * Tested as text rather than by asking the filesystem where the path would land,
     * because that answer differs between Android and a desktop and the text is what the
     * archive actually promised. An absolute name, a `..` segment, a drive prefix or a
     * control character is not a file: a runtime archive has no business naming one, and
     * the build that does is not going to be unpacked into someone's phone.
     */
    private static boolean writable(String name) {
        if (name.startsWith("/") || name.indexOf('\\') >= 0 || name.indexOf(':') >= 0
                || name.indexOf('\0') >= 0) {
            return false;
        }
        for (String piece : name.split("/")) {
            if (piece.equals("..")) {
                return false;
            }
        }
        return true;
    }

    private static String text(byte[] header, int from, int length) {
        int end = from;
        while (end < from + length && header[end] != 0) {
            end++;
        }
        return new String(header, from, end - from, StandardCharsets.UTF_8).trim();
    }

    private static String text(InputStream source, long size) throws IOException {
        byte[] raw = new byte[(int) size];
        readFully(source, raw);
        return new String(raw, StandardCharsets.UTF_8).trim();
    }

    /** An ASCII octal field, which is what tar uses instead of binary. */
    private static long octal(byte[] header, int from, int length) {
        long value = 0;
        for (int at = from; at < from + length; at++) {
            byte digit = header[at];
            if (digit < '0' || digit > '7') {
                continue;
            }
            value = value * 8 + (digit - '0');
        }
        return value;
    }

    private static boolean isEmpty(byte[] header) {
        for (byte b : header) {
            if (b != 0) {
                return false;
            }
        }
        return true;
    }

    private static boolean readFully(InputStream in, byte[] to) throws IOException {
        int got = 0;
        while (got < to.length) {
            int read = in.read(to, got, to.length - got);
            if (read < 0) {
                return got == 0;
            }
            got += read;
        }
        return true;
    }

    /** Past the zero padding that fills the rest of the last block of a file. */
    private static void pad(InputStream source, long size) throws IOException {
        long extra = (BLOCK - size % BLOCK) % BLOCK;
        if (extra > 0 && source.read(new byte[(int) extra]) < 0) {
            throw new IOException("the archive ended in its padding");
        }
    }

    private static void advance(InputStream source, long size) throws IOException {
        skip(source, size);
        pad(source, size);
    }

    private static void skip(InputStream source, long size) throws IOException {
        long left = size;
        byte[] buffer = new byte[1 << 14];
        while (left > 0) {
            long skipped = source.skip(left);
            if (skipped <= 0) {
                int read = source.read(buffer, 0, (int) Math.min(buffer.length, left));
                if (read < 0) {
                    throw new IOException("the archive ended inside a header");
                }
                left -= read;
                continue;
            }
            left -= skipped;
        }
    }
}
