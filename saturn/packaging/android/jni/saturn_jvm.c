// Start a second Java virtual machine inside this process and run the game in it.
//
// A Minecraft window needs an Android Surface, and a Surface belongs to the process that
// owns the screen. Starting the game as a child process - which is what a launcher can do
// with nothing but a command line - gives it a JVM and nothing to draw into: SDL and EGL
// both ask the process for its native window and get none. So the runtime is loaded here
// instead, the same way the launchers that show Java on a phone do it: open libjvm.so,
// ask it for a VM, and call the game's main through it.
//
// Two things are deliberately not done. The library is opened with RTLD_LOCAL, because ART
// already exports the same JNI symbols in this process and a global load would let the two
// resolve into each other. And the game's own thread is not waited on: `main` returns when
// the game is out of its start-up, not when the window closes, and the VM is left alone
// after that so the game's threads keep running until it quits itself.

#include <jni.h>
#include <dlfcn.h>
#include <dirent.h>
#include <android/log.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <unistd.h>
#include <pthread.h>

#define TAG "SaturnJava"

typedef jint (*create_vm)(JavaVM **, void **, void *);

// The VM's own stderr does not reach logcat in this process, so ExceptionDescribe is
// invisible. Pull the pending exception's toString into the log instead, which names the
// real cause (a class the loader cannot see, a library it cannot open) rather than a code.
static void say_exception(JNIEnv *e, const char *where) {
    jthrowable fault = (*e)->ExceptionOccurred(e);
    if (fault == NULL) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "%s: no exception object", where);
        return;
    }
    (*e)->ExceptionClear(e);
    jclass cls = (*e)->GetObjectClass(e, fault);
    jmethodID to_string = (*e)->GetMethodID(e, cls, "toString", "()Ljava/lang/String;");
    jstring text = to_string == NULL ? NULL
            : (jstring) (*e)->CallObjectMethod(e, fault, to_string);
    if (text != NULL) {
        const char *utf = (*e)->GetStringUTFChars(e, text, NULL);
        if (utf != NULL) {
            __android_log_print(ANDROID_LOG_ERROR, TAG, "%s: %s", where, utf);
            (*e)->ReleaseStringUTFChars(e, text, utf);
        }
        (*e)->DeleteLocalRef(e, text);
    }
    (*e)->DeleteLocalRef(e, cls);
    (*e)->DeleteLocalRef(e, fault);
}

// Load the runtime so its libraries can find each other.
//
// This native method lives in the classloader namespace ART made for the APK, which only
// searches the APK's lib dir - not the runtime's. The JRE's libraries lean on each other and
// on libjvm.so itself (libnet needs libjvm, libnio needs libjava), so libjvm is opened first
// and the rest are then opened by absolute path into this namespace: once a library is
// loaded its soname is registered, and the next one that needs it finds it already here.
// Directory order is not dependency order, hence a few passes. libjvm.so stays local so its
// JNI symbols never leak into the ART symbols already exported in this process; a loaded
// library still satisfies another's DT_NEEDED by soname even when local.
static void preload_dir(const char *dir) {
    DIR *d = opendir(dir);
    if (d == NULL) {
        return;
    }
    for (int pass = 0; pass < 3; pass++) {
        rewinddir(d);
        struct dirent *entry;
        while ((entry = readdir(d)) != NULL) {
            const char *name = entry->d_name;
            size_t len = strlen(name);
            if (len < 4 || strcmp(name + len - 3, ".so") != 0
                    || strcmp(name, "libjvm.so") == 0) {
                continue;
            }
            char path[1024];
            snprintf(path, sizeof(path), "%s/%s", dir, name);
            void *handle = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
            if (strcmp(name, "libnet.so") == 0 || strcmp(name, "libnio.so") == 0) {
                __android_log_print(ANDROID_LOG_INFO, TAG, "preload %s: %s", name,
                        handle != NULL ? "ok" : dlerror());
            }
        }
    }
    closedir(d);
}

static void *open_runtime(const char *path, const char *folder) {
    void *jvm = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (jvm == NULL) {
        return NULL;
    }
    char dir[1024];
    snprintf(dir, sizeof(dir), "%s/lib", folder);
    preload_dir(dir);
    return jvm;
}

