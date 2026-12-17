/*
 * Copyright (C) 2026 Saturn contributors
 *
 * This file is part of Saturn. The touch-controls editor here is adapted from
 * PojavLauncher's customcontrols (LGPL-3.0) and Zalith Launcher (GPL-3.0),
 * notably the selection handles, rotate/resize gestures and grid snapping.
 * Saturn is free software under the GNU General Public License v3.0. See the LICENSE file.
 */

package dev.saturn.client;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;

import java.util.ArrayList;
import java.util.List;

/**
 * The control layout, laid out and editable.
 *
 * This is the editor's canvas: every element of the layout is a view here, placed by the
 * same expression the game reads, so what a player arranges is what the game answers with.
 * A control is dragged with a finger, its corner pulls it bigger and its top handle turns
 * it; either way the element keeps an expression rather than a number, so the same layout
 * lands in the same corner on a phone of any size.
 *
 * A tap opens what a control does. A drag never does: this used to fire the editor on
 * ACTION_DOWN, which meant that reaching for a plate to move it put a dialog over the
 * screen you were trying to arrange. That is the single reason the editor felt broken, and
 * the reason `moved` is checked before anything is opened.
 *
 * The game draws its own copy of this over the world. It has to: a control that lives in
 * the launcher's window would be hidden by the game's surface, which the platform orders
 * above everything else in that window, and a separate window for it can be seen but never
 * touched.
 */
public final class ControlLayer extends FrameLayout {
    /** What the player's settings say about how the controls look. */
    public static final class Tuning {
        /** Button size, as a percentage: 100 is the size the layout was saved at. */
        public double scale = 100;
        /** When true, moving and resizing snap to the grid, and rotation to 15 degrees. */
        public boolean snap;
        /** Grid size for snapping, in dp. */
        public double grid = 8;
    }

    /** The editor's side of the view: which control the player touched. */
    public interface Listener {
        void picked(Layout.Element element);
    }

    /** Drawn size of a handle. */
    private static final float DOT_DP = 10;
    /** How far a finger has to travel before the press counts as a drag, in raw pixels. */
    private static final float SLOP = 8;
    /** The colour of a selected control's rim and handles. */
    private static final int SELECTED = 0xFF8FB4D4;

    private final Layout layout;
    private final Tuning tuning;
    private final float density;
    private final List<Face> faces = new ArrayList<>();
    /**
     * The canvas size the last placement used.
     *
     * Remembered because an expression is only meaningful against the size it was written
     * for: the editor measures a drag in this canvas and the next placement resolves the
     * expression against it too. Taking the two from different moments is how a plate
     * written at one place came back somewhere else, or outside the screen entirely.
     */
    private int canvasW;
    private int canvasH;
    private Face selected;
    private Listener listener;

    public ControlLayer(Context context, Layout layout, Tuning tuning) {
        super(context);
        // Let a control draw outside its own box, so a rotated button is not cut off by
        // the blank space around it.
        setClipChildren(false);
        setClipToPadding(false);
        this.layout = layout;
        this.tuning = tuning == null ? new Tuning() : tuning;
        this.density = context.getResources().getDisplayMetrics().density;
        build();
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (getWidth() > 0 && getHeight() > 0) {
            place(getWidth(), getHeight());
        }
    }

    public void setListener(Listener listener) {
        this.listener = listener;
    }

    /** The layout on show, which the editor changes in place. */
    public Layout layout() {
        return layout;
    }

    /** Start again from the layout: only needed when controls were added or removed. */
    public void rebuild() {
        build();
    }

    /**
     * Put every face where its expression now says, without touching the view tree.
     *
     * The editor calls this while a slider is moving. Rebuilding the faces instead
     * destroyed and re-created every control on the canvas several times a second, which
     * is a lot of work to spend on a change that only moves things about.
     */
    public void refresh() {
        if (getWidth() > 0) {
            place(getWidth(), getHeight());
        }
        invalidate();
    }

