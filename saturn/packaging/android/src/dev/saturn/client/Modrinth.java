package dev.saturn.client;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Modrinth, the part of it the launcher uses.
 *
 * The desktop launcher's Mods page searches compatible projects, installs the newest
 * file for this loader and Minecraft version, and brings required dependencies with it.
 * The same endpoints and the same rule about where a file may come from are used here;
 * the list is multi-select so several mods can be installed in one go.
 */
final class Modrinth {
    private static final String API = "https://api.modrinth.com/v2";
    private static final String AGENT = "Saturn/0.1.0 (Android; dev.saturn.client)";
    private static final int MAX_FILES = 24;

    static final class Project {
        final String id;
        final String title;
        final String description;
        final String author;
        final long downloads;

        Project(String id, String title, String description, String author, long downloads) {
            this.id = id;
            this.title = title;
            this.description = description;
            this.author = author;
            this.downloads = downloads;
        }
    }

    interface Report {
        void say(String line);
    }

    static final class Outcome {
        int installed;
        final List<String> notes = new ArrayList<>();
    }

    /** One project version, with everything the versions screen needs to show it. */
    static final class Version {
        final JSONObject json;
        final String projectId;
        final String id;
        final String name;
        final String number;
        final String date;
        final String filename;
        final String sha512;
        final List<String> loaders = new ArrayList<>();
        final List<String> games = new ArrayList<>();

        Version(JSONObject json) {
            this.json = json;
            projectId = json.optString("project_id", "");
            id = json.optString("id", "");
            name = json.optString("name", id);
            number = json.optString("version_number", "");
            date = json.optString("date_published", "");
            JSONObject file = primary(json);
            filename = file == null ? "" : file.optString("filename", "");
            JSONObject hashes = file == null ? null : file.optJSONObject("hashes");
            sha512 = hashes == null ? "" : hashes.optString("sha512", "");
            JSONArray loaderList = json.optJSONArray("loaders");
            if (loaderList != null) {
                for (int i = 0; i < loaderList.length(); i++) {
                    loaders.add(loaderList.optString(i, ""));
                }
            }
            JSONArray gameList = json.optJSONArray("game_versions");
            if (gameList != null) {
                for (int i = 0; i < gameList.length(); i++) {
                    games.add(gameList.optString(i, ""));
                }
            }
        }

        boolean compatible(String loader, String game) {
            return (loader.isEmpty() || loaders.contains(loader))
                    && (game.isEmpty() || games.contains(game));
        }

        String gameLabel() {
            if (games.isEmpty()) {
                return "";
            }
            StringBuilder out = new StringBuilder();
            for (int i = 0; i < games.size() && i < 4; i++) {
                if (out.length() > 0) {
                    out.append(", ");
                }
                out.append(games.get(i));
            }
            if (games.size() > 4) {
                out.append("…");
            }
            return out.toString();
        }
    }

    static List<Project> search(String query, String loader, String game, int limit)
            throws Exception {
        String facets = "[[\"project_type:mod\"],[\"categories:" + escape(loader) + "\"]";
        if (game != null && !game.isEmpty()) {
            facets += ",[\"versions:" + escape(game) + "\"]";
        }
        facets += "]";
        String path = API + "/search?limit=" + limit
                + "&query=" + URLEncoder.encode(query == null ? "" : query,
                        StandardCharsets.UTF_8.name())
                + "&facets=" + URLEncoder.encode(facets, StandardCharsets.UTF_8.name());
        JSONObject root = new JSONObject(get(path));
        JSONArray hits = root.optJSONArray("hits");
        List<Project> projects = new ArrayList<>();
        if (hits != null) {
            for (int i = 0; i < hits.length(); i++) {
                JSONObject hit = hits.optJSONObject(i);
                if (hit == null) {
                    continue;
                }
                projects.add(new Project(hit.optString("project_id"),
                        hit.optString("title"), hit.optString("description"),
                        hit.optString("author"), hit.optLong("downloads")));
            }
        }
        return projects;
    }

