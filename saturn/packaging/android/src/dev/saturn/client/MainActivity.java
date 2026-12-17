package dev.saturn.client;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.KeyEvent;
import android.view.LayoutInflater;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputMethodManager;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;

/**
 * The launcher.
 *
 * A bar along the top: back and the name at one end, the destinations at the other, the
 * one you are on drawn as a filled pill with its word inside it and the rest as bare
 * icons. Under it, a vertical rail of icons with their words beneath them for the
 * section screens, the content in the middle, and on the front screen a card on the
 * right that says who you are, what will run, and has the one button.
 *
 * That is the shape the reference launcher uses, and it is worth saying why it works:
 * the destinations are not four equal tabs you flip between, they are one home you come
 * back to and three places you go look something up. A bar at the top says that; a bar
 * at the bottom says they are all the same.
 *
 * Nothing here starts the game. It writes the choice into `files/env.txt` and into the
 * instance's own `version.txt`, then hands over to the activity that loads the engine.
 */
public class MainActivity extends Activity {
    /** The desktop launcher's tabs, in its order; nothing is added or left out. */
    private static final String[] ITEMS = {
        "Play", "Instances", "Graphics", "Mods", "Settings", "Log",
    };
    private static final int HOME = 0, INSTANCES = 1, GRAPHICS = 2, MODS = 3, SETTINGS = 4,
            LOG = 5;

    /** What an instance holds, in the order the engine reads it. */
    private static final String[] SECTIONS = {"Mods", "Resource packs", "Shader packs",
            "Worlds", "Servers"};

    /** How the game looks, and how this phone runs it: the desktop's two pages. */
    private static final String[] GRAPHICS_GROUPS = {"Video", "Quality", "Renderer"};
    private static final String[] SETTINGS_GROUPS = {
        "Controls", "Device", "Appearance", "Downloads", "Tools",
    };
    private static final int IMPORT_MODS = 21;
    private static final int REQUEST_MOD = 22;

    /**
     * One line of anything.
     *
     * Every list here has the same four words worth saying and one thing to do when it
     * is tapped, so one record feeds them all and no screen carries its own adapter.
     */
    private static final class Row {
        final String title;
        String detail = "";
        String state = "";
        int mark;
        int accent;
        /** The version folder a Minecraft row wears its own pack.png from. */
        File icon;
        Runnable tap;
        Runnable hold;

        Row(String title) {
            this.title = title;
        }
    }

    private Saturn saturn;
    private File files;
    /** Which place is showing; HOME is the front screen. */
    private int screen = HOME;
    /** Which rail entry the section screens are on. */
    private int rail;
    private List<Saturn.Version> versions = new ArrayList<>();
    private String chosen = "";
    private List<JavaRunners.Runner> runners;

    private ImageView barBack, barMark;
    private TextView barTitle, barCaption;
    private LinearLayout barItems;
    private ScrollView railPane;
    private LinearLayout railItems;
    private LinearLayout homePane;
    private LinearLayout homeVersions, homeTabs, homeProfile;
    private ScrollView homeSideScroll, homeScroll;
    private TextView homeSideCount, homeGet, homeFooter, homeEyebrow, homeTitle, homeStats;
    private View homeDot;
    private ListView instancesPane;
    private ListView contentPane;
    private View contentHeader;
    private TextView contentToolsLabel, modSearchButton, importButton;
    private EditText modSearch;
    private List<Modrinth.Project> modResults;
    private String modResultsLoader = "", modResultsGame = "";
    private boolean importJava;
    private ScrollView settingsPane;
    private LinearLayout settingsRows;
    private ScrollView logPane;
    private TextView logText;
    private TextView paneEmpty;
    private ImageView playVersionMark;
    private TextView playVersionName;
    private LinearLayout playVersion;
    private Button play;

    private final List<Row> rows = new ArrayList<>();
    private final android.os.Handler main = new android.os.Handler(
            android.os.Looper.getMainLooper());
    private static final java.util.concurrent.ExecutorService DISK =
            java.util.concurrent.Executors.newSingleThreadExecutor();
    private int request;
    /**
     * Whether the game's surface and controls are on screen. Keys belong to the game
     * only while they are: the launcher itself has no window for the shim's key
     * entries, and forwarding BACK from a launcher screen to them is a link error.
     */
    private volatile boolean playing;
    /**
     * What a place holds, remembered until something changes it.
     *
     * Listing the mods and walking an instance's size give the same answer every time
     * the player comes back to a screen they were just on, and working it out again for
     * a tap that should feel instant is what this is for.
     */
    private final java.util.Map<String, List<Row>> cache = new java.util.LinkedHashMap<>();

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setContentView(R.layout.main);
        saturn = Saturn.open(this);
        files = saturn.files();
        LauncherLog.write(files, "Launcher opened");

        barBack = findViewById(R.id.bar_back);
        barMark = findViewById(R.id.bar_mark);
        barTitle = findViewById(R.id.bar_title);
        barCaption = findViewById(R.id.bar_caption);
        barItems = findViewById(R.id.bar_items);
        railPane = findViewById(R.id.rail);
        railItems = findViewById(R.id.rail_items);
        homePane = findViewById(R.id.home_pane);
        homeVersions = findViewById(R.id.home_versions);
        homeSideScroll = findViewById(R.id.home_side_scroll);
        homeScroll = findViewById(R.id.home_scroll);
        homeSideCount = findViewById(R.id.home_side_count);
        homeGet = findViewById(R.id.home_get);
        homeFooter = findViewById(R.id.home_footer);
        homeDot = findViewById(R.id.home_dot);
        homeEyebrow = findViewById(R.id.home_eyebrow);
        homeTitle = findViewById(R.id.home_title);
        homeStats = findViewById(R.id.home_stats);
        homeTabs = findViewById(R.id.home_tabs);
        homeProfile = findViewById(R.id.home_profile);
        instancesPane = findViewById(R.id.instances_pane);
        contentPane = findViewById(R.id.content_pane);
        settingsPane = findViewById(R.id.settings_pane);
        settingsRows = findViewById(R.id.settings_rows);
        logPane = findViewById(R.id.log_pane);
        logText = findViewById(R.id.log_text);
        paneEmpty = findViewById(R.id.pane_empty);
        playVersion = findViewById(R.id.play_version);
        playVersionMark = findViewById(R.id.play_version_mark);
        playVersionName = findViewById(R.id.play_version_name);
        play = findViewById(R.id.play);

        instancesPane.setAdapter(rowAdapter);
        instancesPane.setOnItemClickListener((parent, view, position, id) -> run(rows.get(position)));
        instancesPane.setOnItemLongClickListener((parent, view, position, id) -> {
            Row row = rows.get(position);
            if (row.hold != null) {
                row.hold.run();
                return true;
            }
            return false;
        });
        // The Mods list carries an install strip. It has to exist before the adapter
        // is set, and every position from the ListView then counts it.
        contentHeader = getLayoutInflater().inflate(R.layout.content_tools, contentPane, false);
        contentToolsLabel = contentHeader.findViewById(R.id.content_tools_label);
        modSearch = contentHeader.findViewById(R.id.mod_search);
        modSearchButton = contentHeader.findViewById(R.id.mod_search_button);
        importButton = contentHeader.findViewById(R.id.import_button);
        modSearchButton.setOnClickListener(v -> searchMods());
        modSearch.setOnEditorActionListener((view, action, event) -> {
            if (action == EditorInfo.IME_ACTION_SEARCH
                    || (event != null && event.getKeyCode() == KeyEvent.KEYCODE_ENTER
                            && event.getAction() == KeyEvent.ACTION_DOWN)) {
                searchMods();
                return true;
            }
            return false;
        });
        importButton.setOnClickListener(v -> importMods());
        contentPane.addHeaderView(contentHeader, null, false);
        contentPane.setAdapter(rowAdapter);
        contentPane.setOnItemClickListener((parent, view, position, id) -> {
            int at = position - contentPane.getHeaderViewsCount();
            if (at >= 0 && at < rows.size()) {
                run(rows.get(at));
            }
        });
        contentPane.setOnItemLongClickListener((parent, view, position, id) -> {
            int at = position - contentPane.getHeaderViewsCount();
            if (at >= 0 && at < rows.size()) {
                Row row = rows.get(at);
                if (row.hold != null) {
                    row.hold.run();
                    return true;
                }
            }
            return false;
        });

