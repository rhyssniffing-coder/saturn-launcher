package dev.saturn.client;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.util.AttributeSet;
import android.view.Choreographer;
import android.view.View;

/**
 * The moving shadow behind the interface.
 *
 * Three soft bodies of light drift slowly over black, on paths that do not repeat for
 * minutes, so the page is never a still image but is never busy either. This is the
 * identity of the screen: depth that moves like smoke, rather than decoration sitting on
 * top of a flat colour. Each body also breathes, because a light that only travels reads
 * as a dot being moved about, and one that travels and swells reads as something coming
 * in or going away.
 *
 * It is deliberately cheap. The gradients are built once and only their matrices change per
 * frame; every body is filled inside its own circle rather than as a rectangle across the
 * whole screen, which is the same picture for a fraction of the pixels; the clock is the
 * system's own and is capped well under the display's rate; and the clock stops the moment
 * the view leaves the window, because a launcher that costs battery while nobody is looking
 * at it has failed at the one job it has.
 */
public class ShadowBackdrop extends View implements Choreographer.FrameCallback {
    /** Wash the page, or gather along the sidebar's edge. */
    public enum Kind {
        PAGE,
        SIDEBAR
    }

    /** One body every 50 ms is the most this view asks of a frame. */
    private static final long FRAME_PERIOD_NS = 1_000_000_000L / 20;
    /**
     * Whether the player has asked for motion, read once per screen rather than once per
     * frame: it lives in a file, and a backdrop that re-reads that file every time the
     * window gains focus is a view doing disk I/O on the thing it is supposed to be saving.
     */
    private static Boolean wanted;

    private final Kind kind;
    private final Paint body = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint edge = new Paint();
    private final RadialGradient[] lights = new RadialGradient[3];
    private final Matrix[] moves = new Matrix[3];
    private final float[] spread = {0.85f, 1.15f, 0.65f};
    /** Phase, travel and breathing speeds per body, in seconds, none of them related. */
    private final float[][] drift = {
        {0.0f, 0.031f, 0.017f, 0.011f},
        {2.1f, 0.019f, 0.026f, 0.008f},
        {4.3f, 0.024f, 0.013f, 0.015f},
    };
    private long lastFrameNs;
    private final long epochNs = System.nanoTime();
    private boolean running;
    private boolean motion;

    public ShadowBackdrop(Context context) {
        this(context, Kind.PAGE);
    }

    /**
     * So a screen can put the backdrop in its layout rather than build it.
     *
     * The AttributeSet reaches super(): a view's id is read there, and a backdrop that
     * dropped it could never be found by findViewById.
     */
    public ShadowBackdrop(Context context, AttributeSet attrs) {
        super(context, attrs);
        android.content.res.TypedArray values = context.obtainStyledAttributes(
                attrs, R.styleable.ShadowBackdrop);
        Kind drawn;
        try {
            drawn = values.getInt(R.styleable.ShadowBackdrop_backdropKind, 0) == 1
                    ? Kind.SIDEBAR : Kind.PAGE;
        } finally {
            values.recycle();
        }
        this.kind = drawn;
        finish();
    }

    public ShadowBackdrop(Context context, Kind kind) {
        super(context);
        this.kind = kind;
        finish();
    }

    /** The paints and gradients every constructor shares. */
    private void finish() {
        // Cold silver-blue and one near-white, all of them faint: on black, three lights at
        // a fifth of full already read as a room, and anything brighter becomes a poster.
        int[] colours = {0x2E8FB4D4, 0x24C8CCD3, 0x1E4E7796};
        for (int i = 0; i < lights.length; i++) {
            lights[i] = new RadialGradient(0, 0, 1, colours[i], 0x00000000,
                    Shader.TileMode.CLAMP);
            moves[i] = new Matrix();
        }
        edge.setShader(new LinearGradient(0, 0, 0, 1, 0x00000000, 0x99000000,
                Shader.TileMode.CLAMP));
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        refreshMotion();
    }

    /** Static by default. No callback survives a hidden or unfocused launcher. */
    public void refreshMotion() {
        if (wanted == null) {
            wanted = "1".equals(Saturn.open(getContext()).preference("launcherMotion", "0"));
        }
        motion = wanted && android.animation.ValueAnimator.areAnimatorsEnabled();
        frost();
        updateClock();
        invalidate();
    }