    /**
     * Bring every control back inside the canvas.
     *
     * A plate dragged past an edge is not visible and not touchable, so it cannot be
     * dragged back: the only answer was to reset the layout and lose the rest of it. This
     * is the undo that was missing.
     */
    /**
     * Bring every control back inside the canvas.
     *
     * This reads where the plates actually are, not what their expressions say: a layout
     * imported from elsewhere can hold an expression that lands a control off the screen,
     * and a plate that is off-screen cannot be touched, so it cannot be dragged back by
     * hand. Rebuilding the expression from the real position is what makes this safe to
     * press at any time.
     */
    public void tidy() {
        for (Face face : faces) {
            if (face.parent != null) {
                continue;   // a drawer's buttons follow their drawer
            }
            FrameLayout.LayoutParams params =
                    (FrameLayout.LayoutParams) face.getLayoutParams();
            int x = clamp(params.leftMargin, 0, getWidth() - params.width);
            int y = clamp(params.topMargin, 0, getHeight() - params.height);
            if (x == params.leftMargin && y == params.topMargin) {
                continue;
            }
            params.leftMargin = x;
            params.topMargin = y;
            face.setLayoutParams(params);
            face.anchor(x, y, params.width, params.height);
        }
        refresh();
    }

    private static int clamp(double value, int from, int to) {
        return to < from ? from : (int) Math.max(from, Math.min(to, Math.round(value)));
    }

    /** The same for a size, which stays in dp and is never rounded to a pixel. */
    private static double clamp(double value, double from, double to) {
        return to < from ? from : Math.max(from, Math.min(to, value));
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        // Placed after this pass rather than during it. onSizeChanged runs inside the
        // layout, and a child whose size is changed from in there is told to re-measure
        // by a request the parent is not listening to - which is how every control ended
        // up laid out at the right corner and one pixel wide.
        post(() -> place(getWidth(), getHeight()));
    }

    /** Put every element where its expression says, for this screen. */
    private void place(int width, int height) {
        canvasW = width;
        canvasH = height;
        for (Face face : faces) {
            face.position(width, height);
        }
    }

    /** Rebuild the views from the layout. */
    private void build() {
        removeAllViews();
        faces.clear();
        selected = null;
        for (Layout.Element element : layout.elements) {
            add(element, null, 0);
        }
        if (getWidth() > 0) {
            place(getWidth(), getHeight());
        }
    }

    /**
     * Add one control, and the buttons a drawer opens into.
     *
     * A drawer's children do not stand wherever their own expression says: they are stacked
     * along the drawer's direction, one plate past the next, which is how every launcher
     * with a drawer lays them out and the reason the whole thing moves as one object. So a
     * child is told who its parent is and how far along it sits, and its own expression is
     * kept for the file rather than used for the place.
     */
    private void add(Layout.Element element, Face parent, int index) {
        Face face = new Face(getContext(), element, parent, index);
        faces.add(face);
        addView(face, new FrameLayout.LayoutParams(1, 1));
        for (int i = 0; i < element.sub.size(); i++) {
            add(element.sub.get(i), face, i);
        }
    }

    /** One control, drawn as its layout describes it. */
    private class Face extends View {
        final Layout.Element element;
        /** The drawer this hangs off, or null when it stands on its own. */
        final Face parent;
        /** How far along its drawer it sits, from 0. */
        final int index;
        private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint edge = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint words = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint knob = new Paint(Paint.ANTI_ALIAS_FLAG);
        private int lastX, lastY;
        private float downX, downY;
        private boolean selected;
        private boolean moved;
        /** 0 move, 1 resize (bottom-right), 2 rotate (top-centre). */
        private int mode;
        private final float dot = DOT_DP * density;

        Face(Context context, Layout.Element element, Face parent, int index) {
            super(context);
            this.element = element;
            this.parent = parent;
            this.index = index;
            words.setTextAlign(Paint.Align.CENTER);
            words.setColor(0xFFFFFFFF);
            knob.setStyle(Paint.Style.FILL);
        }

        void markSelected(boolean on) {
            selected = on;
            invalidate();
        }

