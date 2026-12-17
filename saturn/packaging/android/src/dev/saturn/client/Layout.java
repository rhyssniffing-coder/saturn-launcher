/*
 * Copyright (C) 2026 Saturn contributors
 *
 * This file is part of Saturn. The control-layout format here is the same shape
 * PojavLauncher (LGPL-3.0) and Zalith Launcher (GPL-3.0) use, so layouts pass
 * between them. Saturn is free software under the GNU General Public License
 * v3.0. See the LICENSE file.
 */

package dev.saturn.client;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * A control layout, in the shape every other Android launcher writes one.
 *
 * A layout is a list of elements — buttons, a movement stick, drawers of
 * buttons — and each element says where it stands with an expression rather than
 * a number: `${right} - ${margin} * 2 - ${width}` is "in the bottom-right corner,
 * one margin from the edge", and it still means that on a phone twice the width
 * of another. Sizes are dp, so a button is the size a thumb expects whatever the
 * screen's pixels are.
 *
 * Keeping that format is deliberate. A player who already laid out controls for
 * another launcher can share the folder and keep their layout; the file the
 * editor saves is the file the game plays with, and the file either launcher
 * reads.
 */
public final class Layout {
    /** The format this writes, and the lowest one it still reads. */
    public static final int VERSION = 8;

    /** One control: a button, a stick or a drawer. */
    public static final class Element {
        /** What the player named it, and what the button shows. */
        public String name = "";
        /** GLFW key numbers, up to four at once: W and a mouse button together. */
        public int[] keys = new int[4];
        /** Where it stands, as expressions in the screen's own units. */
        public String x = "${left} + ${margin}";
        public String y = "${bottom} - ${margin} - ${height}";
        /** Its size, in dp. */
        public double width = 48;
        public double height = 48;
        /** 0 is invisible, 1 is solid. Thirty per cent is the plate everyone uses. */
        public double opacity = 0x4D / 255.0;
        /** 0 is square, 100 is a disc. */
        public double corner = 0;
        public int colour = 0x000000;
        public int stroke = 0xFFFFFFFF;
        public double strokeWidth = 0;
        /** Stay down after a tap, rather than only while it is held. */
        public boolean toggle;
        /** A drag across it presses the next one, so a row reads as a wheel. */
        public boolean swipeable;
        /** Shown while the world has the pointer, and while a screen has it. */
        public boolean inGame = true;
        public boolean inMenu = true;
        /** A stick: eight directions, or anywhere the finger points. */
        public boolean stick;
        public boolean forwardLock;
        public boolean absolute;
        /** A touch on this control is passed to the game, not captured by it. */
        public boolean passthrough;
        /** A drawer: the buttons it opens into, and which way they go. */
        public List<Element> sub = new ArrayList<>();
        public String direction = "UP";
        /** Rotation about the control's centre, in degrees clockwise. */
        public double rotation = 0;
    }
    public int version = VERSION;
    /** The button size the layout was saved at, so a later change rescales it. */
    public double scaledAt = 100;
    public final List<Element> elements = new ArrayList<>();

    /** The folder the layouts live in, in the game's own files. */
    public static File folder(File files) {
        return new File(files, "controls");
    }

    /** The layout the player chose, or the built-in one when nothing was saved. */
    public static Layout load(File files, String name) {
        File file = new File(folder(files), name + ".json");
        if (file.isFile()) {
            try {
                return read(new String(java.nio.file.Files.readAllBytes(file.toPath()),
                        "UTF-8"));
            } catch (Exception ignored) {
                // A layout that will not parse is no reason not to play: the
                // default is always there, and the file stays for whoever broke it.
            }
        }
        return defaults();
    }

    public void save(File files, String name) throws Exception {
        File file = new File(folder(files), name + ".json");
        if (file.getParentFile() != null) {
            file.getParentFile().mkdirs();
        }
        Saturn.write(file, write(this));
    }

