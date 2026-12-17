package dev.saturn.client;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileWriter;
import java.io.IOException;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * The launcher's own record, and the Java game's last transcript.
 *
 * The desktop launcher's Log page streams the engine; a phone engine logs through
 * Android, which an app cannot read back. What can be read is what this launcher did
 * (which version started, how it ended, what failed) and the transcript JavaGame
 * writes beside the instance. The Log tab shows those, newest at the bottom.
 */
final class LauncherLog {
    private static final long KEEP = 128 * 1024;

    static synchronized void write(File files, String line) {
        File log = new File(files, "launcher.log");
        try {
            if (log.length() > KEEP * 2) {
                trim(log);
            }
            FileWriter writer = new FileWriter(log, true);
            try {
                String stamp = new SimpleDateFormat("HH:mm:ss", Locale.US)
                        .format(new Date());
                writer.append(stamp).append("  ").append(line).append('\n');
            } finally {
                writer.close();
            }
        } catch (IOException ignored) {
            // A log that cannot be written must not take the launcher with it.
        }
    }

    static String read(File files, File gameDir) {
        StringBuilder out = new StringBuilder();
        addTail(out, new File(files, "launcher.log"), 32 * 1024);
        File javaLog = new File(new File(gameDir, "logs"), "saturn-java.log");
        if (javaLog.isFile() && javaLog.length() > 0) {
            if (out.length() > 0) {
                out.append('\n');
            }
            out.append("— Java game —\n");
            addTail(out, javaLog, 48 * 1024);
        }
        if (out.length() == 0) {
            return "Nothing yet. Start a version and what it says on the way in and out"
                    + " appears here.";
        }
        return out.toString();
    }

    private static void addTail(StringBuilder out, File file, int bytes) {
        if (!file.isFile()) {
            return;
        }
        long length = file.length();
        long from = Math.max(0, length - bytes);
        byte[] buffer = new byte[(int) (length - from)];
        try (FileInputStream in = new FileInputStream(file)) {
            long skipped = 0;
            while (skipped < from) {
                long step = in.skip(from - skipped);
                if (step <= 0) {
                    break;
                }
                skipped += step;
            }
            int read = 0;
            while (read < buffer.length) {
                int got = in.read(buffer, read, buffer.length - read);
                if (got < 0) {
                    break;
                }
                read += got;
            }
            String text = new String(buffer, 0, read,
                    java.nio.charset.StandardCharsets.UTF_8);
            if (from > 0) {
                int newline = text.indexOf('\n');
                if (newline >= 0) {
                    text = text.substring(newline + 1);
                }
            }
            out.append(text);
            if (out.length() > 0 && out.charAt(out.length() - 1) != '\n') {
                out.append('\n');
            }
        } catch (IOException ignored) {
        }
    }

    private static void trim(File log) {
        byte[] tail = new byte[(int) KEEP];
        try (java.io.RandomAccessFile file = new java.io.RandomAccessFile(log, "rw")) {
            long length = file.length();
            long from = Math.max(0, length - KEEP);
            file.seek(from);
            int read = file.read(tail);
            file.setLength(0);
            file.write(tail, 0, Math.max(read, 0));
        } catch (IOException ignored) {
        }
    }

    private LauncherLog() {
    }
}