// The window shim answers GLFW only; it is loaded into the linker's global group so the
// game's LWJGL finds its glfw* names. GL itself comes from MobileGlues, loaded global in
// start() below. Loaded by absolute path because it lives in the APK's lib dir.
JNIEXPORT void JNICALL
Java_dev_saturn_client_Jvm_loadWindow(JNIEnv *env, jclass self, jstring path) {
    (void) self;
    const char *utf = (*env)->GetStringUTFChars(env, path, NULL);
    if (utf == NULL) {
        return;
    }
    void *handle = dlopen(utf, RTLD_NOW | RTLD_GLOBAL);
    __android_log_print(ANDROID_LOG_INFO, TAG, "window shim %s: %s", utf,
            handle == NULL ? dlerror() : "global");
    (*env)->ReleaseStringUTFChars(env, path, utf);
}

// The game's own words, and the launcher's.
//
// A JVM started this way writes everything - LWJGL's "failed to locate library" lines,
// Minecraft's bootstrap log, log4j's console appender - to file descriptors 1 and 2, which
// an Android app process points at /dev/null. Turning them into a pipe drained into logcat
// is the difference between a crash with no reason and a line that names the file or symbol
// the game wanted. The thread lives as long as the process; it blocks on read, so it costs
// nothing while the game is quiet.
static void *drain_output(void *arg) {
    int fd = (int) (intptr_t) arg;
    char line[1200];
    size_t used = 0;
    for (;;) {
        char buffer[512];
        ssize_t got = read(fd, buffer, sizeof(buffer));
        if (got <= 0) {
            break;
        }
        for (ssize_t i = 0; i < got; i++) {
            if (buffer[i] == '\n' || used == sizeof(line) - 1) {
                line[used] = 0;
                __android_log_print(ANDROID_LOG_INFO, "SaturnGame", "%s", line);
                used = 0;
            } else {
                line[used++] = buffer[i];
            }
        }
    }
    return NULL;
}

static void capture_output(void) {
    int pipefd[2];
    if (pipe(pipefd) != 0) {
        return;
    }
    dup2(pipefd[1], 1);
    dup2(pipefd[1], 2);
    close(pipefd[1]);
    pthread_t thread;
    if (pthread_create(&thread, NULL, drain_output, (void *) (intptr_t) pipefd[0]) == 0) {
        pthread_detach(thread);
    }
}

