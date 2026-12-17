package dev.saturn.client;

import java.io.File;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import org.json.JSONObject;

/**
 * The add-ons of one instance, in the folders and files the game itself uses.
 *
 * Three kinds, because the game treats them differently and so must the launcher:
 * content mods in `saturn-mods`, which the game loads only when `saturn-mods.txt`
 * says `mod.<id>:true`; resource packs in `resourcepacks`, which the game picks
 * inside its own Options screen; shader packs in `shaderpacks`, likewise.
 *
 * The id and the description are read out of the archive itself — `saturn-mod.toml`
 * for a mod, `pack.mcmeta` for a pack — because a file called
 * `some-mod-1.2.zip` tells a player nothing, and the switch that turns it on has to
 * be written under the name the game will look for, not the name of the download.
 */
public final class Mods {
    public static final int CONTENT = 0;
    public static final int RESOURCE = 1;
    public static final int SHADER = 2;

    private static final String[] DIRECTORIES = {
        "saturn-mods", "resourcepacks", "shaderpacks",
    };
    private static final String[] TITLES = {"Mods", "Resource packs", "Shader packs"};

    public static final class Item {
        public File file;
        /** The game's name for it; the file's own name until a manifest says better. */
        public String id;
        public String title;
        public String description = "";
        public String version = "";
        public boolean enabled;
        /** Only a content mod has a switch the launcher can honestly reach. */
        public boolean toggleable;
        /** A mod built into the game: on unless the list says `false`. */
        public boolean nativeMod;

        public boolean isFolder() {
            return file.isDirectory();
        }
    }

    public static String title(int kind) {
        return TITLES[kind];
    }

    /**
     * What counts as one of the three kinds, in the engine's own rules.
     *
     * A `.zip` in `saturn-mods` is not a mod: `saturn_mods::find` accepts only a `.hmod`
     * archive or a folder holding `saturn-mod.toml`, and `.zip` is the *resource pack*
     * format. Listing it as a mod showed the player a file the game would never load, with
     * a switch on it that could do nothing.
     */
    private static boolean isOneOf(String name, int kind) {
        String lower = name.toLowerCase(java.util.Locale.ROOT);
        switch (kind) {
            case CONTENT:
                return lower.endsWith(".hmod") || lower.endsWith(".hnmod");
            case RESOURCE:
                return lower.endsWith(".zip");
            default:
                return lower.endsWith(".zip") || lower.endsWith(".hshader");
        }
    }

    /**
     * The name the game records a pack under.
     *
     * A resource pack is `file/<exact file name>` - `packs.rs:517` builds that id, and the
     * `file/` prefix is how the engine tells a user pack from a built-in one. A shader pack
     * is just its file name, which `shader_pack_list.rs` says outright is "what the pick
     * saves". Getting these wrong is silent: the switch reads as off forever, because the
     * name written is never the name looked up.
     */
    private static String gameId(File file, int kind) {
        return kind == RESOURCE ? "file/" + file.getName() : file.getName();
    }