    /**
     * Read a layout any launcher wrote, in whatever version it last saved.
     *
     * Pojav's format has been through seven revisions and every one of them is still in
     * circulation inside real layout files. Rather than refuse the older ones, each
     * difference is undone here in the same order their own converter does it, so a file
     * from 2019 arrives at the same place a file from last week does.
     */
    public static Layout read(String text) throws Exception {
        Layout layout = new Layout();
        JSONObject root = new JSONObject(text);
        int version = root.optInt("version", 1);
        layout.version = version;
        layout.scaledAt = percent(root.optDouble("scaledAt", 100));
        add(layout.elements, root.optJSONArray("mControlDataList"), false, version);
        add(layout.elements, root.optJSONArray("mJoystickDataList"), true, version);
        JSONArray drawers = root.optJSONArray("mDrawerDataList");
        if (drawers != null) {
            for (int i = 0; i < drawers.length(); i++) {
                JSONObject drawer = drawers.optJSONObject(i);
                if (drawer == null) {
                    continue;
                }
                // A drawer's own fields are not at its top level: Pojav's ControlDrawerData
                // holds a ControlData under `properties` and names its children
                // `buttonProperties`. Reading the drawer flat, which is what this used to do,
                // gave every imported drawer the default size in the top-left corner.
                Element element = one(drawer.optJSONObject("properties"), false, version);
                element.direction = drawer.optString("orientation", element.direction);
                element.sub = new ArrayList<>();
                add(element.sub, drawer.optJSONArray("buttonProperties"), false, version);
                layout.elements.add(element);
            }
        }
        if (version < 3) {
            squareJoysticks(layout);
        }
        if (version < 8) {
            layout.version = VERSION;
        }
        sane(layout);
        return layout;
    }

    /**
     * What the file means by the size its layouts were saved at.
     *
     * Pojav writes a multiplier - 1.0 is the size the buttons are - and this launcher has
     * always written a percentage, where 100 is the same thing. Read one as the other and
     * every control imported from outside arrives a hundred times too big, which is the
     * most spectacular way for an import to fail and the reason the number is normalised
     * here rather than trusted.
     */
    static double percent(double savedAt) {
        return savedAt < 5 ? savedAt * 100 : savedAt;
    }

    /**
     * Before v6 a joystick was allowed to be taller than wide, and `${height}` was used
     * inside its own position. Make it square the way their converter does, and move the
     * places that referenced the old height so the plate stays where it was drawn.
     */
    private static void squareJoysticks(Layout layout) {
        for (Element element : layout.elements) {
            if (!element.stick || element.height <= element.width) {
                continue;
            }
            double ratio = element.height / element.width;
            element.x = element.x.replace("${height}", "(" + ratio + " * ${height})");
            element.y = element.y.replace("${height}", "(" + ratio + " * ${height})")
                    + " + (" + (ratio - 1) + " * ${height})";
            element.height = element.width;
        }
    }

    /**
     * Throw away what cannot be drawn.
     *
     * A zero-sized control divides the position expressions by nothing useful, and an
     * expression that came out of a broken edit carries "Infinity" in it. Their own loader
     * drops those entries rather than drawing them, and a layout that arrives here whole is
     * worth more than a layout that arrives with one invisible plate nobody can delete.
     */
    private static void sane(Layout layout) {
        layout.elements.removeIf(Layout::insane);
        for (Element element : layout.elements) {
            element.sub.removeIf(Layout::insane);
        }
    }

    private static boolean insane(Element element) {
        return element.width <= 0 || element.height <= 0
                || element.x.contains("Infinity") || element.y.contains("Infinity");
    }

    private static void add(List<Element> into, JSONArray list, boolean stick, int version) {
        if (list == null) {
            return;
        }
        for (int i = 0; i < list.length(); i++) {
            JSONObject object = list.optJSONObject(i);
            if (object != null) {
                into.add(one(object, stick, version));
            }
        }
    }

