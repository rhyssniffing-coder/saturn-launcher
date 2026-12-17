package dev.saturn.client;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;

import java.util.ArrayList;
import java.util.List;

/**
 * The controls the player touches while a Java version is in a world.
 *
 * The layout is the same file the editor writes, so a player arranges one set of
 * plates and both engines answer with them. A touch on the world is the mouse: a
 * drag turns the view, a tap or a hold breaks, and a second finger places. When the
 * game opens a screen it gives the pointer back; the plates the layout shows in menus
 * stay up and answer with keys, and a touch on the rest of the screen is the mouse
 * so the screen itself can be clicked.
 */
final class RuntimeControls extends View {
    /** Drawn size of a plate that stands on its own, in dp. */
    private static final double JAVA_DIG = 60;
    private static final int ACCENT = 0xFF8FB4D4;

    /** One drawn control and the finger holding it. */
    private static final class Plate {
        Layout.Element element;
        final RectF box = new RectF();
        boolean down;
        boolean lit;
        int pointer = -1;
    }

    private final Layout layout;
    private final double scale;
    private final float density;
    private final int slop;
    private final List<Plate> plates = new ArrayList<>();
    private final List<Plate> pressed = new ArrayList<>();
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint edge = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint words = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Runnable tick = this::poll;

    private boolean grabbed;
    private boolean visible;
    private boolean attached;

    /** The game's pointer position while the pointer is held, in screen pixels. */
    private double cursorX, cursorY;
    private int lookPointer = -1;
    private int usePointer = -1;
    private float downX, downY, lastX, lastY;
    private boolean turned;
    private boolean attackDown;
    /** The finger acting as the mouse on a screen, and whether two fingers are the wheel. */
    private int menuPointer = -1;

    /**
     * Pojav's virtual mouse: a pointer that can be switched on with a plate, moved as
     * an ordinary cursor and clicked, instead of using the whole screen as the world's
     * relative look. It is useful for inventories and menus, where a finger drag is a
     * turn rather than a hover.
     */
    private boolean virtualMouse;
    private int mousePointer = -1;
    private float mouseDownX, mouseDownY;
    private boolean mouseMoved;
    private final Path pointerShape = new Path();

    RuntimeControls(Context context, Layout layout, double scale) {
        super(context);
        this.layout = layout;
        this.scale = scale > 0 ? scale : 100;
        this.density = context.getResources().getDisplayMetrics().density;
        this.slop = ViewConfiguration.get(context).getScaledTouchSlop();
        words.setTextAlign(Paint.Align.CENTER);
        build();
    }

    /** How the view asks for the phone's keyboard when chat opens, and gives it back. */
    interface Keyboard {
        void typing();

        void done();
    }

    private Keyboard keyboard;
    private boolean scrolling;
    private float scrollY;
    private float scrollLeft;

    void setKeyboard(Keyboard keyboard) {
        this.keyboard = keyboard;
    }

    /**
     * The plates to draw: the player's own, plus the two mouse plates a Java world
     * needs when the layout came from an engine whose world is dug by the glass.
     */
    private void build() {
        plates.clear();
        boolean mouse = false;
        for (Layout.Element element : layout.elements) {
            if (element.keys[0] == Layout.Keys.LEFT || element.keys[0] == Layout.Keys.RIGHT) {
                mouse = true;
            }
            Plate plate = new Plate();
            plate.element = element;
            plates.add(plate);
        }
        if (!mouse) {
            // Left of the jump plate, in one row: two thumbs reach them without either
            // one covering the other the way an above-the-corner stack did.
            plates.add(javaPlate("Dig", Layout.Keys.LEFT,
                    "${right} - ${margin} * 2 - ${width} * 2",
                    "${bottom} - ${margin} * 2 - ${height}"));
            plates.add(javaPlate("Place", Layout.Keys.RIGHT,
                    "${right} - ${margin} * 3 - ${width} * 3",
                    "${bottom} - ${margin} * 2 - ${height}"));
        }
        boolean mouseToggle = false;
        for (Layout.Element element : layout.elements) {
            for (int key : element.keys) {
                if (key == Layout.Keys.VIRTUALMOUSE) {
                    mouseToggle = true;
                }
            }
        }
        if (!mouseToggle) {
            // The mouse switch belongs on the overlay even when the layout was made
            // before it existed; the editor can add a movable one as well.
            Layout.Element mouseButton = new Layout.Element();
            mouseButton.name = "Mouse";
            mouseButton.keys[0] = Layout.Keys.VIRTUALMOUSE;
            mouseButton.toggle = true;
            mouseButton.width = JAVA_DIG;
            mouseButton.height = JAVA_DIG;
            mouseButton.x = "${right} - ${margin} * 2 - ${width}";
            mouseButton.y = "${bottom} - ${margin} * 3 - ${height} * 2";
            mouseButton.opacity = 0x30 / 255.0;
            mouseButton.corner = 22;
            mouseButton.strokeWidth = 1.2;
            mouseButton.stroke = 0xFFFFFFFF;
            Plate plate = new Plate();
            plate.element = mouseButton;
            plates.add(plate);
        }
    }