        barBack.setOnClickListener(v -> go(HOME));
        barTitle.setOnClickListener(v -> go(HOME));
        buildTabs();
        buildHomeTabs();
        // The chip and the words under it are one control. The card is narrow on a phone,
        // so the caption widens what a thumb can hit, and says in plain terms that this is
        // where a version - the port, or Mojang's own, with or without a loader - gets
        // installed, rather than only where the current one is named.
        final Runnable install = () -> enter(new Intent(this, VersionsActivity.class));
        play.setOnClickListener(v -> press());
        playVersion.setOnClickListener(v -> install.run());
        homeGet.setOnClickListener(v -> install.run());
        homeFooter.setText(getString(R.string.app_name) + " " + appVersion());
    }

    /**
     * The desktop launcher's tabs.
     *
     * The same six, in the same order, as words rather than icons: Play, Instances,
     * Graphics, Mods, Settings, Log. The one showing sits on the plate; the rest are
     * plain, so the bar has no second way of saying where you are.
     */
    private void buildTabs() {
        barItems.removeAllViews();
        LayoutInflater inflater = LayoutInflater.from(this);
        for (int i = 0; i < ITEMS.length; i++) {
            TextView tab = (TextView) inflater.inflate(R.layout.top_tab, barItems, false);
            tab.setText(ITEMS[i]);
            final int index = i;
            tab.setOnClickListener(v -> go(index));
            barItems.addView(tab);
        }
        paintItems();
    }

    private void paintItems() {
        for (int i = 0; i < barItems.getChildCount(); i++) {
            TextView tab = (TextView) barItems.getChildAt(i);
            boolean on = i == screen;
            tab.setTextColor(on ? accent() : getColor(R.color.shadow_mist));
            tab.setBackgroundResource(on ? R.drawable.nav_pill : R.drawable.tab_item);
        }
        boolean home = screen == HOME;
        barBack.setVisibility(home ? View.GONE : View.VISIBLE);
        barMark.setVisibility(home ? View.VISIBLE : View.GONE);
        barTitle.setText(home ? getString(R.string.app_name)
                : screen == MODS ? SECTIONS[rail] : ITEMS[screen]);
        barTitle.setTextSize(home ? 21 : 19);
        barCaption.setText(caption());
        barCaption.setVisibility(home ? View.GONE : View.VISIBLE);
    }

    /** The one line under a page's name, in the desktop launcher's voice. */
    private String caption() {
        switch (screen) {
            case INSTANCES:
                return "Profiles, not folders.";
            case GRAPHICS:
                return "How the game looks.";
            case MODS:
                return "The instance's mods, packs, worlds and servers.";
            case SETTINGS:
                return "How this phone runs it.";
            case LOG:
                return "What the launcher and the game said.";
            default:
                return "";
        }
    }

    /** Change place. The bar and the rail answer in the same frame as the tap. */
    private void go(int index) {
        screen = index;
        rail = 0;
        paintItems();
        if (index == HOME) {
            // Coming back to the front screen should greet the player with the version
            // in use, not with where they last left the page scrolled.
            homeScroll.post(() -> homeScroll.scrollTo(0, 0));
        }
        show();
    }

    @Override
    protected void onResume() {
        super.onResume();
        // A folder a file manager changed while this was closed is a real change.
        dirty();
        versions = saturn.versions();
        // A launcher installed while this screen was closed changes what PLAY can offer.
        runners = null;
        String remembered = saturn.versionLabel();
        if (!remembered.isEmpty()) {
            chosen = remembered;
        }
        if (current() == null) {
            Saturn.Version first = saturn.chosen();
            chosen = first == null ? "" : first.label;
        }
        paintItems();
        show();
        watch(true);
        // PLAY is the first focusable thing on the page, and being given focus is what
        // scrolls the content a few pixels before the first frame. Home opens at its top.
        homeScroll.post(() -> homeScroll.scrollTo(0, 0));
    }

    @Override
    protected void onPause() {
        flushPending();
        watch(false);
        super.onPause();
    }

    // ---------------------------------------------------------------- the page

    /**
     * The front screen, in the desktop launcher's shape.
     *
     * The versions are a column on the left; the page on the right is about the one
     * chosen: its micro label and state, its name large, one line of facts, the action,
     * and then what the profile is. The old card on the right repeated the version that
     * the grid already showed, and neither said which one PLAY would run as plainly as
     * the chosen row does here.
     */
    private void paintHome(List<Row> side) {
        paintHomeHeader();
        LayoutInflater inflater = LayoutInflater.from(this);
        homeVersions.removeAllViews();
        homeSideCount.setText(versions.isEmpty() ? "none" : String.valueOf(versions.size()));
        View picked = null;
        for (Row row : side) {
            View item = inflater.inflate(R.layout.home_version_row, homeVersions, false);
            boolean on = row.title.equals(chosen);
            ((TextView) item.findViewById(R.id.side_title)).setText(row.title);
            ((TextView) item.findViewById(R.id.side_detail)).setText(row.detail);
            ImageView art = item.findViewById(R.id.side_art);
            Loaders.mark(art, row.mark == 0 ? R.drawable.art_saturn : row.mark,
                    on ? accent() : getColor(R.color.shadow_mist), row.icon);
            item.findViewById(R.id.side_mark)
                    .setVisibility(on ? View.VISIBLE : View.INVISIBLE);
            item.setBackgroundResource(on ? R.drawable.side_item_on : R.drawable.side_item);
            item.setOnClickListener(v -> run(row));
            homeVersions.addView(item);
            if (on) {
                picked = item;
            }
        }
        // Six versions are taller than the column, so the row in use has to be brought
        // into view; a selection made above the fold is no use if it is the one below it.
        final View shown = picked;
        if (shown != null) {
            homeSideScroll.post(() -> homeSideScroll.smoothScrollTo(0, shown.getTop()));
        } else {
            homeSideScroll.post(() -> homeSideScroll.scrollTo(0, 0));
        }
    }

    /** The chosen version as a page: what it is, what running it means, and Play. */
    private void paintHomeHeader() {
        Saturn.Version version = current();
        String name = saturn.playerName();
        int state;
        String eyebrow;
        String stats;
        if (version == null) {
            state = getColor(R.color.shadow_faint);
            eyebrow = "NO VERSION ON THIS DEVICE";
            stats = "Tap get beside the versions, or the chip here, to add one.";
        } else {
            Loaders.Loader loader = Loaders.byId(version.loader);
            state = version.playable ? getColor(R.color.shadow_good)
                    : getColor(R.color.shadow_warn);
            eyebrow = "MINECRAFT " + version.label.toUpperCase(Locale.US) + "  ·  "
                    + loader.label.toUpperCase(Locale.US);
            stats = (name.isEmpty() ? "No name chosen yet" : name) + "  ·  "
                    + count(new File(version.dir, "saves")) + " worlds  ·  "
                    + Worlds.size(version.dir) + "  ·  "
                    + (version.playable ? "PLAYS HERE" : "NEEDS JAVA");
        }
        homeDot.setBackgroundTintList(android.content.res.ColorStateList.valueOf(state));
        homeEyebrow.setText(eyebrow);
        homeTitle.setText(saturn.instance());
        homeStats.setText(stats);
        int chip = version == null ? R.drawable.ic_versions
                : Loaders.byId(version.loader).art;
        File pack = version != null && version.loader.equals("vanilla") ? version.dir : null;
        Loaders.mark(playVersionMark, chip,
                version == null ? getColor(R.color.shadow_faint) : accent(), pack);
        playVersionName.setText(version == null ? "Get a version" : version.label);
        facts(version, name);
    }

    /** The profile's three statements, as the little index list the desktop uses. */
    private void facts(Saturn.Version version, String name) {
        homeProfile.removeAllViews();
        fact(0, "Playing as", name.isEmpty() ? "No name chosen yet" : name, "", null);
        fact(1, "Version", version == null ? "None on this device"
                : version.label + "  ·  " + Loaders.byId(version.loader).label,
                "CHANGE", () -> enter(new Intent(this, VersionsActivity.class)));
        fact(2, "Game files", "The instance's worlds, mods and settings",
                "OPEN", () -> enter(new Intent(this, FilesActivity.class)));
    }

    private void fact(int index, String title, String detail, String action, Runnable tap) {
        View row = LayoutInflater.from(this).inflate(R.layout.home_fact, homeProfile, false);
        ((TextView) row.findViewById(R.id.fact_index))
                .setText(String.format(Locale.US, "%02d", index + 1));
        ((TextView) row.findViewById(R.id.fact_title)).setText(title);
        ((TextView) row.findViewById(R.id.fact_detail)).setText(detail);
        TextView act = row.findViewById(R.id.fact_action);
        act.setText(action);
        act.setVisibility(action.isEmpty() ? View.GONE : View.VISIBLE);
        if (tap != null) {
            row.setOnClickListener(v -> tap.run());
        } else {
            row.setClickable(false);
            row.setBackground(null);
        }
        if (homeProfile.getChildCount() > 0) {
            View rule = new View(this);
            rule.setBackgroundColor(getColor(R.color.shadow_rule));
            homeProfile.addView(rule, new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, dp(1)));
        }
        homeProfile.addView(row);
    }

    /** Overview stays; the others are the section screens, opened on their kind. */
    private void buildHomeTabs() {
        homeTabs.removeAllViews();
        String[] tabs = {"Overview", "Worlds", "Servers", "Packs"};
        for (int i = 0; i < tabs.length; i++) {
            TextView tab = new TextView(this);
            tab.setText(tabs[i]);
            tab.setTextSize(12);
            tab.setLetterSpacing(0.02f);
            tab.setPadding(dp(13), dp(6), dp(13), dp(6));
            boolean on = i == 0;
            tab.setTextColor(on ? accent() : getColor(R.color.shadow_mist));
            if (on) {
                tab.setBackgroundResource(R.drawable.nav_pill);
            }
            final String name = i == 3 ? "Mods" : tabs[i];
            if (i > 0) {
                tab.setOnClickListener(v -> openSection(name));
            }
            LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            at.setMarginStart(i == 0 ? 0 : dp(6));
            homeTabs.addView(tab, at);
        }
    }

    private void openSection(String name) {
        for (int i = 0; i < SECTIONS.length; i++) {
            if (SECTIONS[i].equals(name)) {
                screen = MODS;
                rail = i;
                paintItems();
                show();
                return;
            }
        }
    }

    private String appVersion() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (Exception unread) {
            return "";
        }
    }

    // ---------------------------------------------------------------- the panes

    /**
     * Show the place that is on.
     *
     * The bar, the rail and the page all answer in the frame the tap happens in; only
     * the rows wait, and when they arrive they are swapped in where the old ones were.
     * Holding the whole screen up for a folder listing is what made a tap take six
     * hundred milliseconds to look like anything had happened.
     */
    private void show() {
        final int mine = ++request;
        final int at = screen, which = rail;
        paneEmpty.setVisibility(View.GONE);
        homePane.setVisibility(at == HOME ? View.VISIBLE : View.GONE);
        instancesPane.setVisibility(at == INSTANCES ? View.VISIBLE : View.GONE);
        contentPane.setVisibility(at == MODS ? View.VISIBLE : View.GONE);
        settingsPane.setVisibility(at == GRAPHICS || at == SETTINGS
                ? View.VISIBLE : View.GONE);
        logPane.setVisibility(at == LOG ? View.VISIBLE : View.GONE);
        railPane.setVisibility(at == MODS || at == GRAPHICS || at == SETTINGS
                ? View.VISIBLE : View.GONE);
        boolean modsList = at == MODS && which == 0;
        contentHeader.setVisibility(modsList ? View.VISIBLE : View.GONE);
        if (modsList) {
            paintContentTools();
        }
        settingsRows.removeAllViews();
        if (at == HOME) {
            paintHomeHeader();
        }

        if (at == GRAPHICS || at == SETTINGS) {
            rail(railItems, groups(), which);
            settings(which);
            return;
        }
        if (at == MODS) {
            rail(railItems, SECTIONS, which);
        }
        if (at == LOG) {
            paintLog(mine);
            return;
        }
        String key = at + ":" + which;
        List<Row> remembered = cache.get(key);
        if (remembered != null) {
            paint(remembered);
            return;
        }
        // One adapter feeds every list. Without this, the tab that just became visible
        // shows the rows of the one before it until the folder read finishes - the
        // Instances page wearing the Play sidebar is the version of that people notice.
        rows.clear();
        rowAdapter.notifyDataSetChanged();
        DISK.execute(() -> {
            List<Row> built = at == HOME ? families() : at == INSTANCES ? instances()
                    : contents(SECTIONS[which]);
            cache.put(key, built);
            main.post(() -> {
                if (live(mine) && screen == at && rail == which) {
                    paint(built);
                }
            });
        });
    }

    /** The groups the Graphics and Settings pages each show. */
    private String[] groups() {
        return screen == GRAPHICS ? GRAPHICS_GROUPS : SETTINGS_GROUPS;
    }

    /** The Log tab: the launcher's own record and the Java game's last transcript. */
    private void paintLog(int mine) {
        logText.setText("Reading the log…");
        final File gameDir = saturn.gameDir();
        DISK.execute(() -> {
            String text = LauncherLog.read(files, gameDir);
            main.post(() -> {
                if (live(mine) && screen == LOG) {
                    logText.setText(text);
                    logPane.post(() -> logPane.fullScroll(View.FOCUS_DOWN));
                }
            });
        });
    }

    private boolean live(int mine) {
        return !isFinishing() && mine == request;
    }

    private void dirty() {
        cache.clear();
    }

    private void paint(List<Row> built) {
        rows.clear();
        rows.addAll(built);
        if (screen == HOME) {
            paintHome(built);
            return;
        }
        rowAdapter.notifyDataSetChanged();
        paneEmpty.setVisibility(built.isEmpty() ? View.VISIBLE : View.GONE);
        if (built.isEmpty()) {
            paneEmpty.setText(screen == INSTANCES
                    ? "No instances on this device.\n\nOne is a separate game: its own "
                        + "worlds, its own settings and its own version."
                    : emptyFor(SECTIONS[rail]));
        }
    }

    /**
     * The vertical rail: an icon with its word under it, the chosen one on a pill.
     *
     * Built once per set of names and then only re-marked, because rebuilding the views
     * to move a highlight is work the tap should not have to wait for. The names are
     * checked too: Mods and Settings both hold five entries, so counting them is not
     * enough to know the rail already says what it should.
     */
    private void rail(LinearLayout strip, String[] names, int on) {
        boolean reused = strip.getChildCount() == names.length;
        if (reused) {
            for (int i = 0; i < names.length; i++) {
                TextView label = strip.getChildAt(i).findViewById(R.id.rail_label);
                if (!names[i].contentEquals(label.getText())) {
                    reused = false;
                    break;
                }
            }
        }
        if (reused) {
            for (int i = 0; i < strip.getChildCount(); i++) {
                markRail(strip.getChildAt(i), names[i], i == on);
            }
        } else {
            strip.removeAllViews();
            LayoutInflater inflater = LayoutInflater.from(this);
            for (int i = 0; i < names.length; i++) {
                View item = inflater.inflate(R.layout.rail_item, strip, false);
                ((TextView) item.findViewById(R.id.rail_label)).setText(names[i]);
                markRail(item, names[i], i == on);
                final int index = i;
                item.setOnClickListener(v -> {
                    rail = index;
                    paintItems();
                    show();
                });
                strip.addView(item);
            }
        }
        // The rail is taller than the window on a phone. A section opened from the front
        // screen's tabs can be the fourth entry, and a highlight below the fold is no
        // highlight at all, so the chosen one is brought into view.
        final View chosen = strip.getChildAt(on);
        if (chosen != null) {
            railPane.post(() -> railPane.smoothScrollTo(0, chosen.getTop()));
        }
    }

    private void markRail(View item, String name, boolean on) {
        int colour = on ? accent() : getColor(R.color.shadow_mist);
        ImageView mark = item.findViewById(R.id.rail_mark);
        mark.setImageResource(railMark(name));
        mark.setColorFilter(colour);
        item.findViewById(R.id.rail_pill).setVisibility(on ? View.VISIBLE : View.INVISIBLE);
        ((TextView) item.findViewById(R.id.rail_label)).setTextColor(
                on ? accent() : getColor(R.color.shadow_faint));
    }

    private int railMark(String name) {
        for (String section : SECTIONS) {
            if (section.equals(name)) {
                return markFor(name);
            }
        }
        switch (name) {
            case "Video":
                return R.drawable.ic_video;
            case "Quality":
                return R.drawable.ic_pack;
            case "Controls":
                return R.drawable.ic_controls;
            case "Renderer":
                return R.drawable.ic_renderer;
            case "Device":
                return R.drawable.ic_instances;
            case "Appearance":
                return R.drawable.ic_shader;
            case "Downloads":
                return R.drawable.ic_versions;
            default:
                return R.drawable.ic_settings;
        }
    }

    /** The front screen: the families that have something on this device. */
    private List<Row> families() {
        List<Row> rows = new ArrayList<>();
        for (Loaders.Loader loader : Loaders.ALL) {
            List<Saturn.Version> here = of(loader.id);
            if (here.isEmpty()) {
                continue;
            }
            for (Saturn.Version version : here) {
                Row row = new Row(version.label);
                // What tells one version from another in the column: how much is in
                // it, and when it was last used. Whether PLAY can run it is said in
                // one place, on the page, so it is not repeated on every row.
                row.detail = count(new File(version.dir, "saves")) + " worlds  ·  "
                        + Worlds.playedOn(version.dir.lastModified());
                row.state = version.label.equals(chosen) ? "IN USE" : "";
                row.mark = loader.art;
                if (version.loader.equals("vanilla")) {
                    row.icon = version.dir;
                }
                row.accent = version.label.equals(chosen) ? accent()
                        : getColor(R.color.shadow_faint);
                row.tap = () -> choose(version.label);
                rows.add(row);
            }
        }
        Row more = new Row("Get a version");
        more.detail = "Mojang's whole list, and the loaders that sit on them.";
        more.state = "OPEN";
        more.mark = R.drawable.ic_versions;
        more.accent = getColor(R.color.shadow_faint);
        more.tap = () -> enter(new Intent(this, VersionsActivity.class));
        // Nothing on the front screen but what is actually on the device. The one
        // exception is the first run, when the list would otherwise be an empty grey
        // square and the player would have to guess that the card on the right is the way
        // in.
        if (rows.isEmpty()) {
            rows.add(more);
        }
        return rows;
    }

    /** The folder a Minecraft version's own pack.png lives in. */
    private File vanillaDir(String label) {
        for (Saturn.Version version : versions) {
            if (version.label.equals(label) && version.loader.equals("vanilla")) {
                return version.dir;
            }
        }
        return null;
    }

    /** Every instance, as a card you can switch to. */
    private List<Row> instances() {
        List<Row> rows = new ArrayList<>();
        for (String name : Instances.list(files)) {
            File dir = Instances.dir(files, name);
            boolean running = Instances.current(files).equals(name);
            Row row = new Row(name);
            row.detail = Worlds.size(dir) + "  ·  " + count(new File(dir, "saves"))
                    + " worlds  ·  " + Mods.list(dir, Mods.CONTENT).size() + " mods";
            row.state = running ? "IN USE" : saturn.versionLabel(name);
            row.mark = Loaders.byId(loaderOf(name)).art;
            row.icon = vanillaDir(saturn.versionLabel(name));
            row.accent = running ? accent() : getColor(R.color.shadow_faint);
            row.tap = () -> use(name);
            row.hold = () -> offer(name);
            rows.add(row);
        }
        Row fresh = new Row("New instance");
        fresh.detail = "Its own worlds, settings, packs and version.";
        fresh.state = "CREATE";
        fresh.mark = R.drawable.ic_instances;
        fresh.accent = getColor(R.color.shadow_faint);
        fresh.tap = () -> create();
        rows.add(fresh);
        return rows;
    }

    /** The add-ons of the instance that is now playing. */
    private List<Row> contents(String section) {
        List<Row> rows = new ArrayList<>();
        File dir = saturn.gameDir();
        if (section.equals("Mods")) {
            Saturn.Version version = current();
            if (version != null && JavaMods.modded(version.loader)) {
                return modResults != null ? searchMods() : javaMods();
            }
            if (version == null || !version.loader.equals("saturn")) {
                return modsNeedLoader();
            }
        }
        if (section.equals("Worlds")) {
            for (Worlds.World world : Worlds.list(dir)) {
                Row row = new Row(world.name);
                row.detail = world.mode() + "  ·  " + world.version
                        + "  ·  " + Worlds.playedOn(world.lastPlayed);
                row.state = "PLAY";
                row.mark = R.drawable.ic_worlds;
                row.accent = accent();
                row.tap = () -> launchWorld(world.name);
                rows.add(row);
            }
            return rows;
        }
        if (section.equals("Servers")) {
            for (Servers.Server server : Servers.list(dir)) {
                Row row = new Row(server.name);
                row.detail = server.address
                        + (server.suspect ? "  (does not look like an address)" : "");
                row.state = "JOIN";
                row.mark = R.drawable.ic_servers;
                row.accent = accent();
                row.tap = () -> launchServer(server.address);
                rows.add(row);
            }
            return rows;
        }
        int kind = kindOf(section);
        for (Mods.Item item : Mods.list(dir, kind)) {
            Row row = new Row(item.title);
            row.detail = Mods.size(item) + "  ·  "
                    + (item.isFolder() ? "folder" : item.file.getName());
            row.state = !item.toggleable ? "" : item.enabled ? "ON" : "OFF";
            row.mark = markFor(section);
            row.accent = item.enabled && item.toggleable
                    ? getColor(R.color.shadow_good) : getColor(R.color.shadow_faint);
            row.tap = () -> toggle(dir, kind, item);
            row.hold = () -> remove(dir, item);
            rows.add(row);
        }
        return rows;
    }

    /** Java mods, in the folder Fabric, Quilt, Forge and NeoForge read. */
    private List<Row> javaMods() {
        List<Row> rows = new ArrayList<>();
        for (JavaMods.Item item : JavaMods.list(saturn.gameDir())) {
            Row row = new Row(item.title);
            row.detail = (item.version.isEmpty() ? "" : item.version + "  ·  ")
                    + item.filename;
            row.state = item.enabled ? "ON" : "OFF";
            row.mark = R.drawable.ic_mods;
            row.accent = item.enabled ? getColor(R.color.shadow_good)
                    : getColor(R.color.shadow_faint);
            row.tap = () -> openInstalledMod(item);
            row.hold = () -> removeJava(item);
            rows.add(row);
        }
        return rows;
    }

    /** A search's projects, above the way back to what is installed. */
    private List<Row> searchRows() {
        List<Row> rows = new ArrayList<>();
        Row back = new Row("Installed mods");
        back.detail = "Leave Modrinth search and show the files in this instance.";
        back.state = "BACK";
        back.mark = R.drawable.ic_pack;
        back.accent = accent();
        back.tap = this::clearModSearch;
        rows.add(back);
        for (Modrinth.Project project : modResults) {
            Row row = new Row(project.title);
            String description = project.description == null ? "" : project.description;
            if (description.length() > 70) {
                description = description.substring(0, 70) + "…";
            }
            row.detail = project.author + "  ·  " + downloads(project.downloads)
                    + (description.isEmpty() ? "" : "  ·  " + description);
            row.state = "OPEN";
            row.mark = R.drawable.ic_mods;
            row.accent = accent();
            row.tap = () -> openProject(project);
            rows.add(row);
        }
        return rows;
    }

    /** One line for a profile with no mod loader, instead of an empty-looking page. */
    private List<Row> modsNeedLoader() {
        List<Row> rows = new ArrayList<>();
        Row row = new Row("Choose a mod-loader version");
        row.detail = "Fabric, Quilt, Forge or NeoForge adds mods to this instance.";
        row.state = "OPEN";
        row.mark = R.drawable.ic_versions;
        row.accent = accent();
        row.tap = () -> enter(new Intent(this, VersionsActivity.class));
        rows.add(row);
        return rows;
    }

    /** What the Mods strip says and which doors apply to this profile. */
    private void paintContentTools() {
        Saturn.Version version = current();
        boolean java = version != null && JavaMods.modded(version.loader);
        boolean nativeMode = version != null && version.loader.equals("saturn");
        String game = java ? JavaMods.gameVersion(version) : "";
        if (java && modResults != null
                && (!version.loader.equals(modResultsLoader) || !game.equals(modResultsGame))) {
            // A search belongs to the loader and version it was made for.
            modResults = null;
            modSearch.setText("");
        }
        boolean results = java && modResults != null;
        contentToolsLabel.setText(java
                ? (results ? "RESULTS" : "MODS") + "  ·  "
                        + version.loader.toUpperCase(Locale.ROOT)
                        + (game.isEmpty() ? "" : " " + game)
                : nativeMode ? "SATURN MODS" : "MODS");
        int search = java ? View.VISIBLE : View.GONE;
        modSearch.setVisibility(search);
        modSearchButton.setVisibility(search);
        importButton.setVisibility(java || nativeMode ? View.VISIBLE : View.GONE);
    }

    private void openInstalledMod(JavaMods.Item item) {
        Saturn.Version version = current();
        if (version == null) {
            return;
        }
        Intent intent = new Intent(this, ModDetailActivity.class);
        intent.putExtra(ModDetailActivity.TITLE, item.title);
        intent.putExtra(ModDetailActivity.LOADER, version.loader);
        intent.putExtra(ModDetailActivity.GAME, JavaMods.gameVersion(version));
        intent.putExtra(ModDetailActivity.FILE, item.file.getAbsolutePath());
        intent.putExtra(ModDetailActivity.ENABLED, item.enabled);
        startActivityForResult(intent, REQUEST_MOD);
    }

    private void openProject(Modrinth.Project project) {
        Intent intent = new Intent(this, ModDetailActivity.class);
        intent.putExtra(ModDetailActivity.PROJECT, project.id);
        intent.putExtra(ModDetailActivity.TITLE, project.title);
        intent.putExtra(ModDetailActivity.LOADER, modResultsLoader);
        intent.putExtra(ModDetailActivity.GAME, modResultsGame);
        startActivityForResult(intent, REQUEST_MOD);
    }

    private void searchMods() {
        Saturn.Version version = current();
        if (version == null || !JavaMods.modded(version.loader)) {
            toast("Choose a Fabric, Quilt, Forge or NeoForge version first.");
            return;
        }
        final String loader = JavaMods.modrinthLoader(version.loader);
        final String game = JavaMods.gameVersion(version);
        final String query = modSearch.getText().toString().trim();
        hideKeyboard();
        AlertDialog progress = new AlertDialog.Builder(this)
                .setTitle("Modrinth")
                .setMessage("Searching for " + loader + " " + game + "…")
                .setCancelable(false)
                .create();
        progress.show();
        DISK.execute(() -> {
            try {
                List<Modrinth.Project> found = Modrinth.search(query, loader, game, 20);
                main.post(() -> {
                    if (!isFinishing()) {
                        progress.dismiss();
                    }
                    if (isFinishing()) {
                        return;
                    }
                    if (found.isEmpty()) {
                        new AlertDialog.Builder(this)
                                .setTitle("Modrinth")
                                .setMessage("No mods match \"" + query + "\" for "
                                        + loader + " " + game + ".")
                                .setPositiveButton(R.string.close, null)
                                .show();
                        return;
                    }
                    modResults = found;
                    modResultsLoader = loader;
                    modResultsGame = game;
                    dirty();
                    show();
                });
            } catch (Exception failed) {
                LauncherLog.write(files, "Modrinth search failed: " + failed);
                main.post(() -> {
                    if (!isFinishing()) {
                        progress.dismiss();
                    }
                    new AlertDialog.Builder(this)
                            .setTitle("Modrinth")
                            .setMessage("Could not search: " + failed.getMessage())
                            .setPositiveButton(R.string.close, null)
                            .show();
                });
            }
        });
    }

    private void clearModSearch() {
        modResults = null;
        modResultsLoader = "";
        modResultsGame = "";
        modSearch.setText("");
        modSearch.clearFocus();
        hideKeyboard();
        dirty();
        show();
    }

    private void hideKeyboard() {
        InputMethodManager ime =
                (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
        View focus = getCurrentFocus();
        if (ime != null && focus != null) {
            ime.hideSoftInputFromWindow(focus.getWindowToken(), 0);
        }
    }

    private void removeJava(JavaMods.Item item) {
        new AlertDialog.Builder(this)
                .setTitle("Remove " + item.title + "?")
                .setMessage(item.filename + " is deleted from this instance.")
                .setPositiveButton("Remove", (dialog, which) -> {
                    if (JavaMods.remove(item)) {
                        dirty();
                        show();
                        toast(item.title + " removed");
                    } else {
                        toast("Could not remove " + item.filename);
                    }
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    // ---------------------------------------------------------------- mod installs

    /** Search Modrinth for mods matching this profile, and install what is chosen. */
    private void modrinth() {
        Saturn.Version version = current();
        if (version == null || !JavaMods.modded(version.loader)) {
            toast("Choose a Fabric, Quilt, Forge or NeoForge version first.");
            return;
        }
        EditText query = new EditText(this);
        query.setSingleLine(true);
        query.setHint("Search Modrinth");
        query.setTextColor(getColor(R.color.shadow_silver));
        query.setHintTextColor(getColor(R.color.shadow_faint));
        new AlertDialog.Builder(this)
                .setTitle("Modrinth  ·  " + version.loader + " "
                        + JavaMods.gameVersion(version))
                .setView(query)
                .setPositiveButton("Search", (dialog, which) ->
                        searchModrinth(query.getText().toString()))
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void searchModrinth(String query) {
        Saturn.Version version = current();
        if (version == null || !JavaMods.modded(version.loader)) {
            toast("Choose a mod-loader version first.");
            return;
        }
        final String loader = JavaMods.modrinthLoader(version.loader);
        final String game = JavaMods.gameVersion(version);
        AlertDialog progress = new AlertDialog.Builder(this)
                .setTitle("Modrinth")
                .setMessage("Searching for " + loader + " " + game + "…")
                .setCancelable(false)
                .create();
        progress.show();
        DISK.execute(() -> {
            try {
                List<Modrinth.Project> found = Modrinth.search(query, loader, game, 15);
                main.post(() -> {
                    if (!isFinishing()) {
                        progress.dismiss();
                    }
                    showModrinthResults(found, loader, game, query);
                });
            } catch (Exception failed) {
                LauncherLog.write(files, "Modrinth search failed: " + failed);
                main.post(() -> {
                    if (!isFinishing()) {
                        progress.dismiss();
                    }
                    new AlertDialog.Builder(this)
                            .setTitle("Modrinth")
                            .setMessage("Could not search: " + failed.getMessage())
                            .setPositiveButton(R.string.close, null)
                            .show();
                });
            }
        });
    }

    private void showModrinthResults(List<Modrinth.Project> found, String loader,
            String game, String query) {
        if (found.isEmpty()) {
            new AlertDialog.Builder(this)
                    .setTitle("Modrinth")
                    .setMessage("No mods match for " + loader + " " + game + ".")
                    .setPositiveButton("Search again", (dialog, which) -> modrinth())
                    .setNegativeButton(R.string.close, null)
                    .show();
            return;
        }
        CharSequence[] labels = new CharSequence[found.size()];
        for (int i = 0; i < found.size(); i++) {
            Modrinth.Project project = found.get(i);
            labels[i] = project.title + "  ·  " + project.author + "  ·  "
                    + downloads(project.downloads);
        }
        boolean[] checked = new boolean[found.size()];
        new AlertDialog.Builder(this)
                .setTitle("Modrinth  ·  " + loader + " " + game)
                .setMultiChoiceItems(labels, checked,
                        (dialog, which, isChecked) -> checked[which] = isChecked)
                .setPositiveButton("Install", (dialog, which) -> {
                    List<Modrinth.Project> chosen = new ArrayList<>();
                    for (int i = 0; i < checked.length; i++) {
                        if (checked[i]) {
                            chosen.add(found.get(i));
                        }
                    }
                    if (chosen.isEmpty()) {
                        toast("Nothing selected.");
                    } else {
                        installModrinth(chosen, loader, game);
                    }
                })
                .setNeutralButton("Search again", (dialog, which) -> modrinth())
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void installModrinth(List<Modrinth.Project> chosen, String loader,
            String game) {
        AlertDialog progress = new AlertDialog.Builder(this)
                .setTitle("Modrinth")
                .setMessage("Installing " + chosen.size() + " mod"
                        + (chosen.size() == 1 ? "" : "s") + " and dependencies…")
                .setCancelable(false)
                .create();
        progress.show();
        final File modsDir = JavaMods.folder(saturn.gameDir());
        DISK.execute(() -> {
            Modrinth.Outcome outcome =
                    Modrinth.installAll(chosen, loader, game, modsDir, line -> { });
            main.post(() -> {
                if (!isFinishing()) {
                    progress.dismiss();
                }
                dirty();
                show();
                String summary = outcome.installed == 0 ? "Nothing new was installed."
                        : "Installed " + outcome.installed + " file"
                                + (outcome.installed == 1 ? "" : "s") + ".";
                if (outcome.notes.isEmpty()) {
                    toast(summary);
                } else {
                    StringBuilder message = new StringBuilder(summary);
                    for (int i = 0; i < Math.min(8, outcome.notes.size()); i++) {
                        message.append('\n').append(outcome.notes.get(i));
                    }
                    if (outcome.notes.size() > 8) {
                        message.append("\n…");
                    }
                    new AlertDialog.Builder(this)
                            .setTitle("Modrinth")
                            .setMessage(message.toString())
                            .setPositiveButton(R.string.close, null)
                            .show();
                }
            });
        });
    }

    /** Import one or several files with the system file picker. */
    private void importMods() {
        Saturn.Version version = current();
        boolean java = version != null && JavaMods.modded(version.loader);
        boolean nativeMode = version != null && version.loader.equals("saturn");
        if (!java && !nativeMode) {
            toast("Choose a mod-loader version first.");
            return;
        }
        importJava = java;
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        pick.addCategory(Intent.CATEGORY_OPENABLE);
        pick.setType("*/*");
        pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        try {
            startActivityForResult(pick, IMPORT_MODS);
        } catch (Exception noPicker) {
            toast("This device has no file picker.");
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != IMPORT_MODS || result != RESULT_OK || data == null) {
            return;
        }
        List<Uri> picks = new ArrayList<>();
        ClipData clip = data.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) {
                Uri uri = clip.getItemAt(i).getUri();
                if (uri != null) {
                    picks.add(uri);
                }
            }
        } else if (data.getData() != null) {
            picks.add(data.getData());
        }
        if (picks.isEmpty()) {
            return;
        }
        final boolean java = importJava;
        final File game = saturn.gameDir();
        toast("Importing " + picks.size() + " file" + (picks.size() == 1 ? "" : "s") + "…");
        DISK.execute(() -> {
            int copied = 0;
            List<String> imported = new ArrayList<>();
            List<String> rejected = new ArrayList<>();
            for (Uri uri : picks) {
                String name = displayName(uri);
                try (InputStream in = getContentResolver().openInputStream(uri)) {
                    if (in == null) {
                        throw new IOException("could not be opened");
                    }
                    if (java) {
                        if (name == null || !name.toLowerCase(Locale.ROOT).endsWith(".jar")) {
                            throw new IOException("not a .jar");
                        }
                        JavaMods.addFromStream(game, name, in);
                    } else {
                        String lower = name == null ? "" : name.toLowerCase(Locale.ROOT);
                        if (!lower.endsWith(".hmod") && !lower.endsWith(".hnmod")) {
                            throw new IOException("not a .hmod");
                        }
                        File folder = new File(game, "saturn-mods");
                        if (!folder.isDirectory() && !folder.mkdirs()) {
                            throw new IOException("could not make saturn-mods");
                        }
                        File target = addNativeMod(folder, name, in);
                        imported.add(target.getName());
                    }
                    copied++;
                } catch (Exception failed) {
                    rejected.add((name == null ? "a file" : name) + ": "
                            + (failed.getMessage() == null ? "failed" : failed.getMessage()));
                }
            }
            if (!java && !imported.isEmpty()) {
                // A content mod the game can switch on is switched on as it arrives; an
                // import that lands disabled would look like the launcher ignored it.
                for (Mods.Item item : Mods.list(game, Mods.CONTENT)) {
                    if (!imported.contains(item.file.getName()) || !item.toggleable) {
                        continue;
                    }
                    try {
                        Mods.setEnabled(game, Mods.CONTENT, item, true);
                    } catch (Exception ignored) {
                        // It is still in the folder; the row can be switched by hand.
                    }
                }
            }
            final int done = copied;
            final List<String> skipped = rejected;
            main.post(() -> {
                dirty();
                show();
                String summary = done == 0
                        ? "Nothing imported." : "Imported " + done + " mod"
                                + (done == 1 ? "" : "s") + ".";
                if (!skipped.isEmpty()) {
                    StringBuilder message = new StringBuilder(summary);
                    for (int i = 0; i < Math.min(6, skipped.size()); i++) {
                        message.append('\n').append(skipped.get(i));
                    }
                    new AlertDialog.Builder(MainActivity.this)
                            .setTitle("Import")
                            .setMessage(message.toString())
                            .setPositiveButton(R.string.close, null)
                            .show();
                } else {
                    toast(summary);
                }
            });
        });
    }

    private String displayName(Uri uri) {
        try (Cursor cursor = getContentResolver().query(uri,
                new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) {
                    String name = cursor.getString(column);
                    if (name != null && !name.isEmpty()) {
                        return name;
                    }
                }
            }
        } catch (Exception ignored) {
        }
        String fallback = uri.getLastPathSegment();
        return fallback == null ? "mod" : fallback;
    }

    private File addNativeMod(File folder, String wanted, InputStream in)
            throws IOException {
        String lower = wanted == null ? "" : wanted.toLowerCase(Locale.ROOT);
        String extension = lower.endsWith(".hnmod") ? ".hnmod" : ".hmod";
        String name = JavaMods.safeName(wanted, extension);
        File target = unique(folder, name);
        File part = new File(folder, target.getName() + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            byte[] buffer = new byte[64 * 1024];
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                out.write(buffer, 0, read);
            }
        }
        if (!JavaMods.looksLikeJar(part)) {
            part.delete();
            throw new IOException("not a readable archive");
        }
        if (!part.renameTo(target)) {
            part.delete();
            throw new IOException("could not finish the copy");
        }
        return target;
    }

    private static File unique(File folder, String name) {
        File first = new File(folder, name);
        if (!first.exists()) {
            return first;
        }
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name;
        String extension = dot > 0 ? name.substring(dot) : "";
        for (int i = 2; i < 1000; i++) {
            File next = new File(folder, stem + " (" + i + ")" + extension);
            if (!next.exists()) {
                return next;
            }
        }
        return new File(folder, stem + " (" + System.currentTimeMillis() + ")" + extension);
    }

    private static String downloads(long count) {
        if (count >= 1_000_000) {
            return String.format(Locale.US, "%.1fM downloads", count / 1_000_000.0);
        }
        if (count >= 1000) {
            return String.format(Locale.US, "%.0fK downloads", count / 1000.0);
        }
        return count + " downloads";
    }

    /**
     * The settings of one group, as a card.
     *
     * One card per group, its title and its line about itself at the top and the
     * controls underneath, which is what lets eight groups be scanned without reading
     * every option in them.
     */
    private void settings(int which) {
        String group = groups()[which];
        if (group.equals("Tools")) {
            View card = inflate(R.layout.group_card);
            ((TextView) card.findViewById(R.id.group_title)).setText("Other screens");
            ((TextView) card.findViewById(R.id.group_summary))
                    .setText("Things with a window of their own.");
            LinearLayout holder = card.findViewById(R.id.group_rows);
            boolean first = true;
            for (String tool : new String[] {"Java runtime", "Touch controls", "Versions",
                    "File manager", "Check for updates"}) {
                if (!first) {
                    holder.addView(settingRule());
                }
                first = false;
                holder.addView(tool.startsWith("Java") ? javaRuntimeRow() : toolRow(tool));
            }
            settingsRows.addView(card);
            return;
        }
        List<Settings.Option> in = new ArrayList<>();
        for (Settings.Option option : Settings.ALL) {
            if (option.group.equals(group)) {
                in.add(option);
            }
        }
        if (in.isEmpty()) {
            return;
        }
        java.util.Map<String, Double> values = Settings.snapshot(saturn);
        View card = inflate(R.layout.group_card);
        ((TextView) card.findViewById(R.id.group_title)).setText(group);
        ((TextView) card.findViewById(R.id.group_summary))
                .setText(in.size() + " options · " + saturn.instance());
        LinearLayout holder = card.findViewById(R.id.group_rows);
        boolean first = true;
        for (Settings.Option option : in) {
            if (!first) {
                holder.addView(settingRule());
            }
            first = false;
            holder.addView(option.isChoice() ? choiceRow(option, values)
                    : sliderRow(option, values));
            if (!Settings.supported(values, option)) {
                holder.addView(note(
                        "Not supported by OpenGL ES. Select Vulkan and restart to use this."));
            } else if (option.note != null) {
                holder.addView(note(option.note));
            }
        }
        settingsRows.addView(card);
    }

    private View inflate(int layout) {
        return LayoutInflater.from(this).inflate(layout, settingsRows, false);
    }

    /** The hairline between two settings, the same 1dp rule the desktop list uses. */
    private View settingRule() {
        View rule = new View(this);
        rule.setBackgroundColor(getColor(R.color.shadow_rule));
        rule.setLayoutParams(new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(1)));
        return rule;
    }

    /** One of the screens that has a window of its own. */
    private View toolRow(String tool) {
        LinearLayout row = (LinearLayout) LayoutInflater.from(this)
                .inflate(R.layout.text_row, settingsRows, false);
        ((TextView) row.findViewById(R.id.row_title)).setText(tool);
        ((TextView) row.findViewById(R.id.row_detail)).setText(
                tool.startsWith("Touch") ? "Arrange the buttons the game is played with."
                : tool.startsWith("Version") ? "Mojang's whole list, and the loaders on them."
                : tool.startsWith("File") ? "The folders the game writes into."
                : "Ask GitHub whether a newer build exists.");
        ((TextView) row.findViewById(R.id.row_state)).setText("OPEN");
        ((ImageView) row.findViewById(R.id.row_mark)).setImageResource(
                tool.startsWith("Touch") ? R.drawable.ic_controls
                : tool.startsWith("Version") ? R.drawable.ic_versions
                : tool.startsWith("File") ? R.drawable.ic_files
                : R.drawable.ic_settings);
        ((ImageView) row.findViewById(R.id.row_mark)).setColorFilter(
                getColor(R.color.shadow_faint));
        row.setOnClickListener(v -> open(tool));
        return row;
    }

    /**
     * The Java runtime this app starts a Java version with.
     *
     * Its own row rather than a setting, because it is not a preference: without it a
     * Java profile cannot run in this app at all, and with it PLAY changes meaning. What
     * is on the disk is read here, since that is a file check; anything that has to run
     * the runtime goes on the worker, because asking it what it is takes a second.
     */
    private View javaRuntimeRow() {
        LinearLayout row = (LinearLayout) LayoutInflater.from(this)
                .inflate(R.layout.text_row, settingsRows, false);
        final TextView detail = row.findViewById(R.id.row_detail);
        final TextView state = row.findViewById(R.id.row_state);
        final List<Runtimes.Runtime> known = Runtimes.known(this);
        final Runtimes.Runtime have = Runtimes.installed(this);
        // The table is ordered newest Java first, so its first row is the one the current
        // versions ask for. Having *a* runtime is not the same as having the one a version
        // wants: Java 17 starts 1.20.4 and refuses 26.x with a class-version error, so the
        // row offers the newer one rather than only re-checking the one already here.
        final Runtimes.Runtime newest = known.isEmpty() ? null : known.get(0);
        boolean needAnother = have != null && newest != null && newest.major != have.major;
        ((TextView) row.findViewById(R.id.row_title)).setText("Java runtime");
        if (known.isEmpty()) {
            detail.setText("Nothing is published for this device (" + Runtimes.abi()
                    + "), so Java versions start in another launcher.");
            state.setText("NONE");
        } else if (have == null) {
            detail.setText("Not fetched. " + newest.label() + " is "
                    + megabytes(newest.bytes) + " MB - tap to get it.");
            state.setText("FETCH");
        } else if (needAnother) {
            detail.setText(have.label() + " is here, which runs the versions that ask for"
                    + " it. " + newest.label() + " is what the newest ones want - "
                    + megabytes(newest.bytes) + " MB, tap to get it.");
            state.setText("FETCH");
        } else {
            detail.setText(have.label() + " is here. Tap to ask it what it is.");
            state.setText("CHECK");
        }
        ((ImageView) row.findViewById(R.id.row_mark)).setImageResource(R.drawable.ic_java);
        ((ImageView) row.findViewById(R.id.row_mark)).setColorFilter(
                getColor(R.color.shadow_faint));
        final Runtimes.Runtime choice = have == null || needAnother ? newest : have;
        row.setOnClickListener(v -> runtime(choice, detail, state));
        return row;
    }

    private volatile boolean runtimeBusy;

    /** Fetch the runtime, or ask the one that is here what it says it is. */
    private void runtime(Runtimes.Runtime runtime, TextView detail, TextView state) {
        if (runtime == null) {
            toast("No Java runtime is published for this device.");
            return;
        }
        final Mojang.Progress progress = new Mojang.Progress();
        final boolean needed = !runtime.installed();
        // An older build unpacked runtimes beside the game's files, which is the one
        // place Android will not let them run. That folder is 164 MB of nothing else.
        File stale = new File(files, "runtimes");
        if (stale.isDirectory()) {
            Saturn.deleteAll(stale);
        }
        say(detail, needed ? "Fetching " + runtime.label() + "…"
                : "Asking " + runtime.label() + " what it is…");
        runtimeBusy = true;
        if (detail != null) {
            tick(progress, detail, runtime.bytes);
        }
        DISK.execute(() -> {
            boolean ready = true;
            String answer;
            try {
                if (needed) {
                    Runtimes.install(this, runtime, progress,
                            new java.util.concurrent.atomic.AtomicBoolean());
                }
                answer = Runtimes.describe(runtime);
            } catch (Exception refused) {
                ready = false;
                answer = runtime.label() + " did not work out: " + refused.getMessage();
            }
            final boolean worked = ready;
            final String line = answer;
            main.post(() -> {
                runtimeBusy = false;
                say(detail, line);
                if (state != null) {
                    state.setText(worked ? "CHECK" : "FETCH");
                }
            });
        });
    }

    /** Write it on the row when there is one; a caller with no row gets a toast. */
    private void say(TextView where, String text) {
        if (where == null) {
            LauncherLog.write(files, text);
            toast(text);
        } else {
            where.setText(text);
        }
    }

    /** Move the line while the bytes arrive; it stops by itself when the work is over. */
    private void tick(Mojang.Progress progress, TextView detail, long total) {
        main.postDelayed(() -> {
            if (!runtimeBusy || detail.getWindowToken() == null) {
                return;
            }
            detail.setText(total > 0 && progress.bytes.get() >= total
                    ? "All of it arrived. Unpacking…"
                    : "Fetching " + megabytes(progress.bytes.get()) + " of "
                            + megabytes(total) + " MB");
            tick(progress, detail, total);
        }, 400);
    }

    private static String megabytes(long bytes) {
        return String.format(java.util.Locale.US, "%.0f", bytes / 1048576.0);
    }

    // ---------------------------------------------------------------- actions

    private void run(Row row) {
        if (row.tap != null) {
            row.tap.run();
        }
    }

    /** The version this instance runs. */
    private void choose(String label) {
        try {
            saturn.setVersion(label);
            chosen = label;
            dirty();
            LauncherLog.write(files, "Now playing " + label + " in " + saturn.instance());
            if (screen == HOME) {
                paintHome(rows);
            }
            show();
            toast(label + " is what PLAY runs in " + saturn.instance());
        } catch (Exception refused) {
            toast("Could not remember the choice: " + refused.getMessage());
        }
    }

    /** The instance PLAY will use. */
    private void use(String name) {
        try {
            Instances.setCurrent(files, name);
            chosen = saturn.versionLabel();
            dirty();
            LauncherLog.write(files, "Using instance " + name);
            show();
            toast(name + " will run next");
        } catch (Exception refused) {
            toast("Could not switch: " + refused.getMessage());
        }
    }

    private void create() {
        EditText field = new EditText(this);
        field.setHint("Name");
        field.setSingleLine(true);
        new AlertDialog.Builder(this)
                .setTitle("New instance")
                .setView(field)
                .setPositiveButton("Create", (dialog, which) -> {
                    String name = field.getText().toString();
                    if (!Instances.create(files, name)) {
                        toast("\"" + name + "\" already exists or cannot be a folder name");
                        return;
                    }
                    dirty();
                    // Start it on the version this instance runs. A new one is empty,
                    // but empty should not also mean some other version.
                    String from = saturn.versionLabel();
                    if (!from.isEmpty()) {
                        try {
                            saturn.setVersion(name, from);
                        } catch (Exception ignored) {
                            // It still works, on the device default.
                        }
                    }
                    dirty();
                    show();
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    /** Hold an instance: the things you do to one you are not using yet. */
    private void offer(String name) {
        boolean running = Instances.current(files).equals(name);
        String[] actions = running
                ? new String[] {"Open its content", "Rename"}
                : new String[] {"Use this instance", "Open its content", "Rename", "Delete"};
        new AlertDialog.Builder(this)
                .setTitle(name)
                .setItems(actions, (dialog, which) -> {
                    int at = running ? which + 1 : which;
                    if (at == 0) {
                        use(name);
                        return;
                    }
                    if (at == 1) {
                        screen = MODS;
                        rail = 0;
                        paintItems();
                        show();
                    } else if (at == 2) {
                        rename(name);
                    } else {
                        confirmDelete(name);
                    }
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void rename(String from) {
        EditText field = new EditText(this);
        field.setText(from);
        field.setSingleLine(true);
        new AlertDialog.Builder(this)
                .setTitle("Rename instance")
                .setView(field)
                .setPositiveButton("Rename", (dialog, which) -> {
                    String to = field.getText().toString();
                    if (!Instances.rename(files, from, to)) {
                        toast("\"" + to + "\" is not available");
                        return;
                    }
                    dirty();
                    show();
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    /** Deleting takes its worlds, settings and add-ons with it, so it asks in words. */
    private void confirmDelete(String name) {
        new AlertDialog.Builder(this)
                .setTitle("Delete " + name + "?")
                .setMessage("Its worlds, settings, resource packs and mods are deleted too.")
                .setPositiveButton("Delete", (dialog, which) -> {
                    if (!Instances.delete(files, name)) {
                        toast("Could not delete " + name);
                        return;
                    }
                    dirty();
                    show();
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void toggle(File dir, int kind, Mods.Item item) {
        if (!item.toggleable) {
            remove(dir, item);
            return;
        }
        try {
            Mods.setEnabled(dir, kind, item, !item.enabled);
            dirty();
            show();
        } catch (Exception refused) {
            toast("Could not change " + item.title + ": " + refused.getMessage());
        }
    }

    private void remove(File dir, Mods.Item item) {
        new AlertDialog.Builder(this)
                .setTitle("Remove " + item.title + "?")
                .setMessage("The file (" + Mods.size(item)
                        + ") is deleted from this instance. A mod the game ships with is"
                        + " not affected.")
                .setPositiveButton("Remove", (dialog, which) -> {
                    Saturn.deleteAll(item.file);
                    dirty();
                    show();
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    private void launchWorld(String world) {
        try {
            saturn.launchWorld(this, saturn.instance(), world);
        } catch (Exception refused) {
            toast("Could not start: " + refused.getMessage());
        }
    }

    private void launchServer(String address) {
        try {
            saturn.launchServer(this, saturn.instance(), address);
        } catch (Exception refused) {
            toast("Could not start: " + refused.getMessage());
        }
    }

    /** A screen that needs the whole window: the editor, the picker, the file tree. */
    private void open(String tool) {
        if (tool.startsWith("Touch")) {
            enter(new Intent(this, ControlsActivity.class));
        } else if (tool.startsWith("Version")) {
            enter(new Intent(this, VersionsActivity.class));
        } else if (tool.startsWith("File")) {
            enter(new Intent(this, FilesActivity.class));
        } else {
            Updates.check(this);
        }
    }

    // ---------------------------------------------------------------- playing

    private void press() {
        Downloads.Job job = Downloads.current();
        if (job != null && job.running) {
            Downloads.cancel();
            toast("Stopped. Starting it again takes it from where it stopped.");
            return;
        }
        Saturn.Version version = current();
        if (version == null || (!version.playable && runners().isEmpty()
                && Runtimes.installed(this) == null)) {
            // Nothing here can start it. Say so in a way that has an exit.
            howToPlay(version);
            return;
        }
        startGame();
    }

    /**
     * The screen a player reaches when the version they picked is Java.
     *
     * Saturn is a native port of one Minecraft version, so a Vanilla or Forge profile
     * genuinely cannot start inside it as things stand. There are three honest ways
     * forward now - play the version Saturn does run, put a Java runtime on this device so
     * it starts this one itself, or let a Java launcher already on the phone do it - and
     * all of them are offered, because a message that only says "no" is what makes people
     * think they broke something.
     */
    private void howToPlay(Saturn.Version picked) {
        Saturn.Version found = null;
        for (Saturn.Version candidate : versions) {
            if (candidate.playable) {
                found = candidate;
                break;
            }
        }
        final Saturn.Version playable = found;
        List<Runtimes.Runtime> known = Runtimes.known(this);
        final Runtimes.Runtime offer = known.isEmpty() ? null : known.get(0);
        String message = picked == null
                ? "No version is on this device yet, so there is nothing to start."
                : "Saturn is a native port of one Minecraft version, and " + picked.label
                    + " is a Java one, so it needs a Java runtime this app does not have on"
                    + " it yet.\n\n"
                    + (offer == null
                        ? "Nothing is published for this device's architecture ("
                            + Runtimes.abi() + "), so a Java launcher has to start it."
                        : "Saturn can fetch " + offer.label() + " - " + megabytes(offer.bytes)
                            + " MB - and start the version with it. The game then runs as"
                            + " far as asking the phone for a desktop GL window, which is"
                            + " the part still missing.")
                    + "\n\n"
                    + (playable == null
                        ? "Nothing Saturn can run natively is on this device yet."
                        : "Saturn can run " + playable.label + " right now.");
        List<String> actions = new ArrayList<>();
        if (playable != null) {
            actions.add("Play " + playable.label + " instead");
        }
        if (offer != null) {
            actions.add("Fetch " + offer.label());
        }
        actions.add("Get a Java launcher");
        actions.add("Choose another version");
        new AlertDialog.Builder(this)
                .setTitle(picked == null ? "Nothing to play"
                        : picked.label + " needs Java")
                .setMessage(message)
                .setItems(actions.toArray(new String[0]), (dialog, which) -> {
                    int at = 0;
                    int playIndex = playable == null ? -1 : at++;
                    int fetchIndex = offer == null ? -1 : at++;
                    int launcherIndex = at;
                    if (which == playIndex) {
                        choose(playable.label);
                    } else if (which == fetchIndex) {
                        runtime(offer, null, null);
                    } else if (which == launcherIndex) {
                        getJavaLauncher();
                    } else {
                        enter(new Intent(this, VersionsActivity.class));
                    }
                })
                .setNegativeButton(R.string.close, null)
                .show();
    }

    /**
     * Where to get a launcher that does carry Java.
     *
     * These are the projects themselves, not a mirror: PojavLauncher and its fork Zalith
     * Launcher 2, both of which read the control-layout file this launcher writes, so a
     * profile fetched here plays there with the buttons already arranged.
     */
    private void getJavaLauncher() {
        String[] names = {"PojavLauncher", "Zalith Launcher 2"};
        String[] urls = {"https://github.com/PojavLauncherTeam/PojavLauncher",
                "https://github.com/ZalithLauncher/ZalithLauncher2"};
        new AlertDialog.Builder(this)
                .setTitle("Get a Java launcher")
                .setMessage("Install one of these, then come back and PLAY here will offer"
                        + " to hand the launch over. Both read the touch layout Saturn"
                        + " writes, so your buttons carry across.")
                .setItems(names, (dialog, which) -> openUrl(urls[which]))
                .setNegativeButton(R.string.close, null)
                .show();
    }

    /** Ask the device to show a web page, if it has anything that can. */
    private void openUrl(String url) {
        try {
            startActivity(browse(url).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (Exception nowhere) {
            copy(url);
            toast("No browser on this device. The link is on the clipboard.");
        }
    }

    private Intent browse(String url) {
        return new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url));
    }

    private void copy(String text) {
        android.content.ClipboardManager board =
                (android.content.ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
        board.setPrimaryClip(android.content.ClipData.newPlainText("link", text));
    }

    /**
     * Start the version the player picked, by whichever route this device allows.
     *
     * Three routes, in the order a player would want them. The engine runs the version it
     * is a port of, and the whole of that launch is one file written beside it. A Java
     * profile with a downloaded runtime here is started by that runtime, in this app. And
     * a Java profile with no runtime but a Java launcher on the device is handed over -
     * said plainly as a handover, not dressed up as PLAY working.
     */
    private void startGame() {
        Saturn.Version version = current();
        if (version == null) {
            toast("No version on this device yet.");
            return;
        }
        if (!version.playable) {
            Runtimes.Runtime runtime =
                    Runtimes.nearest(this, Runtimes.major(files, version.label));
            if (runtime != null && runtime.installed()) {
                playJava(version);
                return;
            }
            if (runtime != null) {
                // The version wants a runtime this device has not been given yet, and this
                // app can go and get it. Sending the player to another launcher for a
                // version this one is able to start would be a lie about what is missing.
                offerRuntime(version, runtime);
                return;
            }
            List<JavaRunners.Runner> found = runners();
            if (found.isEmpty()) {
                toast(version.label + " is a Java profile. This app has no Java runtime"
                        + " for it yet - fetch one under Settings - Tools - Java runtime,"
                        + " or install PojavLauncher and PLAY will hand the launch over.");
                return;
            }
            handoff(version, found);
            return;
        }
        try {
            saturn.writeStart(version.dir.getAbsolutePath(), controls());
        } catch (Exception failure) {
            toast("could not write the start: " + failure.getMessage());
            return;
        }
        LauncherLog.write(files, "Starting " + version.label + " ("
                + Loaders.byId(version.loader).label + ")");
        saturn.launch(this);
    }

    /**
     * Start a Java version here, and show what it says while it runs.
     *
     * The runtime this app fetched starts the game with the command read out of the
     * version's own file. What it does not do yet is draw: a Java build asks LWJGL for
     * desktop OpenGL and a phone's GPU answers GLES, so it gets as far as its own
     * start-up and stops there. That is stated on the screen rather than left to be
     * found, because the log is still worth having - it is the game's own account of how
     * far it got, and the exact list of what is still missing.
     */
    private void playJava(Saturn.Version version) {
        File described = new File(new File(new File(files, "versions"), version.label),
                version.label + ".json");
        if (!described.isFile()) {
            getJavaFiles(version);
            return;
        }
        // Which Java the version wants is written in its own file, and reading that file
        // is disk work, so the answer comes back on the main thread as one of two things:
        // a start, or an offer for the runtime that is missing. A player who just
        // installed a version should not have to know that Settings - Tools is where the
        // missing piece lives.
        DISK.execute(() -> {
            final Runtimes.Runtime wanted =
                    Runtimes.nearest(this, Runtimes.major(files, version.label));
            final boolean ready = wanted != null && wanted.installed();
            main.post(() -> {
                if (ready) {
                    startJava(version);
                } else {
                    offerRuntime(version, wanted);
                }
            });
        });
    }

    /** Ask for the runtime this version needs, from the button that needs it. */
    private void offerRuntime(Saturn.Version version, Runtimes.Runtime runtime) {
        if (runtime == null) {
            toast(version.label + " needs a Java runtime, and none is published for this"
                    + " device (" + Runtimes.abi() + "). Install a Java launcher to play it.");
            return;
        }
        boolean handsOff = !runners().isEmpty();
        new AlertDialog.Builder(this)
                .setTitle(version.label + " needs " + runtime.label())
                .setMessage("The version's own file says which Java it wants, and this"
                        + " device does not have that runtime yet. It is "
                        + megabytes(runtime.bytes) + " MB, fetched once from the Android"
                        + " OpenJDK builds the Java launchers use.\n\nUntil it is here,"
                        + (handsOff ? " PLAY can only hand the version to " + runners().get(0).label
                                + " or another launcher on this device."
                                : " there is nothing on this device that can start it."))
                .setPositiveButton("Fetch " + runtime.label(),
                        (dialog, which) -> runtime(runtime, null, null))
                .setNegativeButton(handsOff ? "Play elsewhere" : getString(R.string.close),
                        (dialog, which) -> {
                            if (handsOff) {
                                handoff(version, runners());
                            }
                        })
                .show();
    }

    /**
     * Start the game. That is all this does, and all it should have to do.
     *
     * There is no window of logs any more: a start that works shows the game, and a start
     * that fails says why in one line. The transcript is still kept, because a failure
     * with no detail is a bug report with no information, but it belongs on the screen
     * that exists for that - Settings - Tools - Java runtime - and not in front of a
     * player who pressed one button.
     */
    private void startJava(Saturn.Version version) {
        LauncherLog.write(files, "Starting " + version.label + " ("
                + Loaders.byId(version.loader).label + ")");
        toast("Starting " + version.label + "…");
        showJavaWindow(version);
    }

    /**
     * The window a Java version draws into.
     *
     * A Surface belongs to the process that owns the screen, so the game runs in this
     * process against this view rather than as a child that could never be given one. The
     * surface is handed to the window shim the moment it exists, and only then is the
     * runtime started, because GLFW asks for a window during start-up and there has to be
     * one waiting. Touch and keys are forwarded as the mouse and keyboard GLFW reports.
     */
    private void showJavaWindow(Saturn.Version version) {
        Jvm.attachWindow(this);
        // A game owns the whole screen. Hiding the system bars is also what makes touch
        // line up: with the status bar present the window is laid out below it, so a tap's
        // view coordinate is short of the pixel the game draws at by the bar's height.
        getWindow().getDecorView().setSystemUiVisibility(
                android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | android.view.View.SYSTEM_UI_FLAG_FULLSCREEN
                | android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | android.view.View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | android.view.View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                | android.view.View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        final FrameLayout root = findViewById(android.R.id.content);
        final SurfaceView view = new SurfaceView(this);
        view.setLayoutParams(new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        // Above the surface: the game draws under this, and every touch arrives here first
        // so a plate can answer with a key while a touch on the world answers with the mouse.
        final Layout controlLayout =
                Layout.load(files, saturn.preference("defaultCtrl", "default"));
        final RuntimeControls controls =
                new RuntimeControls(this, controlLayout, controlScale());
        // One pixel that exists only to give the phone's keyboard somewhere to type.
        final TypingBox typing = new TypingBox(this);
        view.getHolder().addCallback(new SurfaceHolder.Callback() {
            private boolean started;

            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                Jvm.nativeSurface(holder.getSurface());
                if (started) {
                    return;
                }
                started = true;
                DISK.execute(() -> {
                    JavaGame.Running game;
                    try {
                        game = JavaGame.start(MainActivity.this, files, version.label,
                                saturn.gameDir(), saturn.playerName());
                    } catch (Exception refused) {
                        say(null, refused.getMessage());
                        return;
                    }
                    int exit = game.await();
                    LauncherLog.write(files, version.label + (exit == 0 ? " ended"
                            : " stopped: " + game.reason()));
                    if (!game.alive()) {
                        // The game is over: its surface and controls would keep every touch
                        // from the launcher underneath, so they go with it.
                        runOnUiThread(() -> {
                            playing = false;
                            root.removeView(controls);
                            root.removeView(view);
                            getWindow().getDecorView().setSystemUiVisibility(0);
                        });
                        if (exit != 0) {
                            say(null, version.label + " stopped: " + game.reason());
                        }
                    }
                });
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int w, int h) {
            }

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
                Jvm.nativeSurface(null);
            }
        });
        root.addView(view);
        root.addView(controls, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        root.addView(typing, new FrameLayout.LayoutParams(1, 1));
        playing = true;
        controls.setKeyboard(new RuntimeControls.Keyboard() {
            @Override
            public void typing() {
                typing.requestFocus();
                InputMethodManager ime =
                        (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
                ime.showSoftInput(typing, InputMethodManager.SHOW_IMPLICIT);
            }

            @Override
            public void done() {
                InputMethodManager ime =
                        (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
                ime.hideSoftInputFromWindow(typing.getWindowToken(), 0);
                typing.clearFocus();
            }
        });
        typing.setOnEditorActionListener((v, action, key) -> {
            TypingBox.press(257);
            InputMethodManager ime =
                    (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            ime.hideSoftInputFromWindow(typing.getWindowToken(), 0);
            typing.clearFocus();
            return true;
        });
        view.requestFocus();
    }

    /**
     * A keyboard with no field on screen.
     *
     * Chat on a desktop is a text field the game draws; on a phone the field the phone
     * knows is the keyboard itself, so its letters are handed to the game's character
     * callback as they are committed and the box stays empty.
     */
    private static final class TypingBox extends EditText {
        TypingBox(android.content.Context context) {
            super(context);
            setAlpha(0f);
            setBackground(null);
            setSingleLine(true);
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo out) {
            out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            out.imeOptions = EditorInfo.IME_ACTION_DONE;
            BaseInputConnection base = new BaseInputConnection(this, false);
            return new InputConnectionWrapper(base, true) {
                @Override
                public boolean commitText(CharSequence text, int newCursorPosition) {
                    type(text);
                    return true;
                }

                @Override
                public boolean setComposingText(CharSequence text, int newCursorPosition) {
                    return true;              // only the committed word is the game's
                }

                @Override
                public boolean finishComposingText() {
                    return true;
                }

                @Override
                public boolean deleteSurroundingText(int before, int after) {
                    for (int i = 0; i < before; i++) {
                        press(259);
                    }
                    return true;
                }

                @Override
                public boolean sendKeyEvent(KeyEvent event) {
                    int code = event.getKeyCode();
                    if (code == KeyEvent.KEYCODE_DEL) {
                        if (event.getAction() == KeyEvent.ACTION_DOWN) {
                            press(259);
                        }
                        return true;
                    }
                    if (code == KeyEvent.KEYCODE_ENTER
                            || code == KeyEvent.KEYCODE_NUMPAD_ENTER) {
                        if (event.getAction() == KeyEvent.ACTION_DOWN) {
                            press(257);
                            hide();
                        }
                        return true;
                    }
                    return super.sendKeyEvent(event);
                }
            };
        }

        private static void type(CharSequence text) {
            text.toString().codePoints().forEach(cp -> {
                if (cp >= 32 && cp != 127) {
                    Jvm.nativeChar(cp);
                }
            });
        }

        static void press(int key) {
            Jvm.nativeKey(key, 0, 1, 0);
            Jvm.nativeKey(key, 0, 0, 0);
        }

        void hide() {
            InputMethodManager ime = (InputMethodManager)
                    getContext().getSystemService(INPUT_METHOD_SERVICE);
            ime.hideSoftInputFromWindow(getWindowToken(), 0);
            clearFocus();
        }
    }

    /** The button size the settings screen set, which the native engine reads as well. */
    private double controlScale() {
        String text = Saturn.readLines(saturn.envFile(), '=').get("SATURN_BUTTON_SCALE");
        try {
            return text == null ? 100 : Double.parseDouble(text.trim());
        } catch (NumberFormatException nonsense) {
            return 100;
        }
    }

    /** The GLFW key code for an Android key, or -1 for one the game does not use. */
    static int glfwKey(int code) {
        if (code >= android.view.KeyEvent.KEYCODE_A
                && code <= android.view.KeyEvent.KEYCODE_Z) {
            return 'A' + (code - android.view.KeyEvent.KEYCODE_A);
        }
        if (code >= android.view.KeyEvent.KEYCODE_0
                && code <= android.view.KeyEvent.KEYCODE_9) {
            return '0' + (code - android.view.KeyEvent.KEYCODE_0);
        }
        switch (code) {
        case android.view.KeyEvent.KEYCODE_SPACE: return 32;
        case android.view.KeyEvent.KEYCODE_ENTER: return 257;
        case android.view.KeyEvent.KEYCODE_ESCAPE:
        case android.view.KeyEvent.KEYCODE_BACK: return 256;
        case android.view.KeyEvent.KEYCODE_TAB: return 258;
        case android.view.KeyEvent.KEYCODE_DEL: return 259;
        case android.view.KeyEvent.KEYCODE_DPAD_RIGHT: return 262;
        case android.view.KeyEvent.KEYCODE_DPAD_LEFT: return 263;
        case android.view.KeyEvent.KEYCODE_DPAD_DOWN: return 264;
        case android.view.KeyEvent.KEYCODE_DPAD_UP: return 265;
        case android.view.KeyEvent.KEYCODE_SHIFT_LEFT: return 340;
        case android.view.KeyEvent.KEYCODE_CTRL_LEFT: return 341;
        case android.view.KeyEvent.KEYCODE_ALT_LEFT: return 342;
        default: return -1;
        }
    }

    @Override
    public boolean dispatchKeyEvent(android.view.KeyEvent event) {
        int key = glfwKey(event.getKeyCode());
        if (key >= 0 && Jvm.HERE && playing) {
            Jvm.nativeKey(key, event.getScanCode(),
                    event.getAction() == android.view.KeyEvent.ACTION_DOWN ? 1 : 0, 0);
            if (event.getAction() == android.view.KeyEvent.ACTION_DOWN
                    && event.getUnicodeChar() > 0) {
                Jvm.nativeChar(event.getUnicodeChar());
            }
            // Consumed: BACK is the game's Escape, and letting the framework also treat it
            // as "finish the activity" closes the game out from under the player.
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    /**
     * The version's Java files are not on this device, so fetch them before anything can
     * start.
     *
     * A profile downloaded for the native engine carries the game's data in the folder the
     * engine reads and nothing else: no classes to run, no libraries, no version file
     * describing the start. This asks Mojang for exactly those, as the same job the
     * Download screen already reports, so the player watches it happen rather than
     * wondering whether the button did anything. PLAY starts the version once they are in.
     */
    private void getJavaFiles(Saturn.Version version) {
        toast(version.label + " has no Java files here yet. Fetching them now; PLAY starts"
                + " it as soon as they have arrived.");
        DISK.execute(() -> {
            try {
                for (Mojang.Release release : Mojang.releases()) {
                    if (version.label.equals(release.id)) {
                        Downloads.start(this, files, release, true);
                        main.post(() -> dirty());
                        return;
                    }
                }
                say(null, "Mojang's list no longer has " + version.label + ", so its Java"
                        + " files cannot be fetched here.");
            } catch (Exception failed) {
                say(null, "Could not ask Mojang for the files: " + failed.getMessage());
            }
        });
    }

    private void handoff(Saturn.Version version, List<JavaRunners.Runner> runners) {
        String[] names = new String[runners.size()];
        for (int i = 0; i < runners.size(); i++) {
            names[i] = runners.get(i).label;
        }
        new AlertDialog.Builder(this)
                .setTitle("Play " + version.label + " in another launcher")
                .setMessage("This build of Saturn is a native port of one Minecraft version, "
                        + "and " + version.label + " is not it. It needs a Java runtime, and"
                        + " none is published for this device's architecture ("
                        + Runtimes.abi() + "), so this app cannot start it.\n\nThe files are"
                        + " downloaded and in the usual folder layout, and your touch layout"
                        + " is written in the shape the Java launchers read, so one of these"
                        + " can start it. It opens its own screen: pick the same version"
                        + " there.")
                .setPositiveButton(R.string.close, null)
                .setItems(names, (dialog, which) -> {
                    if (!JavaRunners.open(this, runners.get(which))) {
                        toast(runners.get(which).label + " could not be started.");
                    }
                })
                .show();
    }

    /** Where the game finds its controls, and how big a dp is on this device. */
    private List<String> controls() {
        String name = saturn.preference("defaultCtrl", "default");
        Layout layout = Layout.load(files, name);
        File file = new File(Layout.folder(files), name + ".json");
        try {
            layout.save(files, name);
        } catch (Exception failure) {
            toast("the layout could not be written: " + failure);
        }
        return Arrays.asList(
                "SATURN_CONTROLS=" + file.getAbsolutePath(),
                "SATURN_DENSITY=" + getResources().getDisplayMetrics().density);
    }

    /** The version PLAY will run, found by name rather than by position. */
    private Saturn.Version current() {
        for (Saturn.Version version : versions) {
            if (version.label.equals(chosen)) {
                return version;
            }
        }
        return null;
    }

    private List<JavaRunners.Runner> runners() {
        if (runners == null) {
            runners = JavaRunners.detect(this);
        }
        return runners;
    }

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            Downloads.Job job = Downloads.current();
            if (job == null) {
                return;
            }
            if (job.running) {
                play.setText("GETTING READY  " + job.percent() + "%");
                play.setEnabled(true);
                main.postDelayed(this, 400);
                return;
            }
            Downloads.clear();
            onResume();
            toast(job.error == null ? job.version + " is on this device" : job.error);
        }
    };

    /** Watch the download while this screen is up, and stop watching on the way out. */
    private void watch(boolean going) {
        main.removeCallbacks(tick);
        if (going) {
            main.post(tick);
        }
    }

    private void enter(Intent screen) {
        startActivity(screen);
        overridePendingTransition(R.anim.enter_rise, R.anim.exit_sink);
    }

    // ---------------------------------------------------------------- settings rows

    private View sliderRow(Settings.Option option, java.util.Map<String, Double> values) {
        LinearLayout row = (LinearLayout) LayoutInflater.from(this)
                .inflate(R.layout.row_slider, settingsRows, false);
        TextView label = row.findViewById(R.id.row_name);
        TextView value = row.findViewById(R.id.row_value);
        SeekBar seek = row.findViewById(R.id.row_seek);
        label.setText(option.label);
        seek.setContentDescription(option.label);
        seek.setMax((int) Math.round((option.to - option.from) / option.step));
        double at = values.get(option.key);
        seek.setProgress((int) Math.round((at - option.from) / option.step));
        value.setText(shown(at, option));
        boolean live = Settings.supported(values, option);
        seek.setEnabled(live);
        seek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onProgressChanged(SeekBar bar, int progress, boolean fromUser) {
                double next = option.normalize(option.from + progress * option.step);
                value.setText(shown(next, option));
                if (fromUser) {
                    slide(option, next);
                }
            }

            public void onStartTrackingTouch(SeekBar bar) {}
            public void onStopTrackingTouch(SeekBar bar) { flushPending(); }
        });
        return row;
    }

    private View choiceRow(Settings.Option option, java.util.Map<String, Double> values) {
        LinearLayout row = (LinearLayout) LayoutInflater.from(this)
                .inflate(R.layout.row_choice, settingsRows, false);
        ((TextView) row.findViewById(R.id.row_name)).setText(option.label);
        Button button = row.findViewById(R.id.row_choice);
        button.setText(option.labels[(int) Math.round(values.get(option.key))]);
        button.setContentDescription(option.label + ": " + button.getText());
        button.setEnabled(Settings.supported(values, option));
        button.setOnClickListener(v -> new AlertDialog.Builder(this)
                .setTitle(option.label)
                .setSingleChoiceItems(option.labels,
                        (int) Math.round(Settings.value(saturn, option)), (dialog, which) -> {
                            save(option, which);
                            dialog.dismiss();
                            dirty();
                            settings(rail);
                        })
                .setNegativeButton("Cancel", null)
                .show());
        return row;
    }

    /** One setting, written the moment it is changed. */
    private void save(Settings.Option option, double value) {
        try {
            Settings.put(saturn, option, value);
        } catch (Exception refused) {
            toast("Not saved: " + refused.getMessage());
        }
    }

    /**
     * Queue a slider's value and write it a quarter second after the finger stops.
     *
     * A seek bar reports a change for every pixel it moves, and each one would otherwise
     * open the settings file and rewrite it.
     */
    private void slide(Settings.Option option, double value) {
        pending.put(option, value);
        main.removeCallbacks(flush);
        main.postDelayed(flush, 250);
    }

    private final java.util.Map<Settings.Option, Double> pending =
            new java.util.LinkedHashMap<>();
    private final Runnable flush = this::flushPending;

    private void flushPending() {
        main.removeCallbacks(flush);
        for (java.util.Map.Entry<Settings.Option, Double> value : pending.entrySet()) {
            save(value.getKey(), value.getValue());
        }
        pending.clear();
    }

    private TextView note(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(12);
        view.setTextColor(getColor(R.color.shadow_mist));
        view.setPadding(0, dp(6), 0, dp(10));
        return view;
    }

    /** The value as a person would say it, not as the file stores it. */
    private String shown(double value, Settings.Option option) {
        if ((option.key.equals("workers") || option.key.equals("guiScale")) && value == 0) {
            return "Auto";
        }
        if (option.key.equals("maxFps") && value == 260) {
            return "Unlimited";
        }
        String text = option.step >= 1 ? Integer.toString((int) Math.round(value))
                : String.format(Locale.US, "%.2f", value);
        switch (option.key) {
            case "renderDistance":
            case "simulationDistance":
                return text + " chunks";
            case "maxFps":
                return text + " fps";
            case "resolutionScale":
            case "launcherTextScale":
            case "SATURN_BUTTON_SCALE":
                return text + "%";
            case "uploadBudgetKiB":
                return text + " KiB";
            case "SATURN_LONG_PRESS":
                return text + " ms";
            case "entityDistanceScaling":
                return text + "x";
            default:
                return text;
        }
    }

    // ---------------------------------------------------------------- shared bits

    private List<Saturn.Version> of(String loader) {
        List<Saturn.Version> here = new ArrayList<>();
        for (Saturn.Version version : versions) {
            if (version.loader.equals(loader)) {
                here.add(version);
            }
        }
        return here;
    }

    /** The loader an instance's version belongs to, for its mark. */
    private String loaderOf(String name) {
        String label = saturn.versionLabel(name);
        for (Saturn.Version version : versions) {
            if (version.label.equals(label)) {
                return version.loader;
            }
        }
        return Loaders.SATURN;
    }

    private static int kindOf(String section) {
        return section.equals("Resource packs") ? Mods.RESOURCE
                : section.equals("Shader packs") ? Mods.SHADER : Mods.CONTENT;
    }

    /** The one thing that tells the sections apart at a glance. */
    private static int markFor(String section) {
        return section.equals("Worlds") ? R.drawable.ic_worlds
                : section.equals("Servers") ? R.drawable.ic_servers
                : section.equals("Mods") ? R.drawable.ic_mods
                : section.equals("Shader packs") ? R.drawable.ic_shader
                : R.drawable.ic_pack;
    }

    private static int sectionCount(String section, File dir) {
        switch (section) {
            case "Worlds":
                return count(new File(dir, "saves"));
            case "Servers":
                return Servers.list(dir).size();
            case "Resource packs":
                return Mods.list(dir, Mods.RESOURCE).size();
            case "Shader packs":
                return Mods.list(dir, Mods.SHADER).size();
            default:
                return Mods.list(dir, Mods.CONTENT).size();
        }
    }

    private static int count(File dir) {
        File[] found = dir.listFiles();
        return found == null ? 0 : found.length;
    }

    /** What to do when a section is empty, in two sizes. */
    private CharSequence emptyFor(String section) {
        if (section.equals("Mods")) {
            Saturn.Version version = current();
            if (version != null && JavaMods.modded(version.loader)) {
                return linkedPath("No Java mods installed.\n\nUse Modrinth or Import"
                        + " above, or copy .jar files into:",
                        JavaMods.folder(saturn.gameDir()).getAbsolutePath());
            }
            if (version == null || !version.loader.equals("saturn")) {
                return "Choose a Fabric, Quilt, Forge or NeoForge version in Versions"
                        + " to add mods.";
            }
        }
        String folder = folder(section);
        String kind = section.equals("Mods") ? "a Saturn content mod (.hmod)"
                : section.equals("Worlds") ? "nothing yet - press PLAY and the game starts one"
                : section.equals("Servers") ? "nothing yet - the game adds them under Multiplayer"
                : "a .zip pack";
        String lead = section.equals("Worlds") || section.equals("Servers")
                ? "There is " + kind + "."
                : "Copy " + kind + " into:";
        return linkedPath(lead, folder);
    }

    /** A sentence, then the folder it means in the small mono face the lists use. */
    private CharSequence linkedPath(String lead, String folder) {
        android.text.SpannableString text =
                new android.text.SpannableString(lead + "\n\n" + folder);
        int start = lead.length() + 2;
        text.setSpan(new android.text.style.RelativeSizeSpan(.78f), start, text.length(),
                android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        text.setSpan(new android.text.style.ForegroundColorSpan(
                getColor(R.color.shadow_faint)), start, text.length(),
                android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        text.setSpan(new android.text.style.TypefaceSpan("monospace"), start, text.length(),
                android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        return text;
    }

    private String folder(String section) {
        String name = section.equals("Worlds") ? "saves"
                : section.equals("Servers") ? "servers.dat"
                : section.equals("Resource packs") ? "resourcepacks"
                : section.equals("Shader packs") ? "shaderpacks" : "saturn-mods";
        return new File(saturn.gameDir(), name).getAbsolutePath();
    }

    // ---------------------------------------------------------------- adapter

    /**
     * The rows of a list, recycled.
     *
     * The four parts of a row are looked up once, when the view is made, and hung on its
     * tag. Finding them by searching the view on every frame of a scroll is how a list
     * that has nothing slow about it starts to stutter.
     */
    private final BaseAdapter rowAdapter = new BaseAdapter() {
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
        public View getView(int position, View view, ViewGroup parent) {
            Holder holder;
            if (view == null) {
                view = LayoutInflater.from(parent.getContext())
                        .inflate(R.layout.list_card, parent, false);
                holder = new Holder(view);
                view.setTag(holder);
            } else {
                holder = (Holder) view.getTag();
            }
            Row row = rows.get(position);
            holder.index.setText(String.format(Locale.US, "%02d", position + 1));
            holder.index.setVisibility(row.state.equals("CREATE")
                    ? View.INVISIBLE : View.VISIBLE);
            holder.mark.setImageResource(row.mark);
            Loaders.mark(holder.mark, row.mark,
                    row.accent == 0 ? getColor(R.color.shadow_faint) : row.accent,
                    row.icon);
            holder.title.setText(row.title);
            holder.detail.setText(row.detail);
            boolean loud = row.state.equals("ON") || row.state.equals("IN USE")
                    || row.state.equals("PLAY");
            holder.state.setText(row.state);
            holder.state.setTextColor(loud ? accent() : getColor(R.color.shadow_faint));
            holder.state.setBackground(null);
            holder.state.setPadding(0, 0, 0, 0);
            view.setBackgroundResource(row.state.equals("IN USE")
                    ? R.drawable.row_item_on : R.drawable.row_item);
            return view;
        }
    };

    /** The five parts of a row, looked up once per view rather than per frame. */
    private static final class Holder {
        final TextView index;
        final ImageView mark;
        final TextView title, detail, state;

        Holder(View view) {
            index = view.findViewById(R.id.card_index);
            mark = view.findViewById(R.id.card_mark);
            title = view.findViewById(R.id.card_title);
            detail = view.findViewById(R.id.card_detail);
            state = view.findViewById(R.id.card_state);
        }
    }

    // ---------------------------------------------------------------- small

    private int accent() {
        switch (saturn.preference("launcherAccent", "ice")) {
            case "mint":
                return 0xFF91D6BE;
            case "violet":
                return 0xFFC0ADF4;
            default:
                return getColor(R.color.shadow_accent);
        }
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    /**
     * Say something briefly.
     *
     * Posted rather than shown where the caller is, because most callers are the download
     * and launch workers, and a toast asked for off a looper thread does not fail quietly -
     * it takes the process with it.
     */
    private void toast(String text) {
        main.post(() -> Toast.makeText(MainActivity.this, text, Toast.LENGTH_SHORT).show());
    }
}