        /**
         * Place this control for a canvas of the given size.
         *
         * A control that stands on its own goes where its expression says. A drawer's
         * button goes where its drawer ended up, one plate further along the direction the
         * drawer was set to open in.
         */
        void position(int width, int height) {
            double scale = tuning.scale / Math.max(1, layout.scaledAt);
            int w = (int) Math.round(element.width * density * scale);
            int h = (int) Math.round(element.height * density * scale);
            int x, y;
            if (parent == null) {
                x = (int) Math.round(Anchor.evaluate(element.x, width, height,
                        density, w, h));
                y = (int) Math.round(Anchor.evaluate(element.y, width, height,
                        density, w, h));
            } else {
                FrameLayout.LayoutParams own =
                        (FrameLayout.LayoutParams) parent.getLayoutParams();
                int step = (index + 1) * Math.round(8 * density);
                int across = own.width + step;
                boolean horizontal = "LEFT".equals(parent.element.direction)
                        || "RIGHT".equals(parent.element.direction);
                boolean backwards = "LEFT".equals(parent.element.direction)
                        || "UP".equals(parent.element.direction);
                x = own.leftMargin + (horizontal ? backwards ? -across : across : 0);
                y = own.topMargin + (horizontal ? 0 : backwards ? -across : across);
            }
            FrameLayout.LayoutParams params =
                    (FrameLayout.LayoutParams) getLayoutParams();
            params.leftMargin = x;
            params.topMargin = y;
            params.width = w;
            params.height = h;
            setLayoutParams(params);
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float width = getWidth(), height = getHeight();
            float radius = Math.min(width, height) / 2
                    * (float) Math.min(100, Math.max(0, element.corner)) / 100f;
            canvas.save();
            if (element.rotation != 0) {
                canvas.rotate((float) element.rotation, width / 2f, height / 2f);
            }
            RectF box = new RectF(0, 0, width, height);
            fill.setStyle(Paint.Style.FILL);
            fill.setColor(tint(element.colour, element.opacity));
            canvas.drawRoundRect(box, radius, radius, fill);
            if (element.strokeWidth > 0) {
                edge.setStyle(Paint.Style.STROKE);
                edge.setStrokeWidth((float) (element.strokeWidth * density));
                edge.setColor(tint(element.stroke, element.opacity));
                canvas.drawRoundRect(box, radius, radius, edge);
            } else {
                // The editor's own affordance, and not in the file. A plate saved the way
                // every launcher's default saves one - black, at thirty per cent - is the
                // same black this canvas is, so the player is arranging twelve things they
                // cannot see. Pojav gets away with it because the game is behind its
                // editor; here the rim is what makes the thing findable.
                edge.setStyle(Paint.Style.STROKE);
                edge.setStrokeWidth(density);
                edge.setColor(0x40FFFFFF);
                canvas.drawRoundRect(new RectF(1, 1, width - 1, height - 1),
                        radius, radius, edge);
            }
            if (!element.name.isEmpty() && !mark(canvas, width, height)) {
                words.setTextSize(Math.min(height * 0.4f, 15 * density));
                canvas.drawText(element.name.toUpperCase(), width / 2,
                        height / 2 - (words.descent() + words.ascent()) / 2, words);
            }
            if (element.stick) {
                stick(canvas, width, height, radius);
            }
            if (selected) {
                handles(canvas, width, height, radius);
            }
            canvas.restore();
        }

        /** The selected control's rim, and the two handles that change its shape. */
        private void handles(Canvas canvas, float width, float height, float radius) {
            edge.setStyle(Paint.Style.STROKE);
            edge.setStrokeWidth(2 * density);
            edge.setColor(SELECTED);
            canvas.drawRoundRect(new RectF(1, 1, width - 1, height - 1), radius, radius, edge);
            // One handle, in the corner furthest from the thumb that moves the plate.
            // A second one for rotation was tried and taken out again: on a 50 dp plate
            // two handles leave no body to tap, and turning a control is a thing the sheet
            // does with a number you can read.
            float r = Math.min(dot, Math.min(width, height) / 3f);
            edge.setColor(0xFF0B0B0D);
            canvas.drawCircle(width - r, height - r, r, edge);
            knob.setColor(0xFFFFFFFF);
            canvas.drawCircle(width - r, height - r, r * 0.7f, knob);
        }

        /**
         * A stick drawn as the stick it is: a ring, and the knob that a finger pushes
         * about inside it. Without this a movement stick looked exactly like a button,
         * which made the layout impossible to read at a glance.
         */
        private void stick(Canvas canvas, float width, float height, float radius) {
            float r = Math.min(width, height) / 2 - 2 * density;
            edge.setStyle(Paint.Style.STROKE);
            edge.setStrokeWidth(density);
            edge.setColor(tint(0xFFFFFFFF, Math.min(1, element.opacity + .25)));
            canvas.drawCircle(width / 2, height / 2, r, edge);
            knob.setColor(tint(0xFFFFFFFF, Math.min(1, element.opacity + .35)));
            canvas.drawCircle(width / 2, height / 2, r * .42f, knob);
        }

