/*
 * A window for a game that asks for a desktop one.
 *
 * Minecraft reaches for GLFW, which on a desktop opens the operating system's
 * window system. Android has none of that: a window here is a Surface the
 * activity owns, and GL is GLES rather than OpenGL. Nothing publishes a
 * libglfw.so for Android - the launchers that show Java Minecraft on a phone
 * each carry their own, built from sources they do not let anyone reuse - so
 * this is ours: the GLFW C ABI the game's LWJGL dlopens, answered with EGL on
 * the surface the launcher hands down and an input queue the launcher feeds
 * from touch, keys and its on-screen controls.
 *
 * It answers GLFW only. GL is a separate renderer (MobileGlues) the launcher
 * loads into the linker's global group before the runtime starts; LWJGL's
 * undefined gl* names and eglGetProcAddress bind to it, and it translates
 * desktop GL to the device's GLES. This file's glfwGetProcAddress just forwards
 * to that global definition, falling back to EGL for plain EGL entry points.
 */
#include <jni.h>
#include <android/log.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <EGL/egl.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "SaturnGlfw", __VA_ARGS__)

/* ---------------------------------------------------------------- the window */

static ANativeWindow *window;
static EGLDisplay display;
static EGLSurface surface;
static EGLContext context;
static int hinted_width = 1280, hinted_height = 720;
/* 1 from the game's glfwCreateWindow until it is destroyed. The launcher's controls
 * use it to tell "the game has no window yet" apart from "a screen owns the mouse". */
static int window_ready;
static int should_close;
static void *window_user;

/* GLFW's own handles are opaque pointers; one static window is all a phone
 * shows, so the handle is the address of this. */
static int window_slot;
#define WINDOW ((void *) &window_slot)

typedef void (*glfw_cb)(void);
static glfw_cb cb_key, cb_char, cb_char_mods, cb_button, cb_cursor, cb_enter;
static glfw_cb cb_scroll, cb_drop, cb_close, cb_resize, cb_fbsize, cb_focus;
static glfw_cb cb_iconify, cb_maximize, cb_refresh, cb_pos, cb_scale;
static glfw_cb cb_monitor, cb_joystick, cb_error;

/* ------------------------------------------------------------- input queue */

enum { EV_KEY, EV_CHAR, EV_BUTTON, EV_CURSOR, EV_SCROLL, EV_ENTER };
typedef struct {
    int kind, a, b;
    double x, y;
} Event;
#define QUEUE 512
static Event queue[QUEUE];
static int q_head, q_tail;
static unsigned char keys[512], buttons[8];
static double cursor_x, cursor_y;

