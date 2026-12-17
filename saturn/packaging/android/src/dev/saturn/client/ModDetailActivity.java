package dev.saturn.client;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * One mod, in full: the file here, what can be done to it, and every version
 * Modrinth publishes for it.
 *
 * Versions that fit this profile's loader and Minecraft version are highlighted;
 * the one installed is the row on the plate. Tapping a compatible version installs
 * it and takes the old file out, so this is also the update and rollback screen.
 */
public class ModDetailActivity extends Activity {
    static final String PROJECT = "project";
    static final String TITLE = "title";
    static final String LOADER = "loader";
    static final String GAME = "game";
    static final String FILE = "file";
    static final String ENABLED = "enabled";

    private final List<VersionRow> rows = new ArrayList<>();
    private final Rows adapter = new Rows();
    private File modsDir;
    private File localFile;
    private boolean enabled;
    private String projectId = "";
    private String title = "";
    private String loader = "";
    private String game = "";
    private String installedVersionId = "";
    private String statusNote = "";
    private boolean modified;
    private TextView meta, note, toggle, delete, check, status;
    private ListView list;

    private static final class VersionRow {
        final Modrinth.Version version;
        final boolean compatible;
        final boolean installed;
        final boolean latest;
        final String state;

        VersionRow(Modrinth.Version version, boolean compatible, boolean installed,
                boolean latest, String state) {
            this.version = version;
            this.compatible = compatible;
            this.installed = installed;
            this.latest = latest;
            this.state = state;
        }
    }

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setContentView(R.layout.screen_mod);
        Saturn saturn = Saturn.open(this);
        modsDir = JavaMods.folder(saturn.gameDir());

        projectId = stringExtra(PROJECT);
        title = stringExtra(TITLE);
        loader = stringExtra(LOADER);
        game = stringExtra(GAME);
        String file = stringExtra(FILE);
        localFile = file.isEmpty() ? null : new File(file);
        enabled = getIntent().getBooleanExtra(ENABLED, true);
        if (localFile != null && !localFile.isFile()) {
            localFile = null;
        }
        if (title.isEmpty()) {
            title = localFile == null ? "Mod" : localFile.getName();
        }

        TextView barTitle = findViewById(R.id.bar_title);
        barTitle.setText(title);
        findViewById(R.id.bar_back).setOnClickListener(v -> finish());
        meta = findViewById(R.id.mod_meta);
        note = findViewById(R.id.mod_note);
        toggle = findViewById(R.id.mod_toggle);
        delete = findViewById(R.id.mod_delete);
        check = findViewById(R.id.mod_check);
        status = findViewById(R.id.mod_status);
        list = findViewById(R.id.mod_versions);
        list.setAdapter(adapter);
        list.setOnItemClickListener((parent, view, position, id) -> open(position));