        /**
         * The mouse or keyboard mark, so the plate in the editor is the plate in the game:
         * the same hand, the same shape, and no word to translate.
         */
        private boolean mark(Canvas canvas, float width, float height) {
            Paint ink = new Paint(Paint.ANTI_ALIAS_FLAG);
            ink.setColor(tint(element.stroke, element.opacity));
            ink.setStyle(Paint.Style.STROKE);
            ink.setStrokeWidth(2 * density);
            Paint lit = new Paint(Paint.ANTI_ALIAS_FLAG);
            lit.setColor(tint(0xFFFFFFFF, Math.min(1, element.opacity + 0.3)));
            int code = element.keys.length > 0 ? element.keys[0] : 0;
            boolean left = code == Layout.Keys.LEFT, right = code == Layout.Keys.RIGHT;
            boolean middle = code == Layout.Keys.MIDDLE, board = code == Layout.Keys.BOARD;
            if (!(left || right || middle || board)) {
                return false;
            }
            if (board) {
                float bw = width * 0.58f, bh = height * 0.38f;
                float bx = (width - bw) / 2, by = (height - bh) / 2;
                canvas.drawRoundRect(new RectF(bx, by, bx + bw, by + bh),
                        bh * 0.22f, bh * 0.22f, ink);
                for (int row = 0; row < 2; row++) {
                    for (int column = 0; column < 4; column++) {
                        float kx = bx + bw * 0.12f + column * bw * 0.2f;
                        float ky = by + bh * 0.22f + row * bh * 0.42f;
                        canvas.drawRect(kx, ky, kx + bw * 0.13f, ky + bh * 0.26f, lit);
                    }
                }
                return true;
            }
            float mw = width * 0.36f, mh = height * 0.54f;
            float mx = (width - mw) / 2, my = (height - mh) / 2;
            canvas.drawRoundRect(new RectF(mx, my, mx + mw, my + mh),
                    12 * density, 12 * density, ink);
            float half = mw / 2;
            if (left || middle) {
                canvas.drawRect(mx, my, mx + half, my + mh * 0.42f, lit);
            }
            if (right || middle) {
                canvas.drawRect(mx + half, my, mx + mw, my + mh * 0.42f, lit);
            }
            if (middle) {
                canvas.drawRect(mx + half * 0.55f, my + mh * 0.08f,
                        mx + half * 1.45f, my + mh * 0.26f, lit);
            }
            return true;
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int action = event.getActionMasked();
            if (action == MotionEvent.ACTION_DOWN) {
                ControlLayer.this.select(this);
                float[] local = local(event);
                float r = Math.min(dot, Math.min(getWidth(), getHeight()) / 3f);
                // The corner is its own band, not a radius around a point. A finger-sized
                // reach around the handle covered the whole middle of a 50 dp plate, so
                // grabbing the body to move it resized it instead - and a plate dragged
                // into a 24 by 540 sliver looks exactly like a control that got lost.
                mode = local[0] > getWidth() - 2 * r
                        && local[1] > getHeight() - 2 * r ? 1 : 0;
                downX = event.getRawX();
                downY = event.getRawY();
                lastX = Math.round(downX);
                lastY = Math.round(downY);
                moved = false;
                return true;
            }
            if (action == MotionEvent.ACTION_MOVE) {
                moved |= Math.abs(event.getRawX() - downX) > SLOP
                        || Math.abs(event.getRawY() - downY) > SLOP;
                if (mode == 1) {
                    resize(event);
                } else if (moved) {
                    move(Math.round(event.getRawX()) - lastX,
                            Math.round(event.getRawY()) - lastY);
                }
                lastX = Math.round(event.getRawX());
                lastY = Math.round(event.getRawY());
                return true;
            }
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                // A press that never travelled is a tap: open what it does. A drag, even a
                // small one, is a move or a resize - never the editor.
                boolean tap = !moved && mode == 0;
                if (!tap && mode == 0) {
                    settle();
                }
                mode = 0;
                if (tap && listener != null) {
                    listener.picked(element);
                }
                return true;
            }
            return true;
        }