    /** Install every selected project, with the required dependencies of each. */
    static Outcome installAll(List<Project> chosen, String loader, String game,
            File modsDir, Report report) {
        Outcome outcome = new Outcome();
        Set<String> projects = new HashSet<>();
        Set<String> versions = new HashSet<>();
        Set<String> files = new HashSet<>();
        if (!modsDir.isDirectory() && !modsDir.mkdirs()) {
            outcome.notes.add("Could not make the mods folder.");
            return outcome;
        }
        for (Project project : chosen) {
            try {
                installProject(project.id, project.title, loader, game, modsDir, report,
                        projects, versions, files, outcome, 0);
            } catch (Exception failed) {
                outcome.notes.add(project.title + ": " + shortMessage(failed));
            }
        }
        return outcome;
    }

    /** Every version of a project, newest first: the list the mod screen shows. */
    static List<Version> allVersions(String projectId) throws Exception {
        JSONArray list = new JSONArray(get(API + "/project/" + path(projectId) + "/version"));
        List<Version> versions = new ArrayList<>();
        for (int i = 0; i < list.length(); i++) {
            JSONObject json = list.optJSONObject(i);
            if (json != null) {
                versions.add(new Version(json));
            }
        }
        Collections.sort(versions, (a, b) -> b.date.compareTo(a.date));
        return versions;
    }

    /** The version a local jar is, if Modrinth knows its contents. Used for imported mods. */
    static Version versionByHash(String sha512) {
        if (sha512 == null || sha512.length() != 128) {
            return null;
        }
        try {
            return new Version(new JSONObject(get(API + "/version_file/" + path(sha512)
                    + "?algorithm=sha512")));
        } catch (Exception notThere) {
            return null;
        }
    }

