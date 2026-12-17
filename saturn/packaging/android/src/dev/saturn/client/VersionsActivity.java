package dev.saturn.client;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.GridView;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * What to play, in the three questions that actually have to be answered in order.
 *
 * First: which family of files - Saturn's own port, plain Mojang, or a mod loader. That
 * is a picture, not a word, so it is a grid of cards. Second: which Minecraft version,
 * from Mojang's own published list. Third, only when a loader was chosen: which build of
 * that loader, because a loader's releases are per-version and there are often dozens.
 *
 * The old screen asked none of these and offered two text tabs, which is why a player
 * could not tell what they were choosing. What it kept, and what stays, is the honest
 * split between what this build runs and what merely exists: `runs` is decided by the
 * loader, not by whether a download finished.
 *
 * Downloads are one at a time and outlive this screen; the plate along the bottom belongs
 * to the job rather than to the pane that started it.
 */
public class VersionsActivity extends Activity {
    /** The family the front screen's card was tapped for, so this opens on its list. */
    public static final String LOADER = "loader";
    private static final int LOADERS = 0, VERSIONS = 1, BUILDS = 2;
    /** Where Mojang's list is kept, so the screen has something to show offline. */
    private static final String CACHE = "mojang-versions.json";
    /**
     * The versions this build ports. Mirrors `VANILLA_VERSION` in
     * `crates/saturn-core/src/version.rs`, which is the data version the game refuses
     * anything else for.
     */
    private static final String[] RUST = {"26.3"};

    /** One card or one row, and what tapping it does. */
    private static final class Row {
        final String title;
        final String detail;
        final String state;
        final int mark;
        final int accent;
        final Runnable action;
        /** The folder a Minecraft row wears its own pack.png from. */
        File icon;
        /** A percent, or -1 for no bar on this row. */
        int progress = -1;
        /** Whether the row reads as present or as a promise. */
        boolean dim;

        Row(String title, String detail, String state, int mark, int accent,
                Runnable action) {
            this.title = title;
            this.detail = detail;
            this.state = state;
            this.mark = mark;
            this.accent = accent;
            this.action = action;
        }
    }