    /**
     * One control, from the object that describes it.
     *
     * @param version the file's format version, which decides what `strokeWidth` means
     *                and whether the position is an expression at all
     */
    private static Element one(JSONObject object, boolean stick, int version) {
        Element element = new Element();
        if (object == null) {
            return element;
        }
        element.name = object.optString("name", "");
        element.x = position(object, "dynamicX", "x", true, element.x);
        element.y = position(object, "dynamicY", "y", false, element.y);
        element.width = object.optDouble("width", element.width);
        element.height = object.optDouble("height", element.height);
        // v1 named it `transparency` and counted up from zero the other way round.
        element.opacity = version < 2
                ? (100 - object.optInt("transparency", 100)) / 100.0
                : object.optDouble("opacity", element.opacity);
        element.corner = version < 2
                ? (object.optBoolean("isRound") ? 35 : 0)
                : object.optDouble("cornerRadius", element.corner);
        element.colour = object.optInt("bgColor", element.colour);
        element.stroke = object.optInt("strokeColor", element.stroke);
        element.strokeWidth = object.optDouble("strokeWidth", element.strokeWidth);
        if (version < 5) {
            // Until v5 the outline was a percentage of the plate's own half-size.
            element.strokeWidth = element.strokeWidth / 100.0
                    * (Math.max(element.width, element.height) / 2);
        }
        element.toggle = object.optBoolean("isToggle", element.toggle);
        element.swipeable = object.optBoolean("isSwipeable", element.swipeable);
        element.inGame = object.optBoolean("displayInGame", element.inGame);
        element.inMenu = object.optBoolean("displayInMenu", element.inMenu);
        element.stick = stick;
        element.forwardLock = object.optBoolean("forwardLock", element.forwardLock);
        element.absolute = object.optBoolean("absolute", element.absolute);
        element.passthrough = object.optBoolean("passThruEnabled", element.passthrough);
        element.rotation = object.optDouble("rotation", element.rotation);
        keys(element, object, version);
        return element;
    }

    /**
     * The keys a control presses, from whichever name its era used.
     *
     * v1 had one `keycode` and three separate modifier booleans; every version since has an
     * array of up to four. Both land in the same four slots here. Note that a *stick* also
     * uses `keycodes` - the field is inherited, and the drawer-shaped object Pojav calls
     * `properties` is a control's fields, never a list of keys.
     */
    private static void keys(Element element, JSONObject object, int version) {
        JSONArray list = object.optJSONArray("keycodes");
        if (list == null) {
            list = object.optJSONArray("properties");
        }
        if (list != null) {
            for (int i = 0; i < list.length() && i < 4; i++) {
                element.keys[i] = list.optInt(i);
            }
            return;
        }
        if (version >= 2) {
            return;
        }
        int next = 0;
        if (object.optBoolean("holdShift")) {
            element.keys[next++] = Keys.SHIFT;
        }
        if (object.optBoolean("holdCtrl")) {
            element.keys[next++] = Keys.CONTROL;
        }
        if (object.optBoolean("holdAlt")) {
            element.keys[next++] = Keys.ALT;
        }
        element.keys[next] = object.optInt("keycode", 0);
    }

    /**
     * Where a control stands, as an expression.
     *
     * v1 and v2 wrote plain pixel coordinates and no expression at all, which is exactly
     * the thing that does not survive being opened on a different phone. Their converter's
     * answer is kept: the pixel becomes the fraction of the screen it was on, and that
     * fraction is what the expression says.
     */
    private static String position(JSONObject object, String expression, String plain,
            boolean horizontal, String whenAbsent) {
        String written = object.optString(expression, "");
        if (!written.isEmpty() && !written.equals("null")) {
            return written;
        }
        if (!object.has(plain)) {
            return whenAbsent;
        }
        double pixels = object.optDouble(plain);
        double across = horizontal ? screenX() : screenY();
        return (across <= 0 ? 0 : pixels / across) + " * ${"
                + (horizontal ? "screen_width" : "screen_height") + "}";
    }

    /** This device's window, for turning a bare pixel into a fraction of the screen. */
    private static double screenX() {
        return android.content.res.Resources.getSystem().getDisplayMetrics().widthPixels;
    }

    private static double screenY() {
        return android.content.res.Resources.getSystem().getDisplayMetrics().heightPixels;
    }