    static String sha512(File file) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-512");
            try (FileInputStream in = new FileInputStream(file)) {
                byte[] buffer = new byte[64 * 1024];
                for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                    digest.update(buffer, 0, read);
                }
            }
            StringBuilder hex = new StringBuilder(128);
            for (byte value : digest.digest()) {
                hex.append(String.format(Locale.US, "%02x", value & 0xFF));
            }
            return hex.toString();
        } catch (Exception unreadable) {
            return "";
        }
    }

    /**
     * Install one exact version, replacing the file it updates.
     *
     * Required dependencies come along. The old file is set aside before the download
     * and removed once the new file is in place; a failed download puts it back, so an
     * update never leaves a profile with no mod at all.
     */
    static Outcome installOne(JSONObject version, String loader, String game,
            File modsDir, File replace, Report report) {
        Outcome outcome = new Outcome();
        if (!modsDir.isDirectory() && !modsDir.mkdirs()) {
            outcome.notes.add("Could not make the mods folder.");
            return outcome;
        }
        JSONObject file = primary(version);
        File target = file == null ? null
                : new File(modsDir, JavaMods.safeName(file.optString("filename"), ".jar"));
        File parked = null;
        File old = replace;
        if (target != null && old != null && old.isFile()
                && old.getAbsolutePath().equals(target.getAbsolutePath())) {
            parked = new File(target.getParentFile(), target.getName() + ".saturn-old");
            if (!old.renameTo(parked)) {
                outcome.notes.add("Could not set the old file aside.");
                return outcome;
            }
            old = null;
        }
        try {
            Set<String> projects = new HashSet<>();
            Set<String> versions = new HashSet<>();
            Set<String> files = new HashSet<>();
            installVersion(version, loader, game, modsDir, report, projects, versions, files,
                    outcome, 0);
            if (target != null && target.isFile()) {
                if (parked != null) {
                    parked.delete();
                }
                if (old != null && old.isFile() && !old.getAbsolutePath()
                        .equals(target.getAbsolutePath())) {
                    old.delete();
                }
            } else if (parked != null) {
                parked.renameTo(new File(target.getParentFile(), target.getName()));
                outcome.notes.add("The download did not finish; the old file was kept.");
            }
        } catch (Exception failed) {
            if (parked != null) {
                parked.renameTo(new File(target.getParentFile(), target.getName()));
            }
            outcome.notes.add(shortMessage(failed));
        }
        return outcome;
    }

    private static void installProject(String projectId, String title, String loader,            String game, File modsDir, Report report, Set<String> projects,
            Set<String> versions, Set<String> files, Outcome outcome, int depth)
            throws Exception {
        if (projectId == null || projectId.isEmpty() || depth > 6
                || !projects.add(projectId) || files.size() >= MAX_FILES) {
            return;
        }
        JSONArray list = versions(projectId, loader, game);
        JSONObject version = newest(list);
        if (version == null) {
            String id = title == null || title.isEmpty() ? projectId : title;
            outcome.notes.add(id + " has no file for " + loader + (game.isEmpty()
                    ? "." : " " + game + "."));
            return;
        }
        installVersion(version, loader, game, modsDir, report, projects, versions, files,
                outcome, depth);
    }

    private static void installVersion(JSONObject version, String loader, String game,
            File modsDir, Report report, Set<String> projects, Set<String> versions,
            Set<String> files, Outcome outcome, int depth) throws Exception {
        String versionId = version.optString("id", "");
        if (!versionId.isEmpty() && !versions.add(versionId)) {
            return;
        }
        String name = version.optString("name", version.optString("version_number",
                "mod"));
        if (files.size() >= MAX_FILES) {
            outcome.notes.add("Stopped at " + MAX_FILES + " files.");
            return;
        }
        String projectId = version.optString("project_id", "");
        if (!projectId.isEmpty()) {
            projects.add(projectId);
        }
        JSONObject file = primary(version);
        if (file == null) {
            outcome.notes.add(name + " has no downloadable .jar.");
        } else {
            String filename = JavaMods.safeName(file.optString("filename"), ".jar");
            if (files.add(filename.toLowerCase(Locale.ROOT))) {
                File target = new File(modsDir, filename);
                if (target.isFile()) {
                    outcome.notes.add(name + " is already in the mods folder.");
                } else {
                    report.say("Installing " + name);
                    download(file.optString("url"), target);
                    outcome.installed++;
                }
            }
        }
        JSONArray deps = version.optJSONArray("dependencies");
        if (deps == null) {
            return;
        }
        for (int i = 0; i < deps.length(); i++) {
            JSONObject dep = deps.optJSONObject(i);
            if (dep == null || !"required".equals(dep.optString("dependency_type"))) {
                continue;
            }
            String wanted = dep.optString("version_id", "");
            String depProject = dep.optString("project_id", "");
            try {
                if (!wanted.isEmpty()) {
                    if (!versions.contains(wanted)) {
                        try {
                            installVersion(new JSONObject(get(API + "/version/"
                                    + path(wanted))), loader, game, modsDir, report, projects,
                                    versions, files, outcome, depth + 1);
                        } catch (Exception stale) {
                            if (depProject.isEmpty()) {
                                throw stale;
                            }
                            // A dependency pinned to a version this API no longer serves:
                            // the project's newest compatible file is the honest fallback.
                            installProject(depProject, depProject, loader, game, modsDir,
                                    report, projects, versions, files, outcome, depth + 1);
                        }
                    }
                } else if (!depProject.isEmpty()) {
                    installProject(depProject, depProject, loader, game, modsDir, report,
                            projects, versions, files, outcome, depth + 1);
                }
            } catch (Exception failed) {
                outcome.notes.add("Required dependency"
                        + (depProject.isEmpty() ? "" : " " + depProject)
                        + " could not be installed: " + shortMessage(failed));
            }
        }
    }

    private static JSONArray versions(String projectId, String loader, String game)
            throws Exception {
        String path = API + "/project/" + path(projectId) + "/version?loaders="
                + URLEncoder.encode("[\"" + escape(loader) + "\"]",
                        StandardCharsets.UTF_8.name());
        if (game != null && !game.isEmpty()) {
            path += "&game_versions=" + URLEncoder.encode("[\"" + escape(game) + "\"]",
                    StandardCharsets.UTF_8.name());
        }
        return new JSONArray(get(path));
    }

    private static JSONObject newest(JSONArray list) {
        JSONObject best = null;
        String bestDate = "";
        for (int i = 0; i < list.length(); i++) {
            JSONObject version = list.optJSONObject(i);
            if (version == null || primary(version) == null) {
                continue;
            }
            String date = version.optString("date_published", "");
            if (best == null || date.compareTo(bestDate) > 0) {
                best = version;
                bestDate = date;
            }
        }
        return best;
    }

    private static JSONObject primary(JSONObject version) {
        JSONArray files = version.optJSONArray("files");
        if (files == null) {
            return null;
        }
        JSONObject first = null;
        for (int i = 0; i < files.length(); i++) {
            JSONObject file = files.optJSONObject(i);
            if (file == null) {
                continue;
            }
            String name = file.optString("filename", "").toLowerCase(Locale.ROOT);
            if (!name.endsWith(".jar")) {
                continue;
            }
            if (file.optBoolean("primary", false)) {
                return file;
            }
            if (first == null) {
                first = file;
            }
        }
        return first;
    }

    private static void download(String url, File target) throws Exception {
        URL current = allowed(url);
        File part = new File(target.getParentFile(), "." + target.getName() + ".part");
        for (int jump = 0; jump < 4; jump++) {
            HttpURLConnection http = (HttpURLConnection) current.openConnection();
            http.setInstanceFollowRedirects(false);
            http.setConnectTimeout(15000);
            http.setReadTimeout(30000);
            http.setRequestProperty("User-Agent", AGENT);
            http.setRequestProperty("Accept", "application/octet-stream");
            int code = http.getResponseCode();
            if (code >= 300 && code < 400) {
                String location = http.getHeaderField("Location");
                http.disconnect();
                if (location == null) {
                    throw new IOException("The download redirect went nowhere.");
                }
                current = allowed(new URL(current, location).toString());
                continue;
            }
            if (code != 200) {
                http.disconnect();
                throw new IOException("Modrinth answered " + code + " for the file.");
            }
            long declared = http.getContentLengthLong();
            if (declared > 64L * 1024 * 1024) {
                http.disconnect();
                throw new IOException("That file is larger than 64 MB.");
            }
            try (InputStream in = http.getInputStream();
                    FileOutputStream out = new FileOutputStream(part)) {
                byte[] buffer = new byte[64 * 1024];
                long written = 0;
                for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                    written += read;
                    if (written > 64L * 1024 * 1024) {
                        throw new IOException("That file is larger than 64 MB.");
                    }
                    out.write(buffer, 0, read);
                }
            } finally {
                http.disconnect();
            }
            if (!isJar(part)) {
                part.delete();
                throw new IOException("The downloaded file is not a readable jar.");
            }
            if (!part.renameTo(target)) {
                part.delete();
                throw new IOException("Could not finish writing " + target.getName() + ".");
            }
            return;
        }
        throw new IOException("The download redirected too many times.");
    }

    private static URL allowed(String value) throws Exception {
        URL url = new URL(value);
        String host = url.getHost() == null ? "" : url.getHost();
        int port = url.getPort();
        if (!"https".equals(url.getProtocol()) || !host.equals("cdn.modrinth.com")
                || url.getUserInfo() != null || (port != -1 && port != 443)) {
            throw new IOException("Refused a mod file outside Modrinth's HTTPS CDN.");
        }
        return url;
    }

    private static boolean isJar(File file) {
        try (FileInputStream in = new FileInputStream(file)) {
            byte[] head = new byte[4];
            return in.read(head) == 4 && head[0] == 0x50 && head[1] == 0x4B
                    && ((head[2] == 0x03 && head[3] == 0x04)
                            || (head[2] == 0x05 && head[3] == 0x06));
        } catch (IOException missing) {
            return false;
        }
    }

    private static String get(String path) throws Exception {
        android.util.Log.d("SaturnModrinth", path);
        HttpURLConnection http = (HttpURLConnection) new URL(path).openConnection();
        http.setConnectTimeout(15000);
        http.setReadTimeout(20000);
        http.setRequestProperty("User-Agent", AGENT);
        http.setRequestProperty("Accept", "application/json");
        try {
            int code = http.getResponseCode();
            if (code < 200 || code >= 300) {
                throw new IOException("Modrinth answered " + code + ".");
            }
            try (InputStream in = http.getInputStream()) {
                java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
                byte[] buffer = new byte[16 * 1024];
                for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                    if (out.size() + read > 4 * 1024 * 1024) {
                        throw new IOException("Modrinth's answer is too large.");
                    }
                    out.write(buffer, 0, read);
                }
                return out.toString("UTF-8");
            }
        } finally {
            http.disconnect();
        }
    }

    private static String escape(String value) {
        return value.replace("\\", "\\\\").replace("\"", "\\\"");
    }

    private static String path(String value) throws Exception {
        return URLEncoder.encode(value, StandardCharsets.UTF_8.name());
    }

    private static String shortMessage(Exception failed) {
        String message = failed.getMessage();
        if (message == null || message.isEmpty()) {
            return failed.getClass().getSimpleName();
        }
        return message.length() > 120 ? message.substring(0, 120) : message;
    }

    private Modrinth() {
    }
}