        /** Touch point in this control's own (unrotated) frame. */
        private float[] local(MotionEvent event) {
            float cx = getWidth() / 2f, cy = getHeight() / 2f;
            float dx = event.getX() - cx, dy = event.getY() - cy;
            double a = Math.toRadians(element.rotation);
            return new float[] {
                (float) (dx * Math.cos(a) + dy * Math.sin(a)) + cx,
                (float) (-dx * Math.sin(a) + dy * Math.cos(a)) + cy,
            };
        }

        /** Grow the control from its top-left, holding the corner you grabbed. */
        private void resize(MotionEvent event) {
            float[] local = local(event);
            float r = Math.min(dot, Math.min(getWidth(), getHeight()) / 3f);
            // The same bounds the sheet's sliders offer, so a finger that runs away off
            // the corner cannot leave a plate too big to be a plate or too small to hit.
            double nw = clamp(local[0] + r, 24 * density, 240 * density);
            double nh = clamp(local[1] + r, 24 * density, 240 * density);
            if (tuning.snap) {
                nw = clamp(snap(nw), 24 * density, 240 * density);
                nh = clamp(snap(nh), 24 * density, 240 * density);
            }
            element.width = nw / density;
            element.height = nh / density;
            ControlLayer.this.refresh();
        }

        /**
         * Drag a control about, stopping at the edge of the canvas.
         *
         * The expression is not rewritten here: the plate follows the finger from its
         * layout parameters, and {@link #settle} writes the one expression when the finger
         * lifts. Rewriting it on every move meant the plate was re-placed from an
         * expression that had just been derived from a size it was not about to be drawn
         * at, and a drag could end with the control nowhere near where it was left.
         */
        private void move(int dx, int dy) {
            FrameLayout.LayoutParams params =
                    (FrameLayout.LayoutParams) getLayoutParams();
            int nx = clamp(params.leftMargin + dx, 0, canvasW - params.width);
            int ny = clamp(params.topMargin + dy, 0, canvasH - params.height);
            if (tuning.snap) {
                nx = (int) clamp(snap(nx), 0, canvasW - params.width);
                ny = (int) clamp(snap(ny), 0, canvasH - params.height);
            }
            params.leftMargin = nx;
            params.topMargin = ny;
            setLayoutParams(params);
            invalidate();
        }

        /** Turn the plate's final position into the expression the game will read. */
        private void settle() {
            FrameLayout.LayoutParams params =
                    (FrameLayout.LayoutParams) getLayoutParams();
            anchor(params.leftMargin, params.topMargin, params.width, params.height);
        }

        private double snap(double pixels) {
            return Math.round(pixels / (tuning.grid * density)) * tuning.grid * density;
        }

        /**
         * Keep the position as an expression, measured from whichever edge it is nearer.
         *
         * The offsets are written in dp, not in this device's pixels. That is the whole
         * reason a layout made on a small phone still means the same corner on a large
         * one: `px(1800)` is a fact about one screen, and `${right} - ${width} - dp(24)`
         * is a fact about a thumb.
         */
        void anchor(int x, int y, int width, int height) {
            int across = canvasW == 0 ? getResources().getDisplayMetrics().widthPixels
                    : canvasW;
            int tall = canvasH == 0 ? getResources().getDisplayMetrics().heightPixels
                    : canvasH;
            element.x = x + width / 2 < across / 2
                    ? "${left} + dp(" + Math.round(x / density) + ")"
                    : "${right} - dp(" + Math.round((across - x - width) / density)
                            + ") - ${width}";
            element.y = y + height / 2 < tall / 2
                    ? "${top} + dp(" + Math.round(y / density) + ")"
                    : "${bottom} - dp(" + Math.round((tall - y - height) / density)
                            + ") - ${height}";
        }
    }

    /** Select a control so its handles show; tapping empty space passes null. */
    void select(Face face) {
        if (selected == face) {
            return;
        }
        if (selected != null) {
            selected.markSelected(false);
        }
        selected = face;
        if (face != null) {
            face.markSelected(true);
        }
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
            select(null);
        }
        return super.onTouchEvent(event);
    }

    /** The layout's colour, with the element's own opacity. */
    private static int tint(int rgb, double opacity) {
        int alpha = (int) Math.round(Math.max(0, Math.min(1, opacity)) * 255);
        return (alpha << 24) | (rgb & 0x00FFFFFF);
    }
}