    /**
     * Write it back in the shape Pojav and Zalith read.
     *
     * Buttons in `mControlDataList`, sticks in `mJoystickDataList` with their keys in
     * `keycodes` like any other control - and also in `properties`, which is the name this
     * project's own Rust engine looks under for a stick. A drawer nests its own fields
     * under `properties` and keeps its children in `buttonProperties`, because that is what
     * its class is made of.
     */
    public static String write(Layout layout) throws Exception {
        JSONObject root = new JSONObject();
        JSONArray buttons = new JSONArray();
        JSONArray sticks = new JSONArray();
        JSONArray drawers = new JSONArray();
        for (Element element : layout.elements) {
            if (!element.sub.isEmpty()) {
                JSONArray children = new JSONArray();
                for (Element child : element.sub) {
                    children.put(json(child, false));
                }
                JSONObject drawer = new JSONObject();
                drawer.put("properties", json(element, false));
                drawer.put("buttonProperties", children);
                drawer.put("orientation", element.direction);
                drawers.put(drawer);
            } else {
                (element.stick ? sticks : buttons).put(json(element, true));
            }
        }
        root.put("version", VERSION);
        root.put("scaledAt", layout.scaledAt);
        root.put("mControlDataList", buttons);
        root.put("mJoystickDataList", sticks);
        root.put("mDrawerDataList", drawers);
        return root.toString(2);
    }

    private static JSONObject json(Element element, boolean both) {
        JSONObject object = new JSONObject();
        try {
            object.put("name", element.name);
            object.put("dynamicX", element.x);
            object.put("dynamicY", element.y);
            object.put("width", element.width);
            object.put("height", element.height);
            object.put("opacity", element.opacity);
            object.put("cornerRadius", element.corner);
            object.put("bgColor", element.colour);
            object.put("strokeColor", element.stroke);
            object.put("strokeWidth", element.strokeWidth);
            object.put("isToggle", element.toggle);
            object.put("isSwipeable", element.swipeable);
            object.put("passThruEnabled", element.passthrough);
            object.put("displayInGame", element.inGame);
            object.put("displayInMenu", element.inMenu);
            if (element.stick) {
                object.put("forwardLock", element.forwardLock);
                object.put("absolute", element.absolute);
            }
            object.put("rotation", element.rotation);
            JSONArray keys = new JSONArray();
            for (int key : element.keys) {
                keys.put(key);
            }
            object.put("keycodes", keys);
            if (element.stick && both) {
                // The name this engine's reader was written against; Pojav ignores it.
                object.put("properties", keys);
            }
        } catch (Exception impossible) {
            throw new IllegalStateException(impossible);
        }
        return object;
    }

    /**
     * The layout a player gets before they make one, in the arrangement the
     * Android launchers that came before this one settled on: a cross of square
     * walking plates under the left thumb, the screens you reach for in wide
     * plates at the top-left, jump and inventory under the right thumb, and no
     * dig or place button at all — those are the glass, held still to break and
     * tapped to place.
     *
     * The plates are the same shape and colour there: 50 dp square, 80 by 30 wide,
     * black at thirty per cent, sharp corners, no outline.
     */
    public static Layout defaults() {
        Layout layout = new Layout();
        layout.elements.add(wide("F3", Keys.F3, "${margin}", "${margin}"));
        layout.elements.add(wide("T", Keys.T, "${margin} * 2 + ${width}", "${margin}"));
        layout.elements.add(wide("TAB", Keys.TAB, "${margin} * 4 + ${width} * 3", "${margin}"));
        layout.elements.add(wide("F5", Keys.F5, "${margin}", "${height} + ${margin}"));
        layout.elements.add(wide("ESC", Keys.ESCAPE, "${margin}", "${height} * 2 + ${margin} * 2"));
        layout.elements.add(square("W", Keys.W, "${margin} * 2 + ${width}",
                "${bottom} - ${margin} * 3 - ${height} * 2"));
        layout.elements.add(square("A", Keys.A, "${margin}",
                "${bottom} - ${margin} * 2 - ${height}"));
        layout.elements.add(square("S", Keys.S, "${margin} * 2 + ${width}",
                "${bottom} - ${margin}"));
        layout.elements.add(square("D", Keys.D, "${margin} * 3 + ${width} * 2",
                "${bottom} - ${margin} * 2 - ${height}"));
        layout.elements.add(square("E", Keys.E, "${margin} * 3 + ${width} * 2",
                "${bottom} - ${margin}"));
        layout.elements.add(square("SHIFT", Keys.SHIFT, "${margin} * 2 + ${width}",
                "${screen_height} - ${margin} * 2 - ${height} * 2"));
        layout.elements.add(square("JUMP", Keys.SPACE, "${right} - ${margin} * 2 - ${width}",
                "${bottom} - ${margin} * 2 - ${height}"));
        Element mouse = square("MOUSE", Keys.VIRTUALMOUSE,
                "${right} - ${margin} * 2 - ${width}",
                "${bottom} - ${margin} * 3 - ${height} * 2");
        mouse.toggle = true;
        mouse.swipeable = false;
        layout.elements.add(mouse);
        return layout;
    }