JNIEXPORT jint JNICALL
Java_dev_saturn_client_Jvm_start(JNIEnv *env, jclass self, jstring home,
        jobjectArray options, jstring main_class, jobjectArray args) {
    (void) self;
    const char *folder = (*env)->GetStringUTFChars(env, home, NULL);
    if (folder == NULL) {
        return 1;
    }
    capture_output();
    char path[512];
    snprintf(path, sizeof(path), "%s/lib/server/libjvm.so", folder);

    void *library = open_runtime(path, folder);
    (*env)->ReleaseStringUTFChars(env, home, folder);
    if (library == NULL) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "no runtime at %s: %s", path,
                dlerror());
        return 2;
    }
    create_vm make = (create_vm) dlsym(library, "JNI_CreateJavaVM");
    if (make == NULL) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "that runtime has no JNI_CreateJavaVM");
        return 3;
    }

    int count = (*env)->GetArrayLength(env, options);
    JavaVMOption *vm_options = calloc((size_t) (count > 0 ? count : 1),
            sizeof(JavaVMOption));
    for (int i = 0; i < count; i++) {
        jstring text = (*env)->GetObjectArrayElement(env, options, i);
        const char *utf = (*env)->GetStringUTFChars(env, text, NULL);
        if (utf != NULL) {
            vm_options[i].optionString = strdup(utf);
            if (strncmp(utf, "-Djava.class.path=", 18) == 0) {
                // The one option worth counting: a classpath that arrives short is the
                // whole explanation for a main class that cannot be found.
                __android_log_print(ANDROID_LOG_INFO, TAG, "classpath is %d characters",
                        (int) strlen(utf));
            } else if (strncmp(utf, "-Dorg.lwjgl.librarypath=", 24) == 0) {
                // The GL renderer lives beside the glue, in the folder this option names.
                // It is opened into the global group before the VM is created so that when
                // the game's LWJGL loads, its undefined gl* and eglGetProcAddress bind to
                // MobileGlues (desktop GL on GLES) rather than to the device's plain GLES.
                // It is self-contained - it dlopens EGL/GLES itself - so it needs nothing
                // staged ahead of it.
                char gl[1024];
                snprintf(gl, sizeof(gl), "%s/libmobileglues.so", utf + 24);
                void *renderer = dlopen(gl, RTLD_NOW | RTLD_GLOBAL);
                __android_log_print(ANDROID_LOG_INFO, TAG, "GL renderer %s: %s", gl,
                        renderer == NULL ? dlerror() : "global");
            }
            (*env)->ReleaseStringUTFChars(env, text, utf);
        }
        (*env)->DeleteLocalRef(env, text);
    }

    JavaVMInitArgs init;
    memset(&init, 0, sizeof(init));
    init.version = JNI_VERSION_1_6;   // the NDK header has no 1_8; the runtime answers with its own
    init.nOptions = count;
    init.options = vm_options;
    init.ignoreUnrecognized = JNI_TRUE;

    JavaVM *vm = NULL;
    JNIEnv *game = NULL;
    jint created = make(&vm, (void **) &game, &init);
    for (int i = 0; i < count; i++) {
        free((void *) vm_options[i].optionString);
    }
    free(vm_options);
    if (created != JNI_OK || vm == NULL) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "the runtime did not start: %d",
                created);
        return 4;
    }
    __android_log_print(ANDROID_LOG_INFO, TAG, "runtime started in this process");

    const char *name = (*env)->GetStringUTFChars(env, main_class, NULL);
    if (name == NULL) {
        return 5;
    }
    char dotted[256];
    snprintf(dotted, sizeof(dotted), "%s", name);
    for (char *at = dotted; *at; at++) {
        if (*at == '.') {
            *at = '/';
        }
    }
    // FindClass here would resolve against ART's loader - the class that owns this
    // native method - and never see the game's classpath. Ask the new VM for its own
    // system loader and load through that instead.
    jclass loader_class = (*game)->FindClass(game, "java/lang/ClassLoader");
    jmethodID system_loader = loader_class == NULL ? NULL
            : (*game)->GetStaticMethodID(game, loader_class, "getSystemClassLoader",
                    "()Ljava/lang/ClassLoader;");
    jobject loader = system_loader == NULL ? NULL
            : (*game)->CallStaticObjectMethod(game, loader_class, system_loader);
    jmethodID load_class = loader == NULL ? NULL
            : (*game)->GetMethodID(game, loader_class, "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;");
    jstring wanted = (*game)->NewStringUTF(game, name);
    jclass main = load_class == NULL ? NULL
            : (jclass) (*game)->CallObjectMethod(game, loader, load_class, wanted);
    (*game)->DeleteLocalRef(game, wanted);
    (*env)->ReleaseStringUTFChars(env, main_class, name);
    if (main == NULL || (*game)->ExceptionCheck(game)) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "no main class %s, %d options",
                dotted, init.nOptions);
        say_exception(game, "loadClass");
        return 6;
    }
    jmethodID entry = (*game)->GetStaticMethodID(game, main, "main",
            "([Ljava/lang/String;)V");
    if (entry == NULL || (*game)->ExceptionCheck(game)) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "%s has no main(String[])", dotted);
        say_exception(game, "main method");
        return 7;
    }
    // The argument array came from ART's heap. A jobject means nothing to this VM - it is
    // a reference into a different runtime's object layout - and passing it straight across
    // is how a call lands on a garbage klass and dies in compressed-oop decoding. Copy each
    // string out through ART's env and build the array again through this VM's own env.
    int argc = args == NULL ? 0 : (*env)->GetArrayLength(env, args);
    jclass string_class = (*game)->FindClass(game, "java/lang/String");
    jobjectArray game_args = (*game)->NewObjectArray(game, argc, string_class, NULL);
    for (int i = 0; i < argc; i++) {
        jstring from = (*env)->GetObjectArrayElement(env, args, i);
        const char *utf = from == NULL ? NULL : (*env)->GetStringUTFChars(env, from, NULL);
        if (utf != NULL) {
            jstring copy = (*game)->NewStringUTF(game, utf);
            (*game)->SetObjectArrayElement(game, game_args, i, copy);
            (*game)->DeleteLocalRef(game, copy);
            (*env)->ReleaseStringUTFChars(env, from, utf);
        }
        if (from != NULL) {
            (*env)->DeleteLocalRef(env, from);
        }
    }
    if (string_class != NULL) {
        (*game)->DeleteLocalRef(game, string_class);
    }
    (*game)->CallStaticVoidMethod(game, main, entry, game_args);
    if (game_args != NULL) {
        (*game)->DeleteLocalRef(game, game_args);
    }
    if ((*game)->ExceptionCheck(game)) {
        __android_log_print(ANDROID_LOG_ERROR, TAG, "the game threw on the way in");
        say_exception(game, "main threw");
        return 8;
    }
    __android_log_print(ANDROID_LOG_INFO, TAG, "the game is running in this process");
    return 0;
}