        toggle.setOnClickListener(v -> toggle());
        delete.setOnClickListener(v -> confirmDelete());
        check.setOnClickListener(v -> load(true));
        updateHead("");
        load(false);
    }

    private String stringExtra(String name) {
        String value = getIntent().getStringExtra(name);
        return value == null ? "" : value;
    }

    /**
     * Read the versions, and work out which one is here.
     *
     * A jar installed from Modrinth has the project id in its version record, but a
     * jar the player compiled or copied has none; its SHA-512 is the only name
     * Modrinth knows, so that is asked first.
     */
    private void load(boolean announce) {
        status.setText("Reading Modrinth…");
        status.setVisibility(View.VISIBLE);
        final String startProject = projectId;
        final File startFile = localFile;
        final String wantLoader = loader;
        final String wantGame = game;
        DISK.execute(() -> {
            String foundProject = startProject;
            String foundVersion = installedVersionId;
            String hash = "";
            if (startFile != null) {
                hash = Modrinth.sha512(startFile);
            }
            if (foundProject.isEmpty() && !hash.isEmpty()) {
                Modrinth.Version known = Modrinth.versionByHash(hash);
                if (known != null) {
                    foundProject = known.projectId;
                    foundVersion = known.id;
                }
            }
            List<Modrinth.Version> versions = new ArrayList<>();
            String problem = "";
            if (!foundProject.isEmpty()) {
                try {
                    versions = Modrinth.allVersions(foundProject);
                } catch (Exception failed) {
                    problem = "Could not read Modrinth: " + failed.getMessage();
                }
            }
            if (foundVersion.isEmpty() && startFile != null) {
                for (Modrinth.Version version : versions) {
                    if (!hash.isEmpty() && hash.equalsIgnoreCase(version.sha512)) {
                        foundVersion = version.id;
                        break;
                    }
                }
            }
            Modrinth.Version latest = null;
            for (Modrinth.Version version : versions) {
                if (version.compatible(wantLoader, wantGame)) {
                    latest = version;
                    break;
                }
            }
            String finalProject = foundProject;
            String finalVersion = foundVersion;
            String finalHash = hash;
            String finalProblem = problem;
            List<Modrinth.Version> finalVersions = versions;
            main.post(() -> show(finalProject, finalVersion, finalVersions, latest,
                    startFile, finalHash.isEmpty(), finalProblem, announce));
        });
    }

    private void show(String project, String version, List<Modrinth.Version> versions,
            Modrinth.Version latest, File file, boolean hashed, String problem,
            boolean announce) {
        projectId = project;
        installedVersionId = version;
        rows.clear();
        String latestName = latest == null ? "" : latest.name;
        for (Modrinth.Version one : versions) {
            boolean compatible = one.compatible(loader, game);
            boolean installed = !version.isEmpty() && one.id.equals(version);
            boolean newest = latest != null && one.id.equals(latest.id);
            String state;
            if (installed) {
                state = "INSTALLED";
            } else if (newest) {
                state = file == null ? "LATEST" : "UPDATE";
            } else if (compatible) {
                state = "COMPATIBLE";
            } else {
                state = "";
            }
            rows.add(new VersionRow(one, compatible, installed, newest, state));
        }
        adapter.notifyDataSetChanged();

        if (!versions.isEmpty()) {
            status.setVisibility(View.GONE);
        } else if (!problem.isEmpty()) {
            status.setText(problem);
        } else if (projectId.isEmpty()) {
            status.setText(file == null
                    ? "This mod has no Modrinth project to read versions from."
                    : "This jar is not one Modrinth knows by its contents, so there are"
                            + " no versions to compare. You can still enable, disable or"
                            + " delete the file here.");
        } else {
            status.setText("Modrinth has no versions for this project yet.");
        }

        if (file == null) {
            statusNote = versions.isEmpty() ? ""
                    : "Not installed. Compatible versions are highlighted; tap one to install.";
        } else if (projectId.isEmpty()) {
            statusNote = "A local jar. Enable, disable or delete it here.";
        } else if (version.isEmpty()) {
            statusNote = "The file here is not one of the versions Modrinth knows.";
        } else if (latest == null) {
            statusNote = "No version on Modrinth fits " + loader + " " + game + ".";
        } else if (!latest.id.equals(version)) {
            statusNote = "Update available: " + latestName + ".";
        } else {
            statusNote = "Up to date.";
        }
        updateHead(statusNote);
        if (announce) {
            toast(statusNote.isEmpty() ? "Nothing to check." : statusNote);
        }
    }

    private void updateHead(String message) {
        StringBuilder line = new StringBuilder();
        if (!loader.isEmpty()) {
            line.append(loader.toUpperCase(Locale.ROOT));
        }
        if (!game.isEmpty()) {
            if (line.length() > 0) {
                line.append("  ·  ");
            }
            line.append(game);
        }
        if (localFile != null) {
            if (line.length() > 0) {
                line.append("  ·  ");
            }
            line.append(localFile.getName()).append(enabled ? "  ·  on" : "  ·  off");
        } else {
            if (line.length() > 0) {
                line.append("  ·  ");
            }
            line.append("not installed");
        }
        meta.setText(line);
        note.setText(message);
        toggle.setVisibility(localFile == null ? View.GONE : View.VISIBLE);
        delete.setVisibility(localFile == null ? View.GONE : View.VISIBLE);
        check.setVisibility(projectId == null || projectId.isEmpty()
                ? View.GONE : View.VISIBLE);
        toggle.setText(enabled ? "Disable" : "Enable");
    }

    private void open(int position) {
        if (position < 0 || position >= rows.size()) {
            return;
        }
        VersionRow row = rows.get(position);
        if (!row.compatible) {
            return;
        }
        if (row.installed) {
            toast("This version is already installed.");
            return;
        }
        install(row);
    }

    private void install(VersionRow row) {
        AlertDialog progress = new AlertDialog.Builder(this)
                .setTitle(title)
                .setMessage("Installing " + row.version.name + "…")
                .setCancelable(false)
                .create();
        progress.show();
        final File old = localFile;
        DISK.execute(() -> {
            Modrinth.Outcome outcome = Modrinth.installOne(row.version.json, loader, game,
                    modsDir, old, line -> { });
            File installed = new File(modsDir, JavaMods.safeName(row.version.filename,
                    ".jar"));
            if (!installed.isFile()) {
                installed = null;
            }
            final File newFile = installed;
            main.post(() -> {
                if (isFinishing()) {
                    return;
                }
                progress.dismiss();
                if (newFile != null) {
                    localFile = newFile;
                    enabled = true;
                    modified = true;
                    setResult(RESULT_OK);
                    toast(title + " " + row.version.name + " installed.");
                } else {
                    toast("The file did not install.");
                }
                if (!outcome.notes.isEmpty()) {
                    new AlertDialog.Builder(this)
                            .setTitle(title)
                            .setMessage(String.join("\n", outcome.notes))
                            .setPositiveButton(R.string.close, null)
                            .show();
                }
                load(false);
            });
        });
    }

    private void toggle() {
        if (localFile == null) {
            return;
        }
        JavaMods.Item item = new JavaMods.Item();
        item.file = localFile;
        item.filename = localFile.getName().endsWith(".disabled")
                ? localFile.getName().substring(0,
                        localFile.getName().length() - ".disabled".length())
                : localFile.getName();
        item.title = title;
        item.enabled = enabled;
        try {
            JavaMods.setEnabled(item, !enabled);
            enabled = !enabled;
            localFile = item.file;
            modified = true;
            setResult(RESULT_OK);
            updateHead(statusNote);
            toast(title + (enabled ? " is on" : " is off"));
        } catch (Exception failed) {
            toast("Could not switch " + title + ": " + failed.getMessage());
        }
    }

    private void confirmDelete() {
        if (localFile == null) {
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle("Remove " + title + "?")
                .setMessage(localFile.getName() + " is deleted from this instance.")
                .setPositiveButton("Remove", (dialog, which) -> {
                    if (JavaMods.remove(newItem())) {
                        modified = true;
                        setResult(RESULT_OK);
                        toast(title + " removed.");
                        finish();
                    } else {
                        toast("Could not remove " + localFile.getName() + ".");
                    }
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private JavaMods.Item newItem() {
        JavaMods.Item item = new JavaMods.Item();
        item.file = localFile;
        item.filename = localFile.getName().endsWith(".disabled")
                ? localFile.getName().substring(0,
                        localFile.getName().length() - ".disabled".length())
                : localFile.getName();
        item.title = title;
        item.enabled = enabled;
        return item;
    }

    private final class Rows extends BaseAdapter {
        @Override
        public int getCount() {
            return rows.size();
        }

        @Override
        public Object getItem(int position) {
            return rows.get(position);
        }

        @Override
        public long getItemId(int position) {
            return position;
        }

        @Override
        public boolean isEnabled(int position) {
            return rows.get(position).compatible;
        }

        @Override
        public View getView(int position, View view, ViewGroup parent) {
            if (view == null) {
                view = LayoutInflater.from(parent.getContext())
                        .inflate(R.layout.list_card, parent, false);
            }
            VersionRow row = rows.get(position);
            Modrinth.Version version = row.version;
            view.findViewById(R.id.card_index).setVisibility(View.GONE);
            ImageView mark = view.findViewById(R.id.card_mark);
            mark.setImageResource(R.drawable.ic_mods);
            int accent = getColor(R.color.shadow_accent);
            int faint = getColor(R.color.shadow_faint);
            mark.setColorFilter(row.compatible ? accent : faint);
            ((TextView) view.findViewById(R.id.card_title)).setText(version.name);
            StringBuilder detail = new StringBuilder();
            if (!version.gameLabel().isEmpty()) {
                detail.append(version.gameLabel());
            }
            if (!version.loaders.isEmpty()) {
                if (detail.length() > 0) {
                    detail.append("  ·  ");
                }
                detail.append(String.join(", ", version.loaders));
            }
            if (!version.filename.isEmpty()) {
                if (detail.length() > 0) {
                    detail.append("  ·  ");
                }
                detail.append(version.filename);
            }
            ((TextView) view.findViewById(R.id.card_detail)).setText(detail);
            TextView state = view.findViewById(R.id.card_state);
            state.setText(row.state);
            state.setTextColor(row.compatible ? accent : faint);
            view.setBackgroundResource(row.installed
                    ? R.drawable.row_item_on : R.drawable.row_item);
            view.setAlpha(row.compatible ? 1f : 0.45f);
            return view;
        }
    }

    private static final java.util.concurrent.ExecutorService DISK =
            java.util.concurrent.Executors.newSingleThreadExecutor();
    private final android.os.Handler main =
            new android.os.Handler(android.os.Looper.getMainLooper());

    private void toast(String text) {
        Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
    }
}