    /** A walking plate: 50 dp square, and slid across to change direction. */
    private static Element square(String name, int key, String x, String y) {
        Element element = plate(name, key, x, y);
        element.width = 50;
        element.height = 50;
        element.swipeable = true;
        return element;
    }

    /** A screen's plate: 80 by 30, the wide shape the top-left row is made of. */
    private static Element wide(String name, int key, String x, String y) {
        Element element = plate(name, key, x, y);
        element.width = 80;
        element.height = 30;
        return element;
    }

    private static Element plate(String name, int key, String x, String y) {
        Element element = new Element();
        element.name = name;
        element.keys[0] = key;
        element.x = x;
        element.y = y;
        return element;
    }

    /** The names the editor offers, and the key each one stands for. */
    public static final class Keys {
        public static final int W = 87, A = 65, S = 83, D = 68;
        public static final int SPACE = 32, SHIFT = 340, CONTROL = 341, ALT = 342;
        public static final int E = 69, Q = 81, T = 84, F = 70, ESCAPE = 256;
        public static final int TAB = 258, ENTER = 257, BACKSPACE = 259;
        public static final int UP = 265, DOWN = 264, LEFT_ARROW = 263, RIGHT_ARROW = 262;
        public static final int F1 = 290, F2 = 291, F3 = 292, F4 = 293, F5 = 294, F6 = 295,
                F7 = 296, F8 = 297, F9 = 298, F10 = 299, F11 = 300, F12 = 301;
        public static final int MINUS = 45, EQUAL = 61, LEFT_BRACKET = 91, RIGHT_BRACKET = 93,
                SEMICOLON = 59, APOSTROPHE = 39, COMMA = 44, PERIOD = 46, SLASH = 47,
                BACKSLASH = 92, GRAVE = 96;
        /**
         * The mouse and the typing board are named with negative numbers, which is
         * what a layout written elsewhere uses for them: {@code 0} means "no key",
         * so a button cannot be both nothing and the left mouse button. These match
         * PojavLauncher's special-button codes so a layout carries over unchanged.
         */
        public static final int LEFT = -3, RIGHT = -4, MIDDLE = -6, BOARD = -1;
        public static final int WHEEL_UP = -7, WHEEL_DOWN = -8, MENU = -9;
        public static final int TOGGLECTRL = -2, VIRTUALMOUSE = -5;
        /** Sentinel for the "type your own GLFW number" branch of the picker. */
        public static final int CUSTOM = -1000;

        /** What the player sees for a code, in the picker and on the button. */
        public static String name(int code) {
            if (code == 0) {
                return "None";
            }
            if (code >= 65 && code <= 90) {
                return String.valueOf((char) code);
            }
            if (code >= 48 && code <= 57) {
                return String.valueOf((char) code);
            }
            switch (code) {
                case SPACE: return "Space";
                case SHIFT: return "Shift";
                case CONTROL: return "Ctrl";
                case ALT: return "Alt";
                case E: return "E";
                case Q: return "Q";
                case T: return "T";
                case F: return "F";
                case ESCAPE: return "Esc";
                case TAB: return "Tab";
                case ENTER: return "Enter";
                case BACKSPACE: return "Back";
                case MINUS: return "-";
                case EQUAL: return "=";
                case LEFT_BRACKET: return "[";
                case RIGHT_BRACKET: return "]";
                case SEMICOLON: return ";";
                case APOSTROPHE: return "'";
                case COMMA: return ",";
                case PERIOD: return ".";
                case SLASH: return "/";
                case BACKSLASH: return "\\";
                case GRAVE: return "`";
                case UP: return "Up";
                case DOWN: return "Down";
                case LEFT_ARROW: return "Left";
                case RIGHT_ARROW: return "Right";
                case F1: return "F1";
                case F2: return "F2";
                case F3: return "F3";
                case F4: return "F4";
                case F5: return "F5";
                case F6: return "F6";
                case F7: return "F7";
                case F8: return "F8";
                case F9: return "F9";
                case F10: return "F10";
                case F11: return "F11";
                case F12: return "F12";
                case LEFT: return "Dig";
                case RIGHT: return "Place";
                case MIDDLE: return "Pick block";
                case BOARD: return "Keyboard";
                case WHEEL_UP: return "Wheel up";
                case WHEEL_DOWN: return "Wheel down";
                case MENU: return "Escape";
                case TOGGLECTRL: return "Toggle ctrl";
                case VIRTUALMOUSE: return "Virtual mouse";
                default: return "#" + code;
            }
        }

