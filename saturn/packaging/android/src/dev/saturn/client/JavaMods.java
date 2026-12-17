package dev.saturn.client;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import org.json.JSONObject;

/**
 * The Java mods of one instance, in the folder the game's own loaders read.
 *
 * The desktop launcher's Mods page is for Fabric, Quilt, Forge and NeoForge profiles;
 * this mirrors it: `.jar` files in `<instance>/mods`, enabled by their name, plus the
 * <instance>/mods folder the Modrinth installer writes into. Saturn's native content
 * mods live in `saturn-mods` and keep using {@link Mods}.
 */
final class JavaMods {
    private static final String DISABLED = ".disabled";

    static boolean modded(String loader) {
        return loader != null && (loader.equals("fabric") || loader.equals("quilt")
                || loader.equals("forge") || loader.equals("neoforge"));
    }

    static String modrinthLoader(String loader) {
        return modded(loader) ? loader : "";
    }

    static File folder(File gameDir) {
        return new File(gameDir, "mods");
    }

    /**
     * The Minecraft version a profile is built on.
     *
     * A loader profile's own JSON says it in `inheritsFrom`; Mojang's says it in `id`.
     * The version's folder name is not enough on a loader profile, which is named after
     * the loader, so reading the file is the only route that stays right.
     */
    static String gameVersion(Saturn.Version version) {
        if (version == null) {
            return "";
        }
        File json = new File(version.dir, version.label + ".json");
        if (json.isFile() && json.length() < (1 << 20)) {
            try {
                JSONObject root = new JSONObject(new String(
                        java.nio.file.Files.readAllBytes(json.toPath()),
                        java.nio.charset.StandardCharsets.UTF_8));
                for (String key : new String[] {"inheritsFrom", "clientVersion", "id"}) {
                    String value = root.optString(key, "");
                    if (!value.isEmpty()) {
                        return value;
                    }
                }
            } catch (Exception ignored) {
                // Fall back to the folder's own name.
            }
        }
        return version.label;
    }

    static final class Item {
        public File file;
        public String title;
        public String description = "";
        public String version = "";
        public String filename;
        public boolean enabled;
    }

    static List<Item> list(File gameDir) {
        List<Item> found = new ArrayList<>();
        File dir = folder(gameDir);
        File[] files = dir.listFiles();
        if (files == null) {
            return found;
        }
        for (File file : files) {
            if (!file.isFile()) {
                continue;
            }
            String name = file.getName();
            String base = name.endsWith(DISABLED)
                    ? name.substring(0, name.length() - DISABLED.length()) : name;
            if (!base.toLowerCase(Locale.ROOT).endsWith(".jar")) {
                continue;
            }
            Item item = new Item();
            item.file = file;
            item.filename = base;
            item.enabled = !name.endsWith(DISABLED);
            item.title = base.substring(0, base.length() - 4);
            readMetadata(file, item);
            found.add(item);
        }
        found.sort((a, b) -> a.title.compareToIgnoreCase(b.title));
        return found;
    }

    static void setEnabled(Item item, boolean on) throws IOException {
        String base = item.filename;
        File target = new File(item.file.getParentFile(),
                on ? base : base + DISABLED);
        if (item.file.equals(target)) {
            item.enabled = on;
            return;
        }
        if (target.exists()) {
            throw new IOException(target.getName() + " already exists.");
        }
        if (!item.file.renameTo(target)) {
            throw new IOException("Could not rename " + item.file.getName() + ".");
        }
        item.file = target;
        item.enabled = on;
    }

    static boolean remove(Item item) {
        return item.file.delete();
    }