    public static List<Item> list(File gameDir, int kind) {
        List<Item> found = new ArrayList<>();
        File[] files = new File(gameDir, DIRECTORIES[kind]).listFiles();
        if (files == null) {
            return found;
        }
        Map<String, String> switches = kind == CONTENT
                ? Saturn.readLines(new File(gameDir, "saturn-mods.txt"), ':')
                : new LinkedHashMap<String, String>();
        List<String> chosenPacks = kind == RESOURCE
                ? packList(new File(gameDir, "options.txt"), "resourcePacks")
                : new ArrayList<String>();
        String pickedShader = kind == SHADER
                ? Saturn.readLines(new File(gameDir, "saturn-graphics.txt"), ':')
                        .getOrDefault("pickedShaderPack", "").trim()
                : "";
        for (File file : files) {
            boolean folder = file.isDirectory();
            if (!folder && !isOneOf(file.getName(), kind)) {
                continue;
            }
            Item item = new Item();
            item.file = file;
            item.id = stem(file.getName());
            item.title = item.id;
            item.toggleable = false;
            item.nativeMod = file.getName().endsWith(".hnmod");
            read(file, kind, item);
            if (kind == CONTENT) {
                try {
                    String manifest = text(file, "saturn-mod.toml");
                    boolean valid = manifest != null && item.id.matches("[a-z0-9_]{1,64}")
                            && !java.util.Arrays.asList("minecraft", "saturn", "c").contains(item.id);
                    item.toggleable = valid && !item.nativeMod && text(file, "mod.wasm") == null;
                    if (!item.toggleable) item.description = item.nativeMod
                            ? "Native source bundle: turning it off only takes effect on the "
                                    + "next engine build."
                            : "Not a content package the game can load; it needs a "
                                    + "saturn-mod.toml with a usable id.";
                } catch (Exception invalid) { item.description = "Unreadable package: " + invalid.getMessage(); }
                String state = switches.get("mod." + item.id);
                // Content mods are off until the list says true (mod_list.rs:3).
                item.enabled = item.toggleable && "true".equals(state);
            } else if (kind == RESOURCE) {
                String game = gameId(file, kind);
                item.toggleable = true;
                item.enabled = chosenPacks.contains(game);
            } else {
                item.toggleable = true;
                item.enabled = pickedShader.equals(file.getName());
            }
            found.add(item);
        }
        found.sort((a, b) -> a.title.compareToIgnoreCase(b.title));
        return found;
    }

    /**
     * The `resourcePacks` line of options.txt as a list of names.
     *
     * Vanilla stores it as a JSON array, and the order is the priority: bottom first, so
     * adding a pack puts it at the front of the list and it wins over the ones under it.
     */
    private static List<String> packList(File options, String key) {
        List<String> found = new ArrayList<>();
        String raw = Saturn.readLines(options, ':').get(key);
        if (raw == null || raw.trim().isEmpty()) {
            return found;
        }
        try {
            org.json.JSONArray list = new org.json.JSONArray(raw.trim());
            for (int i = 0; i < list.length(); i++) {
                found.add(list.optString(i));
            }
        } catch (org.json.JSONException malformed) {
            // A hand-edited options.txt is not a reason to lose the player's other packs;
            // the launcher will write a clean list back when one is toggled.
        }
        return found;
    }

    /** The name of a thing without its extension, which is what a mod's id usually is. */
    private static String stem(String name) {
        int dot = name.lastIndexOf('.');
        return dot > 0 ? name.substring(0, dot) : name;
    }

    /**
     * Pull the two lines a list wants out of the archive.
     *
     * A mod that cannot be read is still listed under its file name: the player put
     * it there, and a launcher that hides it would look like it had been deleted.
     */
    private static void read(File file, int kind, Item item) {
        try {
            if (kind == CONTENT) {
                toml(text(file, "saturn-mod.toml"), item);
            } else {
                json(text(file, "pack.mcmeta"), item);
            }
        } catch (Exception unreadable) {
            // The file name is the answer, and it is already in item.
        }
    }