    private Plate javaPlate(String name, int key, String x, String y) {
        Layout.Element element = new Layout.Element();
        element.name = name;
        element.keys[0] = key;
        element.x = x;
        element.y = y;
        element.width = JAVA_DIG;
        element.height = JAVA_DIG;
        element.opacity = 0x30 / 255.0;
        element.corner = 22;
        element.strokeWidth = 1.2;
        element.stroke = 0xFFFFFFFF;
        element.inMenu = false;         // a screen has nothing to dig or place
        Plate plate = new Plate();
        plate.element = element;
        return plate;
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        attached = true;
        post(tick);
    }

    @Override
    protected void onDetachedFromWindow() {
        attached = false;
        releaseAll();
        super.onDetachedFromWindow();
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        super.onSizeChanged(width, height, oldWidth, oldHeight);
        place(width, height);
        if (grabbed) {
            cursorX = width / 2.0;
            cursorY = height / 2.0;
            Jvm.nativeCursor(cursorX, cursorY);
        }
    }

    /** Follow the game's window: hidden until it opens, plates while it exists. */
    private void poll() {
        if (!attached) {
            return;
        }
        int mode;
        try {
            mode = Jvm.HERE ? Jvm.nativeCursorMode() : -1;
        } catch (Throwable noShim) {
            mode = -1;
        }
        boolean nowVisible = mode >= 0;
        boolean nowGrabbed = mode == 1;
        if (nowVisible != visible || nowGrabbed != grabbed) {
            visible = nowVisible;
            grabbed = nowGrabbed;
            releaseAll();
            if (grabbed) {
                if (keyboard != null) {
                    keyboard.done();     // the chat screen closed with the screen
                }
                cursorX = getWidth() / 2.0;
                cursorY = getHeight() / 2.0;
                Jvm.nativeCursor(cursorX, cursorY);
            }
            invalidate();
        }
        postOnAnimation(tick);
    }

    private void place(int width, int height) {
        for (Plate plate : plates) {
            Layout.Element element = plate.element;
            double factor = scale / Math.max(1, layout.scaledAt);
            int w = (int) Math.round(element.width * density * factor);
            int h = (int) Math.round(element.height * density * factor);
            float x = (float) Anchor.evaluate(element.x, width, height, density, w, h);
            float y = (float) Anchor.evaluate(element.y, width, height, density, w, h);
            plate.box.set(x, y, x + w, y + h);
        }
    }