    /** Copy one picked file into the instance's mods folder, under a safe unique name. */
    static File addFromStream(File gameDir, String wanted, InputStream in) throws IOException {
        File dir = folder(gameDir);
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("Could not make the mods folder.");
        }
        String name = safeName(wanted == null ? "" : wanted, ".jar");
        File target = unique(dir, name);
        File part = new File(dir, target.getName() + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            byte[] buffer = new byte[64 * 1024];
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                out.write(buffer, 0, read);
            }
        }
        if (!looksLikeJar(part)) {
            part.delete();
            throw new IOException("That is not a readable Java mod (.jar).");
        }
        if (!part.renameTo(target)) {
            part.delete();
            throw new IOException("Could not finish writing " + name + ".");
        }
        return target;
    }

    /** A plain filename that ends in the wanted suffix, or a name that does. */
    static String safeName(String wanted, String extension) {
        String name = wanted == null ? "" : wanted.trim();
        name = name.replaceAll(".*[/\\\\]", "");
        name = name.replaceAll("[\\p{Cntrl}]", "").trim();
        if (name.isEmpty() || name.equals(".") || name.equals("..")) {
            name = "mod" + extension;
        }
        if (!name.toLowerCase(Locale.ROOT).endsWith(extension)) {
            name = name + extension;
        }
        if (name.length() > 180) {
            name = name.substring(0, 180 - extension.length()) + extension;
        }
        return name;
    }

    private static File unique(File dir, String name) {
        File target = new File(dir, name);
        if (!target.exists()) {
            return target;
        }
        String stem = name.endsWith(".jar")
                ? name.substring(0, name.length() - 4) : name;
        for (int i = 2; i < 1000; i++) {
            File next = new File(dir, stem + " (" + i + ").jar");
            if (!next.exists()) {
                return next;
            }
        }
        return new File(dir, stem + " (" + System.currentTimeMillis() + ").jar");
    }

    static boolean looksLikeJar(File file) {
        try (FileInputStream in = new FileInputStream(file)) {
            byte[] head = new byte[4];
            int read = in.read(head);
            if (read < 4) {
                return false;
            }
            return head[0] == 0x50 && head[1] == 0x4B
                    && ((head[2] == 0x03 && head[3] == 0x04)
                            || (head[2] == 0x05 && head[3] == 0x06));
        } catch (IOException missing) {
            return false;
        }
    }

    private static void readMetadata(File file, Item item) {
        try (ZipFile zip = new ZipFile(file)) {
            if (readFabric(zip, item) || readQuilt(zip, item) || readForge(zip, item)) {
                return;
            }
        } catch (Exception ignored) {
            // The filename is still a true name for a file the player put here.
        }
    }

    private static boolean readFabric(ZipFile zip, Item item) {
        try {
            String text = entry(zip, "fabric.mod.json");
            if (text == null) {
                return false;
            }
            JSONObject root = new JSONObject(text);
            item.title = root.optString("name", item.title);
            item.version = root.optString("version", "");
            item.description = root.optString("description", "");
            return true;
        } catch (Exception ignored) {
            return false;
        }
    }

    private static boolean readQuilt(ZipFile zip, Item item) {
        try {
            String text = entry(zip, "quilt.mod.json");
            if (text == null) {
                return false;
            }
            JSONObject loader = new JSONObject(text).optJSONObject("quilt_loader");
            if (loader == null) {
                return false;
            }
            JSONObject metadata = loader.optJSONObject("metadata");
            item.version = loader.optString("version", "");
            if (metadata != null) {
                item.title = metadata.optString("name", item.title);
                item.description = metadata.optString("description", "");
            }
            return true;
        } catch (Exception ignored) {
            return false;
        }
    }

    private static boolean readForge(ZipFile zip, Item item) {
        try {
            String text = entry(zip, "META-INF/mods.toml");
            if (text == null) {
                text = entry(zip, "META-INF/neoforge.mods.toml");
            }
            if (text == null) {
                return false;
            }
            for (String line : text.split("\n")) {
                int equals = line.indexOf('=');
                if (equals <= 0) {
                    continue;
                }
                String key = line.substring(0, equals).trim();
                String value = line.substring(equals + 1).trim();
                if (value.startsWith("\"") && value.length() > 1) {
                    value = value.substring(1, value.lastIndexOf('"') > 0
                            ? value.lastIndexOf('"') : value.length());
                }
                if (key.equals("displayName")) {
                    item.title = value;
                } else if (key.equals("version")) {
                    item.version = value;
                } else if (key.equals("description")) {
                    item.description = value;
                }
            }
            return true;
        } catch (Exception ignored) {
            return false;
        }
    }

    private static String entry(ZipFile zip, String name) throws IOException {
        ZipEntry entry = zip.getEntry(name);
        if (entry == null || entry.getSize() > (1 << 20)) {
            return null;
        }
        try (InputStream in = zip.getInputStream(entry)) {
            java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[4096];
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                if (out.size() + read > (1 << 20)) {
                    return null;
                }
                out.write(buffer, 0, read);
            }
            return out.toString("UTF-8");
        }
    }

    private JavaMods() {
    }
}