    private final List<Row> rows = new ArrayList<>();
    private final Rows adapter = new Rows();
    private Saturn saturn;
    private List<Mojang.Release> mojang = new ArrayList<>();
    private List<Loaders.Build> builds = new ArrayList<>();
    private Loaders.Loader loader;
    private Mojang.Release game;
    private List<String> supported;
    private int pane = LOADERS;
    private int filter;
    private String note = "Reading Mojang's list…";
    private final Handler main = new Handler(Looper.getMainLooper());
    private View plate;
    private TextView line, count, rate;
    private ProgressBar bar;
    /** The row the running job belongs to, so its bar is the one that moves. */
    private String job;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setContentView(R.layout.screen_versions);
        saturn = Saturn.open(this);
        ((TextView) findViewById(R.id.title)).setText(R.string.menu_versions);
        findViewById(R.id.back).setOnClickListener(v -> step());
        plate = findViewById(R.id.progress);
        line = findViewById(R.id.progress_line);
        rate = findViewById(R.id.progress_count);
        bar = findViewById(R.id.progress_bar);
        count = findViewById(R.id.count);
        findViewById(R.id.progress_stop).setOnClickListener(v -> {
            Downloads.cancel();
            say("Stopped. Starting it again takes it from where it stopped.");
        });
        GridView grid = findViewById(R.id.grid);
        grid.setAdapter(adapter);
        grid.setOnItemClickListener((parent, view, position, id) -> act(rows.get(position)));
        ListView list = findViewById(R.id.list);
        list.setAdapter(adapter);
        list.setOnItemClickListener((parent, view, position, id) -> act(rows.get(position)));
        show();
        String family = getIntent().getStringExtra(LOADER);
        if (family != null) {
            open(Loaders.byId(family));
        }
        readCache();
        fetch();
    }

    @Override
    protected void onResume() {
        super.onResume();
        ShadowBackdrop backdrop = findViewById(R.id.backdrop);
        if (backdrop != null) {
            backdrop.refreshMotion();
        }
        main.post(tick);
    }

    @Override
    protected void onPause() {
        main.removeCallbacks(tick);
        super.onPause();
    }

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            Downloads.Job running = Downloads.current();
            if (running == null) {
                plate.setVisibility(View.GONE);
                job = null;
                bind();
                return;
            }
            job = running.version;
            plate.setVisibility(View.VISIBLE);
            line.setText(running.line());
            bar.setProgress(running.percent());
            rate.setText(running.running
                    ? running.percent() + "%  ·  " + running.rate()
                    : running.error == null
                            ? running.version + " is on this device"
                            : running.version + ": " + running.error);
            if (running.running) {
                // Only the rows move: the strip above them has not changed, and
                // re-inflating four chips twice a second is flicker nobody asked for.
                bind();
                main.postDelayed(this, 400);
            } else {
                // Say what the rows can now do the moment the job is over, rather than
                // waiting for the next tick to notice the job is gone: a row that still
                // reads GET after its files landed looks like a failed download.
                Downloads.clear();
                bind();
                if (running.error == null) {
                    say(running.version + " is on this device");
                }
            }
        }
    };

    /** Rebuild the rows for the pane showing. */
    private void bind() {
        rows.clear();
        if (pane == LOADERS) cards();
        else if (pane == VERSIONS) versions();
        else builds();
        adapter.notifyDataSetChanged();
        View empty = findViewById(R.id.empty);
        empty.setVisibility(rows.isEmpty() ? View.VISIBLE : View.GONE);
        ((TextView) empty).setText(pane == LOADERS ? note
                : pane == VERSIONS ? note : "No " + loader.label + " build for "
                        + game.id + " yet.");
        count.setText((pane == LOADERS
                ? saturn.versions().size() + " version folders on this device"
                : rows.size() + " to choose from") + "  ·  for " + saturn.instance());
    }

    /** The whole pane: rows, the strip above them, and which of the two lists shows. */
    private void show() {
        bind();
        String[] filters = pane == VERSIONS
                ? new String[] {"All", "Releases", "Snapshots", "Installed"}
                : pane == BUILDS ? new String[] {"All", "Stable"}
                : new String[0];
        Screens.strip(this, findViewById(R.id.kind_strip),
                java.util.Arrays.asList(filters), filter, index -> {
                    filter = index;
                    bind();
                });
        findViewById(R.id.kind_row).setVisibility(filters.length == 0
                ? View.GONE : View.VISIBLE);
        findViewById(R.id.grid).setVisibility(pane == LOADERS ? View.VISIBLE : View.GONE);
        findViewById(R.id.list).setVisibility(pane == LOADERS ? View.GONE : View.VISIBLE);
    }

    /** The loaders, each saying how much of it is here and whether PLAY can use it. */
    private void cards() {
        List<Saturn.Version> installed = saturn.versions();
        for (Loaders.Loader one : Loaders.ALL) {
            int here = 0;
            for (Saturn.Version version : installed) {
                if (version.loader.equals(one.id)) {
                    here++;
                }
            }
            Row row = new Row(one.label, one.blurb,
                    (here > 0 ? here + " here  ·  " : "") + one.state.badge(),
                    one.art, one.accent, () -> open(one));
            row.dim = one.state == Loaders.State.STAGED;
            if (one.id.equals("vanilla")) {
                for (Saturn.Version version : installed) {
                    if (version.loader.equals("vanilla")
                            && new java.io.File(version.dir, "pack.png").isFile()) {
                        row.icon = version.dir;
                        break;
                    }
                }
            }
            rows.add(row);
        }
    }

    /**
     * Whether this build's engine can start this Mojang version at all.
     *
     * Vanilla files are playable on one version and staged on every other, because the
     * port is a port: it covers the version it was written against. Saying "PLAYS HERE"
     * for 1.21.1 because the family is vanilla would be the exact lie the old screen told.
     */
    private boolean runnable(Mojang.Release release) {
        if (!loader.state.equals(Loaders.State.PLAYABLE)) {
            return false;
        }
        if (loader.id.equals(Loaders.SATURN)) {
            return true;
        }
        for (String port : RUST) {
            if (port.equals(release.id)) {
                return true;
            }
        }
        return false;
    }

    /** The Minecraft versions a loader can sit on, marked with what is already here. */
    private void versions() {
        if (loader.id.equals(Loaders.SATURN)) {
            for (String label : RUST) {
                File dir = saturn.versionDir(label);
                String missing = Saturn.missing(dir);
                boolean chosen = label.equals(saturn.versionLabel());
                Row row = missing.isEmpty()
                        ? new Row(label, Worlds.size(dir) + "  ·  the native port",
                                chosen ? "IN USE" : "PLAYS", loader.art, loader.accent,
                                () -> choose(label))
                        : new Row(label, "Mojang's files for this version are not here",
                                "GET", loader.art, loader.accent,
                                () -> ask(find(label), null));
                rows.add(row);
            }
            return;
        }
        for (Mojang.Release release : mojang) {
            boolean has = supported == null || supported.contains(release.id);
            if (!has && filter != 0) {
                continue;
            }
            if (filter == 1 && !"release".equals(release.type)) continue;
            if (filter == 2 && !"snapshot".equals(release.type)) continue;
            if (filter == 3 && !onDevice(release.id)) continue;
            File jar = new File(saturn.versionDir(release.id), release.id + ".jar");
            Row row = new Row(release.id, release.type + "  ·  " + release.day()
                    + (has ? "" : "  ·  no " + loader.label + " build"),
                    jar.isFile() ? "ON DEVICE" : runnable(release) ? "GET" : "STAGED",
                    loader.art, loader.accent, () -> pick(release, has));
            File dir = saturn.versionDir(release.id);
            if (loader.id.equals("vanilla") && new File(dir, "pack.png").isFile()) {
                row.icon = dir;
            }
            row.dim = !has || (!runnable(release) && !jar.isFile());
            if (job != null && job.startsWith(loader.id + "-" + release.id)) {
                row.progress = 0;
            }
            rows.add(row);
        }
    }

    /** The builds of the chosen loader for the chosen Minecraft version. */
    private void builds() {
        for (Loaders.Build build : builds) {
            File dir = saturn.versionDir(Loaders.id(build));
            boolean here = dir.isDirectory() && new File(dir, Loaders.id(build) + ".jar")
                    .isFile();
            Row row = new Row(build.version, "Profile " + Loaders.id(build)
                    + (here ? "  ·  files are here" : ""),
                    here ? "ON DEVICE" : "GET", loader.art, loader.accent,
                    () -> ask(game, build));
            row.dim = !build.stable;
            rows.add(row);
        }
        if (filter == 1) {
            rows.removeIf(row -> row.dim);
        }
    }

    /** Going back one question rather than leaving the screen. */
    private void step() {
        if (pane == BUILDS) pane = VERSIONS;
        else if (pane == VERSIONS) pane = LOADERS;
        else {
            finish();
            overridePendingTransition(R.anim.enter_rise, R.anim.exit_sink);
            return;
        }
        filter = 0;
        ((TextView) findViewById(R.id.title)).setText(pane == VERSIONS
                ? loader.label : "Versions");
        show();
    }

    private void act(Row row) {
        if (row.action != null) {
            row.action.run();
        }
    }

    private void open(Loaders.Loader chosen) {
        loader = chosen;
        pane = VERSIONS;
        filter = 0;
        supported = null;
        ((TextView) findViewById(R.id.title)).setText(chosen.label);
        show();
        askGames(chosen);
        if (chosen.id.equals("optifine")) {
            new AlertDialog.Builder(this)
                    .setTitle("OptiFine")
                    .setMessage("OptiFine publishes no list of its builds - it is handed "
                            + "out one installer at a time, from their own site, after you "
                            + "agree to their page. So this launcher cannot fetch it for "
                            + "you, and will not pretend to.\n\nDownload its installer "
                            + "yourself, run it on a computer, and copy the version folder "
                            + "it makes into the versions folder on Files.")
                    .setNegativeButton(R.string.close, null)
                    .show();
        }
    }

    /**
     * A version was tapped. With a loader on it, that loader's builds are the next
     * question; without one, the download is the whole answer - unless the files are
     * already here, in which case what a player wants is to *use* them, which is the only
     * way a version this build cannot start can ever reach the handoff on PLAY.
     */
    private void pick(Mojang.Release release, boolean has) {
        if (loader.id.equals("vanilla")) {
            if (onDevice(release.id) && !runnable(release)) {
                choose(release.id);
                return;
            }
            ask(release, null);
            return;
        }
        if (!has) {
            say("No " + loader.label + " build for " + release.id + ".");
            return;
        }
        game = release;
        pane = BUILDS;
        filter = 0;
        builds = new ArrayList<>();
        ((TextView) findViewById(R.id.title)).setText(release.id);
        show();
        askBuilds(loader, release);
    }

    /** The version the profile being played here runs. */
    private void choose(String label) {
        try {
            saturn.setVersion(label);
            say(label + " is what PLAY runs in " + saturn.instance());
            show();
        } catch (Exception refused) {
            say("Could not remember the choice: " + refused.getMessage());
        }
    }

    private boolean onDevice(String id) {
        return new File(saturn.versionDir(id), id + ".jar").isFile();
    }

    private Mojang.Release find(String label) {
        for (Mojang.Release release : mojang) {
            if (release.id.equals(label)) {
                return release;
            }
        }
        return null;
    }

    /**
     * Ask before fetching, in the words a person needs to decide: how much, from where,
     * and what it will and will not do.
     *
     * A Java profile cannot be started by this build - there is no JVM in the APK - and
     * saying that after 580 MB of downloading would not be a good way to make a friend.
     */
    private void ask(Mojang.Release release, Loaders.Build build) {
        if (release == null) {
            say("Mojang's list is not on this device yet, so this version cannot be "
                    + "found in it. Open the screen again once there is a connection.");
            return;
        }
        if ("refuse".equals(meteredChoice()) && metered()) {
            say("Launcher settings says never download over a metered network.");
            return;
        }
        String what = onDevice(release.id)
                ? "Minecraft " + release.id + " is already on this device, so this fetches "
                        + "only the loader - a few megabytes, not the 600 MB again."
                : "Mojang's files for Minecraft " + release.id + ": the game jar and "
                        + "its assets, about 600 MB."
                + (build == null ? "" : "\n\nPlus " + loader.label + " " + build.version
                        + ": its loader jar and its profile, a few megabytes.")
                + (runnable(release) ? "\n\nThis one PLAY can start when it is down."
                        : loader.state.equals(Loaders.State.MODS_ONLY)
                                ? "\n\nThe profile itself needs a Java runtime to start, "
                                        + "but mods written for this loader load natively "
                                        + "from the instance's mods folder."
                        : "\n\nPLAY starts this one on the Java runtime this app fetches."
                                + " It runs until the game asks for a window, which is the"
                                + " part still missing.");
        if (metered()) {
            what += "\n\nYou are on a metered network, and this is most of a gigabyte.";
        }
        new AlertDialog.Builder(this)
                .setTitle("Download " + (build == null ? release.id : Loaders.id(build))
                        + "?")
                .setMessage(what)
                .setPositiveButton("Download", (dialog, which) -> start(release, build))
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void start(Mojang.Release release, Loaders.Build build) {
        try {
            Downloads.start(this, saturn.files(), release, build);
        } catch (Exception failed) {
            say("Could not start: " + failed.getMessage());
            return;
        }
        show();
    }

    private String meteredChoice() {
        return saturn.preference("SATURN_METERED", "ask");
    }

    /** Whether the network in use counts the bytes. */
    private boolean metered() {
        try {
            android.net.ConnectivityManager manager = (android.net.ConnectivityManager)
                    getSystemService(CONNECTIVITY_SERVICE);
            if (manager == null) {
                return false;
            }
            android.net.Network network = manager.getActiveNetwork();
            if (network == null) {
                return false;
            }
            android.net.NetworkCapabilities caps = manager.getNetworkCapabilities(network);
            return caps != null && !caps.hasCapability(
                    android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED);
        } catch (SecurityException notGiven) {
            return false;
        }
    }

    /**
     * Ask a loader which Minecraft versions it publishes for, off the screen's thread.
     *
     * Android refuses a network call made from the thread that draws, and the refusal
     * arrives as an exception rather than a wait - so a loader that asks this way and is
     * answered that way shows an empty list and looks broken. Until the answer comes the
     * list is unfiltered, which is the honest shape of "not known yet".
     */
    private void askGames(final Loaders.Loader chosen) {
        new Thread(() -> {
            final List<String> found = Loaders.games(chosen.id);
            main.post(() -> {
                if (pane == VERSIONS && loader == chosen) {
                    supported = found;
                    show();
                }
            });
        }, "saturn-loader-games").start();
    }

    /** The builds of the chosen loader for the chosen version, on a worker for the
     *  same reason. */
    private void askBuilds(final Loaders.Loader chosen, final Mojang.Release release) {
        new Thread(() -> {
            List<Loaders.Build> found = new ArrayList<>();
            String failure = null;
            try {
                found = Loaders.builds(chosen.id, release.id);
            } catch (Exception offline) {
                failure = offline.getMessage();
            }
            final List<Loaders.Build> got = found;
            final String bad = failure;
            main.post(() -> {
                if (bad != null) {
                    note = bad;
                }
                if (pane == BUILDS && game == release) {
                    builds = got;
                    show();
                }
            });
        }, "saturn-loader-builds").start();
    }

    /** The list saved the last time there was a connection, shown as such. */
    private void readCache() {
        File cache = new File(saturn.files(), CACHE);
        if (!cache.isFile()) {
            return;
        }
        try {
            mojang = Mojang.parse(java.nio.file.Files.readAllBytes(cache.toPath()));
            note = "Mojang's list, as saved on " + new java.util.Date(
                    cache.lastModified());
            show();
        } catch (Exception unreadable) {
            note = "The saved list could not be read.";
        }
    }

    private void fetch() {
        File cache = new File(saturn.files(), CACHE);
        new Thread(() -> {
            try {
                byte[] body = Mojang.get(Mojang.MANIFEST);
                List<Mojang.Release> fresh = Mojang.parse(body);
                try (java.io.FileOutputStream out = new java.io.FileOutputStream(cache)) {
                    out.write(body);
                }
                main.post(() -> {
                    mojang = fresh;
                    note = "Mojang's list, read just now: " + fresh.size() + " versions";
                    if (pane == VERSIONS && loader != null && supported == null) {
                        askGames(loader);
                    }
                    show();
                });
            } catch (Exception offline) {
                main.post(() -> {
                    if (mojang.isEmpty()) {
                        note = "No connection, and no list saved on this device.";
                    }
                    show();
                });
            }
        }, "saturn-versions").start();
    }

    private void say(String text) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show();
    }

    /** Both panes are bound from the same list, so both are drawn from one adapter. */
    private class Rows extends BaseAdapter {
        @Override
        public int getCount() {
            return rows.size();
        }

        @Override
        public Row getItem(int position) {
            return rows.get(position);
        }

        @Override
        public long getItemId(int position) {
            return position;
        }

        @Override
        public boolean isEnabled(int position) {
            return rows.get(position).action != null;
        }

        @Override
        public View getView(int position, View view, ViewGroup parent) {
            Row row = rows.get(position);
            boolean card = parent instanceof GridView;
            if (view == null) {
                view = LayoutInflater.from(parent.getContext())
                        .inflate(card ? R.layout.loader_card : R.layout.version_row,
                                parent, false);
            }
            ImageView mark = view.findViewById(card ? R.id.card_mark : R.id.row_mark);
            Loaders.mark(mark, row.mark, row.accent, row.icon);
            ((TextView) view.findViewById(card ? R.id.card_title : R.id.row_title))
                    .setText(row.title);
            ((TextView) view.findViewById(card ? R.id.card_detail : R.id.row_detail))
                    .setText(row.detail);
            TextView state = view.findViewById(card ? R.id.card_state : R.id.row_state);
            state.setText(row.state);
            state.setTextColor(row.dim ? getColor(R.color.shadow_faint) : row.accent);
            view.setAlpha(row.dim ? 0.6f : 1f);
            ProgressBar row_bar = view.findViewById(R.id.row_progress);
            if (row_bar != null) {
                Downloads.Job running = Downloads.current();
                boolean mine = running != null && running.version.equals(job);
                row_bar.setVisibility(mine ? View.VISIBLE : View.GONE);
                if (mine) {
                    row_bar.setProgress(running.percent());
                }
            }
            return view;
        }
    }
}
