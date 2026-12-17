/*
 * Copyright (C) 2026 Saturn contributors
 *
 * This file is part of Saturn. The touch-controls editor here is adapted from
 * PojavLauncher's customcontrols (LGPL-3.0) and Zalith Launcher (GPL-3.0).
 * Saturn is free software: you can redistribute it and/or modify it under the
 * terms of the GNU General Public License v3.0. See the LICENSE file.
 */

package dev.saturn.client;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;

import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The control editor: the game's own control layer, in a screen, with the buttons free to
 * move.
 *
 * It is the same view the game puts over the world, which is the only way that what a
 * player arranges is what they play with. One control is dragged with a finger, its corner
 * pulls it bigger, its top handle turns it, and a tap - and only a tap, never a drag -
 * opens what it does.
 *
 * Layouts are read and written in the shape PojavLauncher and Zalith Launcher use, in any
 * of the eight versions of it that are in circulation, so a layout made there opens here
 * at the same size and in the same corners, and one made here opens there. See
 * {@link Layout}.
 */
public final class ControlsActivity extends Activity {
    private static final int EXPORT = 4;
    private static final int IMPORT = 5;
    /** The things the bottom strip offers, in the order a player reaches for them. */
    private static final String[] ACTIONS = {"Add", "Stick", "Mouse", "Drawer", "Tidy", "Snap",
            "Open", "Set default", "Import", "Export", "Reset"};