static void push(Event e) {
    int next = (q_head + 1) & (QUEUE - 1);
    if (next == q_tail) {
        return;                       /* a flooded queue drops, never blocks */
    }
    queue[q_head] = e;
    q_head = next;
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeSurface(JNIEnv *env,
        jclass cls, jobject surface) {
    ANativeWindow *next = surface == NULL
            ? NULL : ANativeWindow_fromSurface(env, surface);
    if (window != NULL) {
        ANativeWindow_release(window);
    }
    window = next;
    if (window != NULL) {
        hinted_width = ANativeWindow_getWidth(window);
        hinted_height = ANativeWindow_getHeight(window);
    }
    LOG("surface %p (%dx%d)", (void *) window, hinted_width, hinted_height);
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeKey(JNIEnv *env,
        jclass cls, int key, int scancode, int action, int mods) {
    if (key >= 0 && key < (int) sizeof keys) {
        keys[key] = (unsigned char) (action != 0);
    }
    push((Event) { EV_KEY, key, (action << 8) | mods, 0, 0 });
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeChar(JNIEnv *env,
        jclass cls, int codepoint) {
    push((Event) { EV_CHAR, codepoint, 0, 0, 0 });
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeButton(JNIEnv *env,
        jclass cls, int button, int action, int mods) {
    if (button >= 0 && button < (int) sizeof buttons) {
        buttons[button] = (unsigned char) (action != 0);
    }
    push((Event) { EV_BUTTON, button, (action << 8) | mods, cursor_x, cursor_y });
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeCursor(JNIEnv *env,
        jclass cls, double x, double y) {
    cursor_x = x;
    cursor_y = y;
    push((Event) { EV_CURSOR, 0, 0, x, y });
}

JNIEXPORT void JNICALL Java_dev_saturn_client_Jvm_nativeScroll(JNIEnv *env,
        jclass cls, double dx, double dy) {
    push((Event) { EV_SCROLL, 0, 0, dx, dy });
}

/* ------------------------------------------------------------------- glfw_* */

int glfwInit(void) {
    return 1;
}

void glfwTerminate(void) {
}

void glfwGetVersion(int *major, int *minor, int *rev) {
    if (major) *major = 3;
    if (minor) *minor = 3;
    if (rev) *rev = 3;
}

const char *glfwGetVersionString(void) {
    return "3.3.3 Saturn";
}

int glfwGetError(const char **description) {
    if (description) *description = "no error";
    return 0;
}

void *glfwSetErrorCallback(void *callback) {
    void *old = cb_error;
    cb_error = (glfw_cb) callback;
    return old;
}

void glfwInitHint(int hint, int value) {
}

static int hints[64];

void glfwWindowHint(int hint, int value) {
    if (hint >= 0 && hint < 64) {
        hints[hint] = value;
    }
}

void glfwWindowHintString(int hint, const char *value) {
}

void glfwDefaultWindowHints(void) {
    for (int i = 0; i < 64; i++) {
        hints[i] = 0;
    }
}

void glfwInitAllocator(void *allocator) {
}

int glfwGetPlatform(void) {
    return 0x00060005;   /* GLFW_PLATFORM_NULL: a phone has no desktop window system */
}

int glfwPlatformSupported(int platform) {
    return platform == 0x00060005;
}

static int egl_up(void) {
    if (display != EGL_NO_DISPLAY) {
        return 1;
    }
    display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if (display == EGL_NO_DISPLAY || !eglInitialize(display, NULL, NULL)) {
        LOG("no EGL display");
        return 0;
    }
    return 1;
}

void *glfwCreateWindow(int width, int height, const char *title,
        void *monitor, void *share) {
    if (window == NULL) {
        LOG("glfwCreateWindow with no surface handed down");
        return NULL;
    }
    if (!egl_up()) {
        return NULL;
    }
    // A phone hands down one fixed Surface. The size the game asks for is a desktop
    // notion - Minecraft defaults to 854x480 - and honouring it draws the game into a
    // corner of the screen. The Surface's own size is the window, so the framebuffer the
    // game renders is the whole screen.
    hinted_width = ANativeWindow_getWidth(window);
    hinted_height = ANativeWindow_getHeight(window);
    if (hinted_width <= 0 || hinted_height <= 0) {
        hinted_width = width > 0 ? width : 1280;
        hinted_height = height > 0 ? height : 720;
    }
    static const EGLint want[] = {
        EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
        EGL_DEPTH_SIZE, 24, EGL_STENCIL_SIZE, 8,
        EGL_NONE
    };
    EGLConfig config;
    EGLint count = 0;
    if (!eglChooseConfig(display, want, &config, 1, &count) || count < 1) {
        LOG("no EGL config");
        return NULL;
    }
    surface = eglCreateWindowSurface(display, config, window, NULL);
    if (surface == EGL_NO_SURFACE) {
        LOG("no EGL window surface: %#x", eglGetError());
        return NULL;
    }
    static const EGLint ctxattr[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE };
    context = eglCreateContext(display, config, EGL_NO_CONTEXT, ctxattr);
    if (context == EGL_NO_CONTEXT) {
        LOG("no EGL context: %#x", eglGetError());
        return NULL;
    }
    eglMakeCurrent(display, surface, surface, context);
    LOG("window %dx%d on EGL %s", hinted_width, hinted_height,
            eglQueryString(display, EGL_VERSION));
    window_ready = 1;
    return WINDOW;
}

void glfwDestroyWindow(void *w) {
    window_ready = 0;
    if (display != EGL_NO_DISPLAY) {
        eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
        if (surface != EGL_NO_SURFACE) eglDestroySurface(display, surface);
        if (context != EGL_NO_CONTEXT) eglDestroyContext(display, context);
        surface = EGL_NO_SURFACE;
        context = EGL_NO_CONTEXT;
    }
}

void glfwSetWindowShouldClose(void *w, int value) {
    should_close = value;
}

int glfwWindowShouldClose(void *w) {
    return should_close;
}

void glfwSetWindowTitle(void *w, const char *title) {
}

void glfwSetWindowIcon(void *w, int count, const void *images) {
}

void glfwGetWindowPos(void *w, int *x, int *y) {
    if (x) *x = 0;
    if (y) *y = 0;
}

void glfwSetWindowPos(void *w, int x, int y) {
}

void glfwGetWindowSize(void *w, int *width, int *height) {
    if (width) *width = hinted_width;
    if (height) *height = hinted_height;
}

void glfwSetWindowSize(void *w, int width, int height) {
}

void glfwSetWindowSizeLimits(void *w, int a, int b, int c, int d) {
}

void glfwSetWindowAspectRatio(void *w, int a, int b) {
}

void glfwGetFramebufferSize(void *w, int *width, int *height) {
    if (width) *width = hinted_width;
    if (height) *height = hinted_height;
}

void glfwGetWindowFrameSize(void *w, int *l, int *t, int *r, int *b) {
    if (l) *l = 0;
    if (t) *t = 0;
    if (r) *r = 0;
    if (b) *b = 0;
}

void glfwGetWindowContentScale(void *w, float *x, float *y) {
    if (x) *x = 1.0f;
    if (y) *y = 1.0f;
}

float glfwGetWindowOpacity(void *w) {
    return 1.0f;
}

void glfwSetWindowOpacity(void *w, float opacity) {
}

void glfwIconifyWindow(void *w) {
}

void glfwRestoreWindow(void *w) {
}

void glfwMaximizeWindow(void *w) {
}

void glfwShowWindow(void *w) {
}

void glfwHideWindow(void *w) {
}

void glfwRequestWindowAttention(void *w) {
}

void glfwFocusWindow(void *w) {
}

void *glfwGetWindowMonitor(void *w) {
    return NULL;
}

void glfwSetWindowMonitor(void *w, void *monitor, int x, int y, int width,
        int height, int refresh) {
}

int glfwGetWindowAttrib(void *w, int attrib) {
    switch (attrib) {
    case 0x00020001: return 1;        /* FOCUSED */
    case 0x00020002: return 0;        /* ICONIFIED */
    case 0x00020003: return 0;        /* RESIZABLE */
    case 0x00020004: return 1;        /* VISIBLE */
    case 0x00020005: return 0;        /* DECORATED */
    case 0x00020006: return 0;        /* AUTO_ICONIFY */
    case 0x00020007: return 0;        /* FLOATING */
    case 0x00020008: return 0;        /* MAXIMIZED */
    case 0x0002000B: return 1;        /* HOVERED: the surface is the whole screen */
    case 0x00022001: return 0x00030001;  /* CLIENT_API: desktop OpenGL */
    case 0x00022002: return 3;        /* CONTEXT_VERSION_MAJOR */
    case 0x00022003: return 2;        /* CONTEXT_VERSION_MINOR */
    case 0x00022004: return 0;        /* CONTEXT_REVISION */
    case 0x00022008: return 0x00032001;  /* OPENGL_PROFILE: core */
    default: return 0;
    }
}

void glfwSetWindowAttrib(void *w, int attrib, int value) {
}

void glfwSetWindowUserPointer(void *w, void *pointer) {
    window_user = pointer;
}

void *glfwGetWindowUserPointer(void *w) {
    return window_user;
}

static int greeted;

void glfwPollEvents(void) {
    // A desktop window reports focus and cursor-entry through callbacks, and the game
    // tracks "is this window active" from them - a reading of GLFW_FOCUSED is not the
    // same thing. The surface is always focused and the finger is always on it, so say so
    // once the game has registered its callbacks.
    if (!greeted && cb_focus) {
        greeted = 1;
        ((void (*)(void *, int)) cb_focus)(WINDOW, 1);
        if (cb_enter) ((void (*)(void *, int)) cb_enter)(WINDOW, 1);
        LOG("reported focus and cursor entry");
    }
    while (q_tail != q_head) {
        Event e = queue[q_tail];
        q_tail = (q_tail + 1) & (QUEUE - 1);
        switch (e.kind) {
        case EV_KEY:
            if (cb_key) ((void (*)(void *, int, int, int, int)) cb_key)(
                    WINDOW, e.a, e.a, e.b >> 8, e.b & 255);
            break;
        case EV_CHAR:
            if (cb_char) ((void (*)(void *, unsigned int)) cb_char)(WINDOW, e.a);
            if (cb_char_mods) ((void (*)(void *, unsigned int, int)) cb_char_mods)(
                    WINDOW, e.a, 0);
            break;
        case EV_BUTTON:
            if (cb_button) ((void (*)(void *, int, int, int)) cb_button)(
                    WINDOW, e.a, e.b >> 8, e.b & 255);
            break;
        case EV_CURSOR:
            if (cb_cursor) ((void (*)(void *, double, double)) cb_cursor)(
                    WINDOW, e.x, e.y);
            break;
        case EV_SCROLL:
            if (cb_scroll) ((void (*)(void *, double, double)) cb_scroll)(
                    WINDOW, e.x, e.y);
            break;
        }
    }
}

void glfwWaitEvents(void) {
    glfwPollEvents();
}

void glfwWaitEventsTimeout(double timeout) {
    glfwPollEvents();
}

void glfwPostEmptyEvent(void) {
}

void glfwSwapBuffers(void *w) {
    if (display != EGL_NO_DISPLAY) {
        eglSwapBuffers(display, surface);
    }
}

void glfwSwapInterval(int interval) {
}

void glfwMakeContextCurrent(void *w) {
    if (display != EGL_NO_DISPLAY) {
        eglMakeCurrent(display, surface, surface, context);
    }
}

void *glfwGetCurrentContext(void) {
    return context == EGL_NO_CONTEXT ? NULL : WINDOW;
}

int glfwExtensionSupported(const char *name) {
    return 0;
}

static void *resolve(const char *name);

void *glfwGetProcAddress(const char *name) {
    return resolve(name);
}

/* --------------------------------------------------------------- callbacks */

#define SETTER(fn, slot) \
    void *fn(void *w, void *callback) { void *old = slot; slot = (glfw_cb) callback; return old; }
SETTER(glfwSetWindowRefreshCallback, cb_refresh)
SETTER(glfwSetWindowFocusCallback, cb_focus)
SETTER(glfwSetWindowIconifyCallback, cb_iconify)
SETTER(glfwSetWindowMaximizeCallback, cb_maximize)
SETTER(glfwSetFramebufferSizeCallback, cb_fbsize)
SETTER(glfwSetWindowContentScaleCallback, cb_scale)
SETTER(glfwSetWindowCloseCallback, cb_close)
SETTER(glfwSetWindowPosCallback, cb_pos)
SETTER(glfwSetKeyCallback, cb_key)
SETTER(glfwSetCharCallback, cb_char)
SETTER(glfwSetCharModsCallback, cb_char_mods)
SETTER(glfwSetMouseButtonCallback, cb_button)
SETTER(glfwSetCursorPosCallback, cb_cursor)
SETTER(glfwSetCursorEnterCallback, cb_enter)
SETTER(glfwSetScrollCallback, cb_scroll)
SETTER(glfwSetDropCallback, cb_drop)
SETTER(glfwSetMonitorCallback, cb_monitor)
SETTER(glfwSetJoystickCallback, cb_joystick)

/* Minecraft never asks GLFW how big the window is: it starts from the 854x480 it
 * requested and only ever learns the real size from this event. A desktop window
 * manager sends one; a Surface has its size from the start, so the answer is given
 * at registration. Without it the game scales touch positions against 854x480 while
 * drawing at the Surface's size. */
void *glfwSetWindowSizeCallback(void *w, void *callback) {
    void *old = cb_resize;
    cb_resize = (glfw_cb) callback;
    if (cb_resize) {
        ((void (*)(void *, int, int)) cb_resize)(WINDOW, hinted_width, hinted_height);
    }
    return old;
}

/* ------------------------------------------------------------------- input */

/* GLFW_CURSOR's value and the values the game sets it to; remembered because the
 * launcher's on-screen controls appear only while the game holds the pointer. */
#define GLFW_CURSOR 0x00033001
#define GLFW_CURSOR_DISABLED 0x00034003
static int cursor_mode = 0x00034001;

int glfwGetInputMode(void *w, int mode) {
    return mode == GLFW_CURSOR ? cursor_mode : 0;
}

void glfwSetInputMode(void *w, int mode, int value) {
    if (mode == GLFW_CURSOR) {
        cursor_mode = value;
    }
}

JNIEXPORT jint JNICALL Java_dev_saturn_client_Jvm_nativeCursorMode(JNIEnv *env,
        jclass cls) {
    if (!window_ready) {
        return -1;                    /* the game has no window to put controls over yet */
    }
    return cursor_mode == GLFW_CURSOR_DISABLED ? 1 : 0;
}

int glfwGetKey(void *w, int key) {
    return key >= 0 && key < (int) sizeof keys ? keys[key] : 0;
}

int glfwGetMouseButton(void *w, int button) {
    return button >= 0 && button < (int) sizeof buttons ? buttons[button] : 0;
}

void glfwGetCursorPos(void *w, double *x, double *y) {
    if (x) *x = cursor_x;
    if (y) *y = cursor_y;
}

void glfwSetCursorPos(void *w, double x, double y) {
    cursor_x = x;
    cursor_y = y;
}

void *glfwCreateCursor(const void *image, int x, int y) {
    return NULL;
}

void *glfwCreateStandardCursor(int shape) {
    return NULL;
}

void glfwDestroyCursor(void *cursor) {
}

void glfwSetCursor(void *w, void *cursor) {
}

int glfwRawMouseMotionSupported(void) {
    return 0;
}

const char *glfwGetKeyName(int key, int scancode) {
    return NULL;
}

int glfwGetKeyScancode(int key) {
    return key;
}

/* ---------------------------------------------------------------- monitors */

static struct {
    int width, height, red, green, blue, refresh;
} mode = { 1280, 720, 8, 8, 8, 60 };
static int monitor_slot;
static void *monitors[1];
#define MONITOR ((void *) &monitor_slot)

void **glfwGetMonitors(int *count) {
    monitors[0] = MONITOR;
    if (count) *count = 1;
    return monitors;
}

void *glfwGetPrimaryMonitor(void) {
    return MONITOR;
}

void glfwGetMonitorPos(void *m, int *x, int *y) {
    if (x) *x = 0;
    if (y) *y = 0;
}

void glfwGetMonitorWorkarea(void *m, int *x, int *y, int *w, int *h) {
    if (x) *x = 0;
    if (y) *y = 0;
    if (w) *w = hinted_width;
    if (h) *h = hinted_height;
}

void glfwGetMonitorPhysicalSize(void *m, int *w, int *h) {
    if (w) *w = 160;
    if (h) *h = 90;
}

void glfwGetMonitorContentScale(void *m, float *x, float *y) {
    if (x) *x = 1.0f;
    if (y) *y = 1.0f;
}

const char *glfwGetMonitorName(void *m) {
    return "Saturn display";
}

void glfwSetMonitorUserPointer(void *m, void *pointer) {
}

void *glfwGetMonitorUserPointer(void *m) {
    return NULL;
}

const void *glfwGetVideoModes(void *m, int *count) {
    mode.width = hinted_width;
    mode.height = hinted_height;
    if (count) *count = 1;
    return &mode;
}

const void *glfwGetVideoMode(void *m) {
    mode.width = hinted_width;
    mode.height = hinted_height;
    return &mode;
}

void glfwSetGamma(void *m, float gamma) {
}

const void *glfwGetGammaRamp(void *m) {
    return NULL;
}

void glfwSetGammaRamp(void *m, const void *ramp) {
}

/* ------------------------------------------------------- clipboard and time */

static char clipboard[4096];

void glfwSetClipboardString(void *w, const char *text) {
    snprintf(clipboard, sizeof clipboard, "%s", text == NULL ? "" : text);
}

const char *glfwGetClipboardString(void *w) {
    return clipboard;
}

double glfwGetTime(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return now.tv_sec + now.tv_nsec / 1e9;
}

void glfwSetTime(double time) {
}

unsigned long long glfwGetTimerValue(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (unsigned long long) now.tv_sec * 1000000000ull + now.tv_nsec;
}

unsigned long long glfwGetTimerFrequency(void) {
    return 1000000000ull;
}

/* ------------------------------------------------- joysticks and vulkan: no */

int glfwJoystickPresent(int which) {
    return 0;
}

const float *glfwGetJoystickAxes(int which, int *count) {
    if (count) *count = 0;
    return NULL;
}

const unsigned char *glfwGetJoystickButtons(int which, int *count) {
    if (count) *count = 0;
    return NULL;
}

const unsigned char *glfwGetJoystickHats(int which, int *count) {
    if (count) *count = 0;
    return NULL;
}

const char *glfwGetJoystickName(int which) {
    return NULL;
}

const char *glfwGetJoystickGUID(int which) {
    return NULL;
}

void glfwSetJoystickUserPointer(int which, void *pointer) {
}

void *glfwGetJoystickUserPointer(int which) {
    return NULL;
}

int glfwJoystickIsGamepad(int which) {
    return 0;
}

int glfwUpdateGamepadMappings(const char *text) {
    return 0;
}

const char *glfwGetGamepadName(int which) {
    return NULL;
}

int glfwGetGamepadState(int which, void *state) {
    return 0;
}

int glfwVulkanSupported(void) {
    return 0;
}

const char **glfwGetRequiredInstanceExtensions(unsigned int *count) {
    if (count) *count = 0;
    return NULL;
}

void *glfwGetInstanceProcAddress(void *instance, const char *name) {
    return NULL;
}

int glfwGetPhysicalDevicePresentationSupport(void *instance, void *device,
        int queue) {
    return 0;
}

int glfwCreateWindowSurface(void *instance, void *w, const void *allocator,
        void *out) {
    return -1;
}

void glfwSetThreadLocalStorage(unsigned long long slot, void *value) {
}

void *glfwGetThreadLocalStorage(unsigned long long slot) {
    return NULL;
}

/* --------------------------------------------------------------- GL procs */

/*
 * This file answers GLFW only. GL itself comes from a separate renderer
 * (MobileGlues) that the launcher loads into the linker's global group before the
 * game starts; it exports the whole GL surface plus its own eglGetProcAddress and
 * translates desktop GL to the device's GLES. So asking for a proc forwards to the
 * global definition when there is one, and falls back to EGL for plain EGL entry
 * points when there is not.
 */
static void *(*real_eglGetProcAddress)(const char *);

static void *resolve(const char *name) {
    void *proc = dlsym(RTLD_DEFAULT, name);
    if (proc != NULL) {
        return proc;
    }
    if (real_eglGetProcAddress == NULL) {
        void *egl = dlopen("libEGL.so", RTLD_NOW | RTLD_LOCAL);
        real_eglGetProcAddress = egl == NULL ? NULL
                : (void *(*)(const char *)) dlsym(egl, "eglGetProcAddress");
    }
    return real_eglGetProcAddress == NULL ? NULL : real_eglGetProcAddress(name);
}