    /**
     * Frosted glass, where the platform can do it in the compositor.
     *
     * A RenderEffect runs on the render thread once per repaint, so the drifting light
     * behind the explorer reads as something seen through a pane without this view
     * sampling a single pixel itself. It is applied to the sidebar only: the same effect
     * across a whole phone screen costs more GPU than a launcher should spend on
     * decoration, and the page's gradients are already soft enough to pass for it.
     *
     * Below API 31 there is no such effect, and the view is left as it was drawn.
     */
    private void frost() {
        if (android.os.Build.VERSION.SDK_INT < 31 || kind != Kind.SIDEBAR) {
            return;
        }
        float radius = 9f * getResources().getDisplayMetrics().density;
        setRenderEffect(android.graphics.RenderEffect.createBlurEffect(radius, radius,
                Shader.TileMode.CLAMP));
    }

    /**
     * Forget the cached answer, so a change made on the settings screen is seen the next
     * time a backdrop is asked to move.
     */
    public static void forgetPreference() {
        wanted = null;
    }

    private void updateClock() {
        boolean active = motion && isAttachedToWindow() && isShown()
                && getWindowVisibility() == VISIBLE && hasWindowFocus();
        Choreographer clock = Choreographer.getInstance();
        clock.removeFrameCallback(this);
        running = active;
        if (active) {
            lastFrameNs = 0;
            clock.postFrameCallback(this);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            refreshMotion();
        } else {
            updateClock();
        }
    }

    @Override
    protected void onWindowVisibilityChanged(int visibility) {
        super.onWindowVisibilityChanged(visibility);
        updateClock();
    }

    @Override
    protected void onDetachedFromWindow() {
        running = false;
        Choreographer.getInstance().removeFrameCallback(this);
        super.onDetachedFromWindow();
    }

    @Override
    public void doFrame(long frameTimeNanos) {
        if (!running) {
            return;
        }
        if (frameTimeNanos - lastFrameNs >= FRAME_PERIOD_NS) {
            lastFrameNs = frameTimeNanos;
            invalidate();
        }
        Choreographer.getInstance().postFrameCallbackDelayed(this, 50);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float width = getWidth();
        float height = getHeight();
        if (width <= 0f || height <= 0f) {
            return;
        }
        canvas.drawColor(0xFF000000);
        float seconds = motion ? (System.nanoTime() - epochNs) / 1_000_000_000f : 12f;
        float span = Math.max(width, height);
        for (int i = 0; i < lights.length; i++) {
            float phase = seconds * drift[i][1] + drift[i][0];
            float x;
            float y;
            if (kind == Kind.SIDEBAR) {
                // A sidebar's shadow belongs to its edge, so the bodies are pulled into a
                // band along it instead of spread over the page.
                x = width * (0.18f + 0.3f * (float) Math.sin(phase));
                y = height * (0.5f + 0.46f * (float) Math.sin(phase * 0.83f + i * 1.9f));
            } else {
                // Two unrelated frequencies per body: no light is where it was a minute
                // ago, which is what stops the drift reading as a loop.
                x = width * (0.5f + 0.42f * (float) Math.sin(phase));
                y = height * (0.5f + 0.38f * (float) Math.sin(phase * 1.37f + i));
            }
            // The breathing is a third of the radius, slow enough to read as depth and not
            // as a pulse.
            float breathe = 1f + 0.3f * (float) Math.sin(seconds * drift[i][3] + i * 2.1f);
            float radius = span * spread[i] * (kind == Kind.SIDEBAR ? 0.55f : 0.7f)
                    * breathe;
            moves[i].setScale(radius, radius);
            moves[i].postTranslate(x, y);
            lights[i].setLocalMatrix(moves[i]);
            body.setShader(lights[i]);
            // A circle, not the whole screen. CLAMP means everything past the radius is
            // already transparent, so the pixels outside it were only ever being blended
            // with nothing.
            canvas.drawCircle(x, y, radius, body);
        }
        if (kind == Kind.SIDEBAR) {
            // A hard falloff at the bottom edge, so the panel lifts off the page rather
            // than stopping where its colour does. The shader is one unit tall and is
            // stretched here, which keeps it out of the frame budget.
            canvas.save();
            canvas.scale(1f, height);
            canvas.drawRect(0, 0, width, height, edge);
            canvas.restore();
        }
    }
}