        /** The names on offer in the editor, in the order a player looks for them. */
        public static final String[] PICK;
        static {
            java.util.ArrayList<String> list = new java.util.ArrayList<>();
            list.add("None");
            for (char c = 'A'; c <= 'Z'; c++) {
                list.add(String.valueOf(c));
            }
            for (char c = '0'; c <= '9'; c++) {
                list.add(String.valueOf(c));
            }
            list.add("Space");
            list.add("Shift");
            list.add("Ctrl");
            list.add("Alt");
            list.add("Esc");
            list.add("Tab");
            list.add("Enter");
            list.add("Back");
            list.add("`");
            list.add("-");
            list.add("=");
            list.add("[");
            list.add("]");
            list.add(";");
            list.add("'");
            list.add(",");
            list.add(".");
            list.add("/");
            list.add("\\");
            list.add("Up");
            list.add("Down");
            list.add("Left");
            list.add("Right");
            list.add("F1");
            list.add("F2");
            list.add("F3");
            list.add("F4");
            list.add("F5");
            list.add("F6");
            list.add("F7");
            list.add("F8");
            list.add("F9");
            list.add("F10");
            list.add("F11");
            list.add("F12");
            list.add("Dig");
            list.add("Place");
            list.add("Pick block");
            list.add("Keyboard");
            list.add("Wheel up");
            list.add("Wheel down");
            list.add("Escape");
            list.add("Toggle ctrl");
            list.add("Virtual mouse");
            list.add("Custom…");
            PICK = list.toArray(new String[0]);
        }

        /** The code behind a name from {@link #PICK}. */
        public static int code(String label) {
            if (label == null || label.equals("None") || label.equals("Custom…")) {
                return 0;
            }
            if (label.length() == 1) {
                char c = label.charAt(0);
                if (c >= 'A' && c <= 'Z') {
                    return c;
                }
                if (c >= '0' && c <= '9') {
                    return c;
                }
                switch (c) {
                    case '-': return MINUS;
                    case '=': return EQUAL;
                    case '[': return LEFT_BRACKET;
                    case ']': return RIGHT_BRACKET;
                    case ';': return SEMICOLON;
                    case '\'': return APOSTROPHE;
                    case ',': return COMMA;
                    case '.': return PERIOD;
                    case '/': return SLASH;
                    case '\\': return BACKSLASH;
                    case '`': return GRAVE;
                    default: return 0;
                }
            }
            switch (label) {
                case "Space": return SPACE;
                case "Shift": return SHIFT;
                case "Ctrl": return CONTROL;
                case "Alt": return ALT;
                case "E": return E;
                case "Q": return Q;
                case "T": return T;
                case "F": return F;
                case "Esc": return ESCAPE;
                case "Tab": return TAB;
                case "Enter": return ENTER;
                case "Back": return BACKSPACE;
                case "Up": return UP;
                case "Down": return DOWN;
                case "Left": return LEFT_ARROW;
                case "Right": return RIGHT_ARROW;
                case "F1": return F1;
                case "F2": return F2;
                case "F3": return F3;
                case "F4": return F4;
                case "F5": return F5;
                case "F6": return F6;
                case "F7": return F7;
                case "F8": return F8;
                case "F9": return F9;
                case "F10": return F10;
                case "F11": return F11;
                case "F12": return F12;
                case "Dig": return LEFT;
                case "Place": return RIGHT;
                case "Pick block": return MIDDLE;
                case "Keyboard": return BOARD;
                case "Wheel up": return WHEEL_UP;
                case "Wheel down": return WHEEL_DOWN;
                case "Escape": return MENU;
                case "Toggle ctrl": return TOGGLECTRL;
                case "Virtual mouse": return VIRTUALMOUSE;
                default: return 0;
            }
        }
    }
}