    // ------------------------------------------------------------------ touch

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (!visible) {
            return true;
        }
        int action = event.getActionMasked();
        switch (action) {
        case MotionEvent.ACTION_DOWN:
        case MotionEvent.ACTION_POINTER_DOWN: {
            int index = action == MotionEvent.ACTION_DOWN ? 0 : event.getActionIndex();
            int pointer = event.getPointerId(index);
            float x = event.getX(index), y = event.getY(index);
            Plate plate = under(x, y);
            if (plate != null) {
                plateDown(plate, pointer);
            } else if (virtualMouse) {
                mouseDown(pointer, x, y);
            } else if (grabbed) {
                worldDown(pointer, x, y);
            } else {
                menuDown(event, pointer, x, y);
            }
            return true;
        }
        case MotionEvent.ACTION_MOVE:
            for (int i = 0; i < event.getPointerCount(); i++) {
                int pointer = event.getPointerId(i);
                if (plateOf(pointer) != null) {
                    continue;
                }
                if (virtualMouse) {
                    mouseMove(pointer, event.getX(i), event.getY(i));
                } else if (grabbed) {
                    worldMove(pointer, event.getX(i), event.getY(i));
                } else {
                    menuMove(event, pointer, event.getX(i), event.getY(i));
                }
            }
            return true;
        case MotionEvent.ACTION_POINTER_UP: {
            int index = event.getActionIndex();
            letGo(event, event.getPointerId(index), event.getX(index), event.getY(index));
            return true;
        }
        case MotionEvent.ACTION_UP:
            letGo(event, event.getPointerId(0), event.getX(), event.getY());
            return true;
        case MotionEvent.ACTION_CANCEL:
            releaseAll();
            return true;
        default:
            return true;
        }
    }

    private void letGo(MotionEvent event, int pointer, float x, float y) {
        if (plateOf(pointer) != null) {
            plateUp(pointer);
        } else if (virtualMouse) {
            mouseUp(pointer, x, y);
        } else if (grabbed) {
            worldUp(pointer);
        } else {
            menuUp(event, pointer, x, y);
        }
    }

    private void plateDown(Plate plate, int pointer) {
        if (plate.element.toggle) {
            // A latched plate holds its key until it is tapped again; that is the
            // whole difference between "sneak while I hold this" and "sneak".
            if (plate.lit) {
                keysUp(plate);
                plate.lit = false;
                plate.down = false;
            } else {
                keysDown(plate);
                plate.lit = true;
                plate.down = true;
            }
            invalidate();
            return;
        }
        plate.pointer = pointer;
        plate.down = true;
        keysDown(plate);
        pressed.add(plate);
        invalidate();
    }

    /** The plate a finger is holding, or null when it is not on one. */
    private Plate plateOf(int pointer) {
        for (Plate plate : pressed) {
            if (plate.pointer == pointer) {
                return plate;
            }
        }
        return null;
    }

    private void plateUp(int pointer) {
        for (int i = pressed.size() - 1; i >= 0; i--) {
            Plate plate = pressed.get(i);
            if (plate.pointer == pointer) {
                plate.down = false;
                keysUp(plate);
                pressed.remove(i);
                invalidate();
                return;
            }
        }
    }

    /**
     * A screen owns the pointer: the touch is the mouse, in screen pixels, exactly
     * where the finger is. The game turns the press into a click itself. Two fingers
     * are the wheel, because a list that is longer than the screen has to scroll.
     */
    private void menuDown(MotionEvent event, int pointer, float x, float y) {
        if (scrolling) {
            scrollY = middle(event);
            return;
        }
        if (menuPointer == -1) {
            menuPointer = pointer;
            Jvm.nativeCursor(x, y);
            Jvm.nativeButton(0, 1, 0);
            return;
        }
        // The first finger was a click in waiting; a second turns it into a scroll,
        // so let go before the list starts moving under it.
        Jvm.nativeButton(0, 0, 0);
        menuPointer = -1;
        scrolling = true;
        scrollY = middle(event);
        scrollLeft = 0;
    }

    private void menuMove(MotionEvent event, int pointer, float x, float y) {
        if (scrolling) {
            float y2 = middle(event);
            scrollLeft += y2 - scrollY;
            scrollY = y2;
            float step = 30 * density;
            while (scrollLeft <= -step) {
                scrollLeft += step;
                Jvm.nativeScroll(0, -1);
            }
            while (scrollLeft >= step) {
                scrollLeft -= step;
                Jvm.nativeScroll(0, 1);
            }
        } else if (pointer == menuPointer) {
            Jvm.nativeCursor(x, y);
        }
    }

    private void menuUp(MotionEvent event, int pointer, float x, float y) {
        if (pointer == menuPointer) {
            Jvm.nativeCursor(x, y);
            Jvm.nativeButton(0, 0, 0);
            menuPointer = -1;
        }
        if (scrolling && event.getPointerCount() - 1 <= 1) {
            scrolling = false;      // one finger left: it was the scroll, not a click
        }
    }

    private static float middle(MotionEvent event) {
        float sum = 0;
        for (int i = 0; i < event.getPointerCount(); i++) {
            sum += event.getY(i);
        }
        return event.getPointerCount() == 0 ? 0 : sum / event.getPointerCount();
    }

    // ------------------------------------------------------------ virtual mouse

    /**
     * Switch the pointer on or off.
     *
     * It is a switch, not a drag: the plate that carries it stays lit while the
     * pointer is out, and the next tap puts it away. A screen opening under it does
     * not switch it off; that is the player's choice, not the game's.
     */
    private void setVirtualMouse(boolean on) {
        if (virtualMouse == on) {
            return;
        }
        virtualMouse = on;
        mousePointer = -1;
        if (attackDown) {
            Jvm.nativeButton(0, 0, 0);
            attackDown = false;
        }
        if (usePointer >= 0) {
            Jvm.nativeButton(1, 0, 0);
            usePointer = -1;
        }
        if (menuPointer >= 0) {
            Jvm.nativeButton(0, 0, 0);
            menuPointer = -1;
        }
        Jvm.nativeButton(0, 0, 0);
        lookPointer = -1;
        scrolling = false;
        if (on) {
            cursorX = getWidth() / 2.0;
            cursorY = getHeight() / 2.0;
            if (!grabbed) {
                Jvm.nativeCursor(cursorX, cursorY);
            }
        }
        for (Plate plate : plates) {
            for (int key : plate.element.keys) {
                if (key == Layout.Keys.VIRTUALMOUSE) {
                    plate.lit = on;
                    plate.down = false;
                }
            }
        }
        invalidate();
    }

    /** A finger on the world while the pointer is out puts the pointer where it is. */
    private void mouseDown(int pointer, float x, float y) {
        if (mousePointer != -1) {
            return;
        }
        mousePointer = pointer;
        mouseDownX = x;
        mouseDownY = y;
        mouseMoved = false;
        cursorX = x;
        cursorY = y;
        // In the world the game is looking; moving the pointer should not turn the
        // camera. In a screen it is already an absolute pointer, so it can follow.
        if (!grabbed) {
            Jvm.nativeCursor(cursorX, cursorY);
        }
        invalidate();
    }

    private void mouseMove(int pointer, float x, float y) {
        if (pointer != mousePointer) {
            return;
        }
        if (Math.abs(x - mouseDownX) > slop || Math.abs(y - mouseDownY) > slop) {
            mouseMoved = true;
        }
        cursorX = x;
        cursorY = y;
        if (!grabbed) {
            Jvm.nativeCursor(cursorX, cursorY);
        }
        invalidate();
    }

    private void mouseUp(int pointer, float x, float y) {
        if (pointer != mousePointer) {
            return;
        }
        if (!mouseMoved) {
            cursorX = x;
            cursorY = y;
            Jvm.nativeCursor(cursorX, cursorY);
            Jvm.nativeButton(0, 1, 0);
            Jvm.nativeButton(0, 0, 0);
        }
        mousePointer = -1;
        invalidate();
    }

    /** The world owns the pointer: a held finger digs, a drag turns, a second places. */
    private void worldDown(int pointer, float x, float y) {
        if (lookPointer < 0) {
            lookPointer = pointer;
            downX = lastX = x;
            downY = lastY = y;
            turned = false;
            attackDown = true;
            // Down at once, not on release: breaking a block is holding the world, and a
            // browser of clicks would make every dig a tap that has to be timed.
            Jvm.nativeButton(0, 1, 0);
        } else if (usePointer < 0) {
            usePointer = pointer;
            Jvm.nativeButton(1, 1, 0);
        }
    }

    private void worldMove(int pointer, float x, float y) {
        if (pointer == lookPointer) {
            float dx = x - lastX, dy = y - lastY;
            lastX = x;
            lastY = y;
            if (!turned && (Math.abs(x - downX) > slop || Math.abs(y - downY) > slop)) {
                turned = true;
                if (attackDown) {
                    attackDown = false;
                    Jvm.nativeButton(0, 0, 0);
                }
            }
            if (turned) {
                cursorX += dx;
                cursorY += dy;
                Jvm.nativeCursor(cursorX, cursorY);
            }
        }
    }

    private void worldUp(int pointer) {
        if (pointer == lookPointer) {
            if (!turned && attackDown) {
                Jvm.nativeButton(0, 0, 0);
            }
            attackDown = false;
            lookPointer = -1;
        } else if (pointer == usePointer) {
            Jvm.nativeButton(1, 0, 0);
            usePointer = -1;
        }
    }

    private Plate under(float x, float y) {
        for (int i = plates.size() - 1; i >= 0; i--) {
            Plate plate = plates.get(i);
            Layout.Element element = plate.element;
            boolean shown = grabbed ? element.inGame : element.inMenu;
            if (!shown || element.stick) {
                continue;
            }
            if (inside(plate, x, y)) {
                return plate;
            }
        }
        return null;
    }

    /** Whether a point is on a plate, in the plate's own turned frame. */
    private boolean inside(Plate plate, float x, float y) {
        RectF box = plate.box;
        float cx = box.centerX(), cy = box.centerY();
        double angle = Math.toRadians(plate.element.rotation);
        float dx = x - cx, dy = y - cy;
        float lx = (float) (dx * Math.cos(angle) + dy * Math.sin(angle)) + cx;
        float ly = (float) (-dx * Math.sin(angle) + dy * Math.cos(angle)) + cy;
        return box.contains(lx, ly);
    }

    // ------------------------------------------------------------------ keys

    private void keysDown(Plate plate) {
        for (int key : plate.element.keys) {
            if (key == Layout.Keys.VIRTUALMOUSE) {
                setVirtualMouse(true);
                continue;
            }
            if (key != 0) {
                down(key);
                if (keyboard != null
                        && (key == Layout.Keys.T || key == Layout.Keys.BOARD)) {
                    // Chat is a field on a desktop; on a phone the field is the keyboard.
                    keyboard.typing();
                }
            }
        }
    }

    private void keysUp(Plate plate) {
        for (int key : plate.element.keys) {
            if (key == Layout.Keys.VIRTUALMOUSE) {
                setVirtualMouse(false);
                continue;
            }
            if (key != 0) {
                up(key);
            }
        }
    }

    private static void down(int key) {
        if (key > 0) {
            Jvm.nativeKey(key, 0, 1, 0);
        } else if (key == Layout.Keys.LEFT) {
            Jvm.nativeButton(0, 1, 0);
        } else if (key == Layout.Keys.RIGHT) {
            Jvm.nativeButton(1, 1, 0);
        } else if (key == Layout.Keys.MIDDLE) {
            Jvm.nativeButton(2, 1, 0);
        } else if (key == Layout.Keys.MENU) {
            Jvm.nativeKey(Layout.Keys.ESCAPE, 0, 1, 0);
            Jvm.nativeKey(Layout.Keys.ESCAPE, 0, 0, 0);
        } else if (key == Layout.Keys.WHEEL_UP) {
            Jvm.nativeScroll(0, 1);
        } else if (key == Layout.Keys.WHEEL_DOWN) {
            Jvm.nativeScroll(0, -1);
        }
    }

    private static void up(int key) {
        if (key > 0) {
            Jvm.nativeKey(key, 0, 0, 0);
        } else if (key == Layout.Keys.LEFT) {
            Jvm.nativeButton(0, 0, 0);
        } else if (key == Layout.Keys.RIGHT) {
            Jvm.nativeButton(1, 0, 0);
        } else if (key == Layout.Keys.MIDDLE) {
            Jvm.nativeButton(2, 0, 0);
        }
    }

    /** Let go of everything: used when a screen opens under a held finger. */
    private void releaseAll() {
        for (Plate plate : pressed) {
            plate.down = false;
            keysUp(plate);
        }
        pressed.clear();
        for (Plate plate : plates) {
            if (plate.lit) {
                keysUp(plate);
                plate.lit = false;
                plate.down = false;
            }
        }
        if (attackDown) {
            Jvm.nativeButton(0, 0, 0);
        }
        if (usePointer >= 0) {
            Jvm.nativeButton(1, 0, 0);
        }
        if (menuPointer >= 0) {
            Jvm.nativeButton(0, 0, 0);
        }
        if (mousePointer >= 0) {
            Jvm.nativeButton(0, 0, 0);
            mousePointer = -1;
        }
        attackDown = false;
        lookPointer = -1;
        usePointer = -1;
        menuPointer = -1;
        scrolling = false;
        invalidate();
    }

    // ------------------------------------------------------------------ draw

    @Override
    protected void onDraw(Canvas canvas) {
        if (!visible) {
            return;
        }
        for (Plate plate : plates) {
            Layout.Element element = plate.element;
            boolean shown = grabbed ? element.inGame : element.inMenu;
            if (!shown || element.stick) {
                continue;
            }
            draw(canvas, plate);
        }
        if (virtualMouse) {
            drawPointer(canvas);
        }
    }

    /** Pojav's pointer: an arrow at the hotspot, not the system cursor the phone hides. */
    private void drawPointer(Canvas canvas) {
        float d = density;
        float x = (float) cursorX;
        float y = (float) cursorY;
        pointerShape.reset();
        pointerShape.moveTo(x, y);
        pointerShape.lineTo(x, y + 16 * d);
        pointerShape.lineTo(x + 4.2f * d, y + 11.8f * d);
        pointerShape.lineTo(x + 8.2f * d, y + 19.4f * d);
        pointerShape.lineTo(x + 11.1f * d, y + 18.0f * d);
        pointerShape.lineTo(x + 7.1f * d, y + 10.4f * d);
        pointerShape.lineTo(x + 13 * d, y + 10.4f * d);
        pointerShape.close();
        fill.setStyle(Paint.Style.FILL);
        fill.setColor(0xFFE5E8EA);
        canvas.drawPath(pointerShape, fill);
        edge.setStyle(Paint.Style.STROKE);
        edge.setStrokeWidth(1.5f * d);
        edge.setColor(0xCC131416);
        canvas.drawPath(pointerShape, edge);
        edge.setStyle(Paint.Style.FILL);
        edge.setColor(0xFF9DB8C3);
        canvas.drawCircle(x, y, 1.8f * d, edge);
    }

    private void draw(Canvas canvas, Plate plate) {
        Layout.Element element = plate.element;
        RectF box = plate.box;
        float radius = Math.min(box.width(), box.height()) / 2
                * (float) Math.min(100, Math.max(0, element.corner)) / 100f;
        canvas.save();
        if (element.rotation != 0) {
            canvas.rotate((float) element.rotation, box.centerX(), box.centerY());
        }
        fill.setStyle(Paint.Style.FILL);
        fill.setColor(tint(element.colour, element.opacity + (plate.down ? 0.22 : 0)));
        canvas.drawRoundRect(box, radius, radius, fill);
        edge.setStyle(Paint.Style.STROKE);
        if (element.strokeWidth > 0) {
            edge.setStrokeWidth((float) (element.strokeWidth * density));
            edge.setColor(tint(element.stroke, Math.min(1, element.opacity + 0.5)));
        } else {
            edge.setStrokeWidth(density);
            edge.setColor(plate.down ? 0xCCFFFFFF : 0x40FFFFFF);
        }
        canvas.drawRoundRect(box, radius, radius, edge);
        String label = element.name.isEmpty()
                ? Layout.Keys.name(element.keys[0]) : element.name;
        if (!label.isEmpty()) {
            words.setTextSize(Math.min(box.height() * 0.36f, 15 * density));
            words.setColor(plate.down ? 0xFFFFFFFF : 0xE6FFFFFF);
            canvas.drawText(label.toUpperCase(), box.centerX(),
                    box.centerY() - (words.descent() + words.ascent()) / 2, words);
        }
        if (plate.lit) {
            edge.setStrokeWidth(2 * density);
            edge.setColor(ACCENT);
            RectF rim = new RectF(box);
            rim.inset(density, density);
            canvas.drawRoundRect(rim, radius, radius, edge);
        }
        canvas.restore();
    }

    private static int tint(int rgb, double opacity) {
        int alpha = (int) Math.round(Math.max(0, Math.min(1, opacity)) * 255);
        return (alpha << 24) | (rgb & 0x00FFFFFF);
    }
}