    private final ControlLayer.Tuning tuning = new ControlLayer.Tuning();
    private Saturn saturn;
    private Layout layout;
    private ControlLayer layer;
    private String name = "default";
    private TextView title;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        saturn = Saturn.open(this);
        name = saturn.preference("defaultCtrl", "default");
        layout = Layout.load(saturn.files(), name);
        tuning.scale = scale();

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(getColor(R.color.shadow_black));
        root.addView(head());
        layer = new ControlLayer(this, layout, tuning);
        layer.setListener(this::open);
        root.addView(layer, new LinearLayout.LayoutParams(-1, 0, 1f));
        root.addView(bar());
        setContentView(root);
        rename();
    }
    /** The layout's name and how much is in it, with the two ways out. */
    private View head() {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(dp(10), dp(6), dp(6), dp(2));
        title = new TextView(this);
        title.setTextColor(getColor(R.color.shadow_silver));
        title.setTextSize(14);
        row.addView(title, new LinearLayout.LayoutParams(0, -2, 1f));
        add(row, "Save", v -> save());
        add(row, "Back", v -> leave());
        return row;
    }

    /** The strip of things the editor can do, along the bottom where a thumb is. */
    private View bar() {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(dp(6), dp(2), dp(6), dp(6));
        for (int i = 0; i < ACTIONS.length; i++) {
            final int index = i;
            Button chip = new Button(this);
            chip.setText(ACTIONS[i]);
            chip.setTextSize(11);
            chip.setAllCaps(false);
            chip.setTextColor(getColor(index == 5 && tuning.snap
                    ? R.color.shadow_accent : R.color.shadow_mist));
            chip.setBackgroundResource(index == 5 && tuning.snap
                    ? R.drawable.chip_on : R.drawable.chip);
            chip.setOnClickListener(v -> act(index, chip));
            LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-2, dp(40));
            params.setMargins(dp(3), 0, dp(3), 0);
            row.addView(chip, params);
        }
        android.widget.HorizontalScrollView scroll =
                new android.widget.HorizontalScrollView(this);
        scroll.setScrollBarStyle(View.SCROLLBARS_OUTSIDE_OVERLAY);
        scroll.addView(row);
        return scroll;
    }

    /**
     * One of the strip's actions.
     *
     * Snap is the only one that changes the strip itself, so it is handed its own chip to
     * rim; the rest just do their thing.
     */
    private void act(int index, Button chip) {
        if (index == 5) {
            tuning.snap = !tuning.snap;
            chip.setBackgroundResource(tuning.snap ? R.drawable.chip_on : R.drawable.chip);
            chip.setTextColor(getColor(tuning.snap
                    ? R.color.shadow_accent : R.color.shadow_mist));
            return;
        }
        switch (index) {
            case 0: add(false); break;
            case 1: add(true); break;
            case 2: mouse(); break;
            case 3: drawer(); break;
            case 4: layer.tidy(); break;
            case 6: choose(); break;
            case 7: makeDefault(); break;
            case 8: importLayout(); break;
            case 9: export(); break;
            case 10: reset(); break;
            default: break;
        }
    }

    /** A small flat button in a row. */
    private void add(LinearLayout into, String label, View.OnClickListener action) {
        Button button = new Button(this);
        button.setText(label);
        button.setTextSize(12);
        button.setAllCaps(false);
        button.setTextColor(getColor(R.color.shadow_silver));
        button.setBackgroundResource(R.drawable.chip);
        button.setOnClickListener(action);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                -2, dp(40));
        params.setMargins(dp(3), 0, dp(3), 0);
        into.addView(button, params);
    }

    // --- the controls themselves ---

    /** A new control, where there is room for it. */
    private void add(boolean stick) {
        Layout.Element element = new Layout.Element();
        if (stick) {
            element.name = "Move";
            element.stick = true;
            element.keys = new int[] {Layout.Keys.W, Layout.Keys.A,
                    Layout.Keys.S, Layout.Keys.D};
            element.width = 120;
            element.height = 120;
            element.corner = 100;
            element.opacity = 0.3;
            element.x = "${left} + dp(24)";
            element.y = "${bottom} - dp(24) - ${height}";
        } else {
            element.name = "New";
            element.keys = new int[] {Layout.Keys.SPACE, 0, 0, 0};
            element.x = "${left} + dp(60)";
            element.y = "${top} + dp(60)";
        }
        layout.elements.add(element);
        layer.rebuild();
        rename();
        open(element);
    }

    /** Pojav's pointer: a plate that switches the virtual mouse on and off. */
    private void mouse() {
        Layout.Element element = new Layout.Element();
        element.name = "Mouse";
        element.keys = new int[] {Layout.Keys.VIRTUALMOUSE, 0, 0, 0};
        element.toggle = true;
        element.width = 54;
        element.height = 54;
        element.opacity = 0.3;
        element.corner = 22;
        element.strokeWidth = 1.2;
        element.stroke = 0xFFFFFFFF;
        element.x = "${right} - ${margin} * 2 - ${width}";
        element.y = "${bottom} - ${margin} * 3 - ${height} * 2";
        layout.elements.add(element);
        layer.rebuild();
        rename();
        open(element);
    }

    /** A drawer: one plate that opens a row of others out of itself. */
    private void drawer() {        Layout.Element element = new Layout.Element();
        element.name = "Drawer";
        element.width = 40;
        element.height = 40;
        element.corner = 100;
        element.x = "${left} + dp(80)";
        element.y = "${top} + dp(80)";
        Layout.Element child = new Layout.Element();
        child.name = "1";
        child.keys = new int[] {Layout.Keys.SPACE, 0, 0, 0};
        element.sub.add(child);
        layout.elements.add(element);
        layer.rebuild();
        rename();
        open(element);
    }

    /** What a control does, in a scrollable sheet: the form is longer than a phone. */
    private void open(Layout.Element element) {
        LinearLayout form = new LinearLayout(this);
        form.setOrientation(LinearLayout.VERTICAL);
        form.setPadding(dp(14), dp(6), dp(14), 0);

        EditText label = new EditText(this);
        label.setText(element.name);
        label.setInputType(InputType.TYPE_CLASS_TEXT);
        label.setTextColor(getColor(R.color.shadow_silver));
        form.addView(label);

        // Up to four keys at once, as Pojav lets a button carry: W with a mouse button,
        // or a modifier alongside the key. Empty ones are simply "None".
        for (int i = 0; i < 4; i++) {
            keyRow(form, "Key " + (i + 1), i, element);
        }

        if (element.stick) {
            form.addView(check("Lock forward", element.forwardLock,
                    on -> element.forwardLock = on));
            form.addView(check("Wherever the finger points", element.absolute,
                    on -> element.absolute = on));
        }
        form.addView(check("Stays down after a tap", element.toggle,
                on -> element.toggle = on));
        form.addView(check("A drag across it slides", element.swipeable,
                on -> element.swipeable = on));
        form.addView(check("Let touches pass through", element.passthrough,
                on -> element.passthrough = on));
        form.addView(check("Show in the world", element.inGame, on -> element.inGame = on));
        form.addView(check("Show in a menu", element.inMenu, on -> element.inMenu = on));

        if (!element.sub.isEmpty() || element.name.equals("Drawer")) {
            direction(form, element);
            form.addView(words("Buttons in the drawer: " + element.sub.size()));
            Button another = plain("Add one");
            another.setOnClickListener(v -> {
                Layout.Element child = new Layout.Element();
                child.name = Integer.toString(element.sub.size() + 1);
                child.keys = new int[] {Layout.Keys.SPACE, 0, 0, 0};
                element.sub.add(child);
                layer.rebuild();
            });
            form.addView(another);
        }

        form.addView(words("Width"));
        form.addView(slider(24, 240, (int) element.width, value -> {
            element.width = value;
            layer.refresh();
        }));
        form.addView(words("Height"));
        form.addView(slider(24, 240, (int) element.height, value -> {
            element.height = value;
            layer.refresh();
        }));
        form.addView(words("Opacity"));
        form.addView(slider(5, 100, (int) (element.opacity * 100), value -> {
            element.opacity = value / 100.0;
            layer.refresh();
        }));
        form.addView(words("Roundness"));
        form.addView(slider(0, 100, (int) element.corner, value -> {
            element.corner = value;
            layer.refresh();
        }));
        form.addView(words("Fill colour"));
        form.addView(colours(element.colour, colour -> {
            element.colour = colour;
            layer.refresh();
        }));
        form.addView(words("Outline colour"));
        form.addView(colours(element.stroke, colour -> {
            element.stroke = colour;
            layer.refresh();
        }));
        form.addView(words("Outline thickness"));
        form.addView(slider(0, 12, (int) element.strokeWidth, value -> {
            element.strokeWidth = value;
            layer.refresh();
        }));
        form.addView(words("Rotation"));
        form.addView(slider(0, 360, (int) element.rotation, value -> {
            element.rotation = value;
            layer.refresh();
        }));

        ScrollView scroll = new ScrollView(this);
        scroll.addView(form);
        new AlertDialog.Builder(this)
                .setView(scroll)
                .setPositiveButton("Done", (dialog, which) -> {
                    element.name = label.getText().toString();
                    layer.rebuild();
                    rename();
                })
                .setNeutralButton("Copy", (dialog, which) -> {
                    layout.elements.add(copy(element));
                    layer.rebuild();
                    rename();
                })
                .setNegativeButton("Delete", (dialog, which) -> {
                    layout.elements.remove(element);
                    layer.rebuild();
                    rename();
                })
                .show();
    }

    /** Which way a drawer opens, since that is the only thing about it a player can set. */
    private void direction(LinearLayout form, Layout.Element element) {
        form.addView(words("Opens"));
        Button chosen = new Button(this);
        chosen.setText(element.direction);
        chosen.setAllCaps(false);
        chosen.setTextColor(getColor(R.color.shadow_silver));
        chosen.setBackgroundResource(R.drawable.chip);
        chosen.setOnClickListener(v -> new AlertDialog.Builder(this)
                .setTitle("Which way the buttons come out")
                .setItems(new String[] {"UP", "DOWN", "LEFT", "RIGHT", "FREE"},
                        (dialog, which) -> {
                            element.direction = new String[] {"UP", "DOWN", "LEFT",
                                    "RIGHT", "FREE"}[which];
                            chosen.setText(element.direction);
                            layer.refresh();
                        })
                .show());
        form.addView(chosen);
    }

    private interface Codes {
        void chose(int code);
    }

    private interface Values {
        void gave(int value);
    }

    private interface Switches {
        void set(boolean on);
    }

    private interface Colours {
        void gave(int colour);
    }

    /** A row for one of the up-to-four keys a control can press at once. */
    private void keyRow(LinearLayout form, String label, int index,
            Layout.Element element) {
        form.addView(words(label));
        Button key = new Button(this);
        key.setText(Layout.Keys.name(element.keys[index]));
        key.setAllCaps(false);
        key.setTextColor(getColor(R.color.shadow_silver));
        key.setBackgroundResource(R.drawable.chip);
        key.setOnClickListener(v -> pick(code -> {
            element.keys[index] = code;
            key.setText(Layout.Keys.name(code));
            layer.refresh();
        }));
        form.addView(key);
    }

    /** The list of keys a control can be given. */
    private void pick(Codes whenChosen) {
        String[] names = Layout.Keys.PICK;
        new AlertDialog.Builder(this)
                .setTitle("A key")
                .setItems(names, (dialog, which) -> {
                    String label = names[which];
                    if (label.equals("Custom…")) {
                        type(whenChosen);
                    } else {
                        whenChosen.chose(Layout.Keys.code(label));
                    }
                })
                .setNeutralButton("None", (dialog, which) -> whenChosen.chose(0))
                .show();
    }

    /** Type a raw GLFW keycode, for keys the list does not name. */
    private void type(Codes whenChosen) {
        EditText input = new EditText(this);
        input.setInputType(InputType.TYPE_CLASS_NUMBER);
        input.setTextColor(getColor(R.color.shadow_silver));
        input.setHint("GLFW keycode, e.g. 87");
        new AlertDialog.Builder(this)
                .setTitle("Custom keycode")
                .setView(input)
                .setPositiveButton("Set", (dialog, which) -> {
                    try {
                        whenChosen.chose(Integer.parseInt(
                                input.getText().toString().trim()));
                    } catch (NumberFormatException bad) {
                        toast("that is not a number");
                    }
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    private TextView words(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(getColor(R.color.shadow_faint));
        view.setTextSize(12);
        view.setPadding(0, dp(8), 0, dp(2));
        return view;
    }

    private SeekBar slider(int from, int to, int at, Values whenSet) {
        SeekBar bar = new SeekBar(this);
        bar.setMax(to - from);
        bar.setProgress(Math.max(0, Math.min(to - from, at - from)));
        bar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seek, int value, boolean fromUser) {
                if (fromUser) {
                    whenSet.gave(value + from);
                }
            }

            @Override
            public void onStartTrackingTouch(SeekBar seek) {}

            @Override
            public void onStopTrackingTouch(SeekBar seek) {}
        });
        return bar;
    }

    private CheckBox check(String text, boolean at, Switches whenSet) {
        CheckBox box = new CheckBox(this);
        box.setText(text);
        box.setTextColor(getColor(R.color.shadow_silver));
        box.setChecked(at);
        box.setOnCheckedChangeListener((view, on) -> whenSet.set(on));
        return box;
    }

    /** A strip of preset colours with a custom-hex entry at the end. */
    private LinearLayout colours(int current, Colours whenSet) {
        final int[] palette = {
                0xFF000000, 0xFF15151A, 0xFF444444, 0xFF8FB4D4,
                0xFFE3A0A0, 0xFFE8B87A, 0xFF74B98E, 0xFFC0ADF4,
        };
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(0, dp(4), 0, dp(4));
        for (int colour : palette) {
            Button swatch = new Button(this);
            swatch.setBackgroundColor(colour);
            swatch.setText("");
            LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                    dp(30), dp(30), 1f);
            params.setMargins(dp(2), 0, dp(2), 0);
            swatch.setLayoutParams(params);
            swatch.setOnClickListener(v -> {
                whenSet.gave(colour);
                layer.refresh();
            });
            row.addView(swatch);
        }
        Button hex = plain("Hex");
        hex.setOnClickListener(v -> askHex(whenSet));
        row.addView(hex);
        return row;
    }

    /** A small flat chip, for the actions that have no colour of their own. */
    private Button plain(String label) {
        Button button = new Button(this);
        button.setText(label);
        button.setTextSize(12);
        button.setAllCaps(false);
        button.setTextColor(getColor(R.color.shadow_silver));
        button.setBackgroundResource(R.drawable.chip);
        button.setLayoutParams(new LinearLayout.LayoutParams(-2, dp(34), 1f));
        return button;
    }

    /** Type a hex colour, RRGGBB. */
    private void askHex(Colours whenSet) {
        EditText input = new EditText(this);
        input.setInputType(InputType.TYPE_CLASS_TEXT);
        input.setTextColor(getColor(R.color.shadow_silver));
        input.setHint("RRGGBB, e.g. 33AAFF");
        new AlertDialog.Builder(this)
                .setTitle("Custom colour")
                .setView(input)
                .setPositiveButton("Set", (dialog, which) -> {
                    try {
                        String text = input.getText().toString().trim().replace("#", "");
                        whenSet.gave(0xFF000000 | Integer.parseInt(text, 16));
                        layer.refresh();
                    } catch (RuntimeException bad) {
                        toast("that is not a colour");
                    }
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    /**
     * A duplicate, put where it can be seen.
     *
     * It used to land on the exact pixels of the one it came from, so the layout gained a
     * control and the screen looked unchanged - which read as the button not working.
     */
    private Layout.Element copy(Layout.Element from) {
        Layout.Element other = new Layout.Element();
        other.name = from.name;
        other.keys = from.keys.clone();
        other.x = from.x;
        other.y = from.y;
        other.width = from.width;
        other.height = from.height;
        other.opacity = from.opacity;
        other.corner = from.corner;
        other.colour = from.colour;
        other.stroke = from.stroke;
        other.strokeWidth = from.strokeWidth;
        other.toggle = from.toggle;
        other.swipeable = from.swipeable;
        other.inGame = from.inGame;
        other.inMenu = from.inMenu;
        other.stick = from.stick;
        other.forwardLock = from.forwardLock;
        other.absolute = from.absolute;
        other.passthrough = from.passthrough;
        other.rotation = from.rotation;
        other.sub = new ArrayList<>(from.sub);
        other.x = "${left} + dp(96)";
        other.y = "${top} + dp(96)";
        return other;
    }

    // --- layouts ---

    private void rename() {
        title.setText(name + "  ·  " + layout.elements.size() + " controls");
    }

    private void save() {
        try {
            layout.scaledAt = tuning.scale;
            layout.save(saturn.files(), name);
            toast("Saved " + name);
        } catch (Exception failure) {
            toast("could not save: " + failure);
        }
    }

    /** The layouts on the device, to start editing another one. */
    private void choose() {
        List<String> found = new ArrayList<>();
        found.add("default");
        java.io.File[] saved = Layout.folder(saturn.files())
                .listFiles((dir, file) -> file.endsWith(".json"));
        if (saved != null) {
            for (java.io.File file : saved) {
                String stem = file.getName().substring(0, file.getName().length() - 5);
                if (!found.contains(stem)) {
                    found.add(stem);
                }
            }
        }
        String[] names = found.toArray(new String[0]);
        new AlertDialog.Builder(this)
                .setTitle("A layout")
                .setItems(names, (dialog, which) -> {
                    name = names[which];
                    layout = Layout.load(saturn.files(), name);
                    replace(layer, layout);
                    rename();
                })
                .show();
    }

    /** Put a new layer in the same place as the old one. */
    private void replace(ControlLayer old, Layout fresh) {
        ControlLayer next = new ControlLayer(this, fresh, tuning);
        next.setListener(this::open);
        LinearLayout parent = (LinearLayout) old.getParent();
        parent.addView(next, parent.indexOfChild(old));
        parent.removeView(old);
        layer = next;
    }

    private void makeDefault() {
        try {
            layout.scaledAt = tuning.scale;
            layout.save(saturn.files(), name);
            saturn.setPreference("defaultCtrl", name);
            toast(name + " is what the game starts with");
        } catch (Exception failure) {
            toast("could not save: " + failure);
        }
    }

    private void reset() {
        new AlertDialog.Builder(this)
                .setTitle("Start again")
                .setMessage("This layout is replaced with the controls the game gives a "
                        + "new player. What you had is left on disk until you save over it.")
                .setPositiveButton("Replace", (dialog, which) -> {
                    layout = Layout.defaults();
                    replace(layer, layout);
                    rename();
                })
                .setNegativeButton("Keep", null)
                .show();
    }

    private void export() {
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("application/json");
        intent.putExtra(Intent.EXTRA_TITLE, name + ".json");
        startActivityForResult(intent, EXPORT);
    }

    private void importLayout() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        startActivityForResult(intent, IMPORT);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (result != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        Uri uri = data.getData();
        try {
            if (request == EXPORT) {
                writeOut(uri, Layout.write(layout));
                toast("Written out as a Pojav layout");
            } else {
                Layout read = Layout.read(readIn(uri));
                layout = read;
                replace(layer, read);
                rename();
                toast(read.elements.size() + " controls read, version " + read.version);
            }
        } catch (Exception failure) {
            toast("could not " + (request == EXPORT ? "write" : "read") + ": " + failure);
        }
    }

    private void writeOut(Uri uri, String text) throws Exception {
        try (OutputStream out = getContentResolver().openOutputStream(uri)) {
            if (out != null) {
                out.write(text.getBytes("UTF-8"));
            }
        }
    }

    private String readIn(Uri uri) throws Exception {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) {
                throw new IllegalStateException("nothing to read");
            }
            java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                bytes.write(buffer, 0, read);
            }
            return new String(bytes.toByteArray(), "UTF-8");
        }
    }

    private void leave() {
        finish();
    }

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    /** The button size the settings screen set, which the game reads as well. */
    private double scale() {
        String text = Saturn.readLines(saturn.envFile(), '=').get("SATURN_BUTTON_SCALE");
        try {
            return text == null ? 100 : Double.parseDouble(text.trim());
        } catch (NumberFormatException nonsense) {
            return 100;
        }
    }

    private void toast(String text) {
        Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
    }
}