    /** One file out of a folder or a zip, or null when the archive has none. */
    private static String text(File file, String entryName) throws Exception {
        if (file.isDirectory()) {
            File entry = new File(file, entryName);
            if (!entry.isFile()) {
                return null;
            }
            if (entry.length() > (1 << 20)) throw new java.io.IOException("Metadata exceeds 1 MiB");
            return new String(java.nio.file.Files.readAllBytes(entry.toPath()),
                    java.nio.charset.StandardCharsets.UTF_8);
        }
        try (ZipFile zip = new ZipFile(file)) {
            ZipEntry entry = zip.getEntry(entryName);
            if (entry == null) {
                return null;
            }
            if (entry.getSize() > (1 << 20)) throw new java.io.IOException("Metadata exceeds 1 MiB");
            try (InputStream in = zip.getInputStream(entry)) {
                java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
                byte[] buffer = new byte[4096];
                for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                    if (bytes.size() + read > (1 << 20)) throw new java.io.IOException("Metadata exceeds 1 MiB");
                    bytes.write(buffer, 0, read);
                }
                return bytes.toString("UTF-8");
            }
        }
    }

    /** `id = "saturn-example"` and `description = "..."`, which is all of TOML this needs. */
    private static void toml(String text, Item item) {
        if (text == null) {
            return;
        }
        for (String line : text.split("\n")) {
            String[] pair = assignment(line);
            if (pair == null) {
                continue;
            }
            if (pair[0].equals("id")) {
                item.id = pair[1];
                item.title = pair[1];
            } else if (pair[0].equals("name") && !pair[1].isEmpty()) {
                item.title = pair[1];
            } else if (pair[0].equals("version")) {
                item.version = pair[1];
            } else if (pair[0].equals("description")) {
                item.description = pair[1];
            }
        }
    }

    private static String[] assignment(String line) {
        int equals = line.indexOf('=');
        if (equals <= 0) {
            return null;
        }
        String key = line.substring(0, equals).trim();
        String value = line.substring(equals + 1).trim();
        if (value.startsWith("\"") && value.length() > 1) {
            int end = value.lastIndexOf('"');
            value = end > 0 ? value.substring(1, end) : value.substring(1);
        }
        return new String[] {key, value};
    }

    /** Vanilla's `pack.mcmeta`: `{"pack": {"description": ..., "supported_formats": ...}}`. */
    private static void json(String text, Item item) {
        if (text == null) {
            return;
        }
        try {
            JSONObject pack = new JSONObject(text).optJSONObject("pack");
            if (pack == null) {
                return;
            }
            Object description = pack.opt("description");
            item.description = description instanceof String
                    ? (String) description : description == null ? "" : description.toString();
        } catch (Exception notJson) {
            // A pack whose metadata does not parse is still a pack on disk.
        }
    }

    /**
     * Turn one of the three kinds on or off, in the file the game reads for it.
     *
     * Each kind is recorded differently, and all three of those places live inside the
     * profile's own game directory - which is what makes this per-profile rather than
     * global. Everything is merged into what is already there, so switching one pack never
     * quietly resets the others, the keybinds, or the rest of the graphics settings.
     */
    public static void setEnabled(File gameDir, Item item, boolean on) throws Exception {
        setEnabled(gameDir, CONTENT, item, on);
    }

    public static void setEnabled(File gameDir, int kind, Item item, boolean on)
            throws Exception {
        if (!item.toggleable) {
            throw new java.io.IOException("This one cannot be switched from the launcher.");
        }
        if (kind == CONTENT) {
            if (!item.id.matches("[a-z0-9_]{1,64}")) {
                throw new java.io.IOException("The mod's id is not one the game can name.");
            }
            File list = new File(gameDir, "saturn-mods.txt");
            Map<String, String> lines = Saturn.readLinesChecked(list, ':');
            lines.put("mod." + item.id, String.valueOf(on));
            Saturn.writeLines(list, ':', lines);
            return;
        }
        if (kind == RESOURCE) {
            File options = new File(gameDir, "options.txt");
            Map<String, String> lines = Saturn.readLinesChecked(options, ':');
            List<String> packs = packList(options, "resourcePacks");
            String game = gameId(item.file, RESOURCE);
            packs.remove(game);
            if (on) {
                // Front of the list, because the engine applies them bottom first and the
                // pack a player just switched on is the one they mean to see.
                packs.add(0, game);
            }
            org.json.JSONArray list = new org.json.JSONArray();
            for (String pack : packs) {
                list.put(pack);
            }
            lines.put("resourcePacks", list.toString());
            Saturn.writeLines(options, ':', lines);
            return;
        }
        File graphics = new File(gameDir, "saturn-graphics.txt");
        Map<String, String> lines = Saturn.readLinesChecked(graphics, ':');
        // One shader at a time: the engine stores a single name, so switching one on
        // switches whichever was picked before off.
        lines.put("pickedShaderPack", on ? item.file.getName() : "");
        Saturn.writeLines(graphics, ':', lines);
    }

    /** How much of the instance these add-ons take, which is the reason to delete one. */
    public static String size(Item item) {
        return Worlds.size(item.file);
    }

    /** One `Label:  value` line of a details dialog, skipped when there is nothing. */
    public static void line(StringBuilder into, String label, String value) {
        if (value != null && !value.isEmpty()) {
            into.append(label).append(":  ").append(value).append('\n');
        }
    }

    private Mods() {
    }
}
