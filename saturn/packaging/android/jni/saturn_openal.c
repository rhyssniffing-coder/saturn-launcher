/*
 * OpenAL, answered for a phone that is not going to play sound.
 *
 * Minecraft's sound engine asks the platform for an OpenAL device before it does
 * anything else, and Android has no OpenAL: the game's own library list points LWJGL
 * at `libopenal.so`, which exists on a desktop and not here. The failure is fatal
 * only because it is a class-initialization Error - the game does catch an ordinary
 * Exception from audio start-up and prints `Error starting SoundSystem. Turning off
 * sounds & music`, but it reaches for AL entry points while it is still deciding, and
 * an address that resolves to zero is a crash rather than an Exception.
 *
 * So this file is a complete OpenAL that makes no noise: opening succeeds, a context
 * and source/buffer ids are handed back, every state change is accepted and forgotten,
 * and every query reports silence. The game builds its sound engine, finds nothing to
 * complain about, and draws the world with no audio. Nothing here touches a device.
 */
#include <stddef.h>

typedef char ALboolean;
typedef char ALchar;
typedef signed char ALbyte;
typedef unsigned char ALubyte;
typedef short ALshort;
typedef unsigned short ALushort;
typedef int ALint;
typedef unsigned int ALuint;
typedef int ALsizei;
typedef int ALenum;
typedef float ALfloat;
typedef double ALdouble;
typedef void ALvoid;

typedef char ALCboolean;
typedef char ALCchar;
typedef int ALCint;
typedef int ALCenum;
typedef int ALCsizei;
typedef int ALCssize;

typedef struct ALCdevice ALCdevice;
typedef struct ALCcontext ALCcontext;

struct ALCdevice {
    int placeholder;
};
struct ALCcontext {
    int placeholder;
};

static struct ALCdevice fake_device;
static struct ALCcontext fake_context;

static const char DEVICE_NAME[] = "OpenAL Soft";
static const char DEVICE_LIST[] = "OpenAL Soft\0";   /* double-NUL terminated */
static const char EMPTY[] = "";
static const char VERSION[] = "1.1";
static const char VENDOR[] = "Saturn";

static ALuint next_id = 1;

/* --------------------------------------------------------------- ALC 1.0 */

ALCboolean alcIsExtensionPresent(ALCdevice *device, const ALCchar *name) {
    (void) device;
    (void) name;
    return 0;   /* ALC_FALSE: nothing optional is advertised */
}

const ALCchar *alcGetString(ALCdevice *device, ALCenum param) {
    if (device == NULL) {
        /* Device enumeration: a single name, then the empty string. */
        return param == 0x1006 ? EMPTY : DEVICE_LIST;   /* ALC_EXTENSIONS */
    }
    return param == 0x1006 ? EMPTY : DEVICE_NAME;        /* ALC_EXTENSIONS */
}

ALCdevice *alcOpenDevice(const ALCchar *name) {
    (void) name;
    return &fake_device;
}

ALCboolean alcCloseDevice(ALCdevice *device) {
    (void) device;
    return 1;   /* ALC_TRUE */
}

ALCenum alcGetError(ALCdevice *device) {
    (void) device;
    return 0;   /* ALC_NO_ERROR */
}

void *alcGetProcAddress(ALCdevice *device, const ALCchar *name) {
    (void) device;
    (void) name;
    return NULL;   /* no extensions, so nothing to look up */
}

ALCenum alcGetEnumValue(ALCdevice *device, const ALCchar *name) {
    (void) device;
    (void) name;
    return 0;
}

void alcGetIntegerv(ALCdevice *device, ALCenum param, ALCsizei size, ALCint *values) {
    (void) device;
    for (ALCsizei i = 0; i < size; i++) {
        values[i] = 0;
    }
    if (size > 0) {
        if (param == 0x1000) {         /* ALC_MAJOR_VERSION */
            values[0] = 1;
        } else if (param == 0x1001) {  /* ALC_MINOR_VERSION */
            values[0] = 1;
        }
    }
}

ALCcontext *alcCreateContext(ALCdevice *device, const ALCint *attribs) {
    (void) device;
    (void) attribs;
    return &fake_context;
}

ALCboolean alcMakeContextCurrent(ALCcontext *context) {
    (void) context;
    return 1;   /* ALC_TRUE */
}

void alcProcessContext(ALCcontext *context) {
    (void) context;
}

void alcSuspendContext(ALCcontext *context) {
    (void) context;
}

void alcDestroyContext(ALCcontext *context) {
    (void) context;
}

ALCcontext *alcGetCurrentContext(void) {
    return &fake_context;
}

ALCdevice *alcGetContextsDevice(ALCcontext *context) {
    (void) context;
    return &fake_device;
}

/* --------------------------------------------------------------- ALC 1.1 */

ALCdevice *alcCaptureOpenDevice(const ALCchar *name, unsigned int rate, ALCenum format,
        ALCsizei samples) {
    (void) name;
    (void) rate;
    (void) format;
    (void) samples;
    return &fake_device;
}

ALCboolean alcCaptureCloseDevice(ALCdevice *device) {
    (void) device;
    return 1;
}

void alcCaptureStart(ALCdevice *device) {
    (void) device;
}

void alcCaptureStop(ALCdevice *device) {
    (void) device;
}

void alcCaptureSamples(ALCdevice *device, void *buffer, ALCsizei samples) {
    (void) device;
    (void) buffer;
    (void) samples;
}

/* ---------------------------------------------------------------- AL state */

void alEnable(ALenum capability) {
    (void) capability;
}

void alDisable(ALenum capability) {
    (void) capability;
}

ALboolean alIsEnabled(ALenum capability) {
    (void) capability;
    return 0;
}

void alGetBooleanv(ALenum param, ALboolean *data) {
    (void) param;
    if (data != NULL) {
        data[0] = 0;
    }
}

void alGetIntegerv(ALenum param, ALint *data) {
    (void) param;
    if (data != NULL) {
        data[0] = 0;
    }
}

void alGetFloatv(ALenum param, ALfloat *data) {
    (void) param;
    if (data != NULL) {
        data[0] = 0.0f;
    }
}

void alGetDoublev(ALenum param, ALdouble *data) {
    (void) param;
    if (data != NULL) {
        data[0] = 0.0;
    }
}

ALboolean alGetBoolean(ALenum param) {
    (void) param;
    return 0;
}

ALint alGetInteger(ALenum param) {
    (void) param;
    return 0;
}

ALfloat alGetFloat(ALenum param) {
    (void) param;
    return 0.0f;
}

ALdouble alGetDouble(ALenum param) {
    (void) param;
    return 0.0;
}

ALenum alGetError(void) {
    return 0;   /* AL_NO_ERROR */
}

ALboolean alIsExtensionPresent(const ALchar *extname) {
    (void) extname;
    return 0;
}

void *alGetProcAddress(const ALchar *fname) {
    (void) fname;
    return NULL;
}

ALenum alGetEnumValue(const ALchar *ename) {
    (void) ename;
    return 0;
}

const ALchar *alGetString(ALenum param) {
    switch (param) {
        case 0xB001: return VENDOR;    /* AL_VENDOR */
        case 0xB002: return VERSION;   /* AL_VERSION */
        case 0xB003: return VENDOR;    /* AL_RENDERER */
        default: return EMPTY;         /* AL_EXTENSIONS and everything else */
    }
}

/* --------------------------------------------------------------- listener */

void alListenerf(ALenum param, ALfloat value) {
    (void) param;
    (void) value;
}

void alListener3f(ALenum param, ALfloat value1, ALfloat value2, ALfloat value3) {
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alListenerfv(ALenum param, const ALfloat *values) {
    (void) param;
    (void) values;
}

void alListeneri(ALenum param, ALint value) {
    (void) param;
    (void) value;
}

void alListener3i(ALenum param, ALint value1, ALint value2, ALint value3) {
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alListeneriv(ALenum param, const ALint *values) {
    (void) param;
    (void) values;
}

void alGetListenerf(ALenum param, ALfloat *value) {
    (void) param;
    if (value != NULL) {
        value[0] = 0.0f;
    }
}

void alGetListener3f(ALenum param, ALfloat *value1, ALfloat *value2, ALfloat *value3) {
    (void) param;
    if (value1 != NULL) *value1 = 0.0f;
    if (value2 != NULL) *value2 = 0.0f;
    if (value3 != NULL) *value3 = 0.0f;
}

void alGetListenerfv(ALenum param, ALfloat *values) {
    (void) param;
    if (values != NULL) {
        values[0] = 0.0f;
    }
}

void alGetListeneri(ALenum param, ALint *value) {
    (void) param;
    if (value != NULL) {
        value[0] = 0;
    }
}

void alGetListener3i(ALenum param, ALint *value1, ALint *value2, ALint *value3) {
    (void) param;
    if (value1 != NULL) *value1 = 0;
    if (value2 != NULL) *value2 = 0;
    if (value3 != NULL) *value3 = 0;
}

void alGetListeneriv(ALenum param, ALint *values) {
    (void) param;
    if (values != NULL) {
        values[0] = 0;
    }
}

/* ---------------------------------------------------------------- sources */

static void fill_ids(ALsizei n, ALuint *ids) {
    for (ALsizei i = 0; i < n; i++) {
        ids[i] = next_id++;
    }
}

void alGenSources(ALsizei n, ALuint *sources) {
    fill_ids(n, sources);
}

void alDeleteSources(ALsizei n, const ALuint *sources) {
    (void) n;
    (void) sources;
}

ALboolean alIsSource(ALuint source) {
    (void) source;
    return 1;
}

void alSourcef(ALuint source, ALenum param, ALfloat value) {
    (void) source;
    (void) param;
    (void) value;
}

void alSource3f(ALuint source, ALenum param, ALfloat value1, ALfloat value2, ALfloat value3) {
    (void) source;
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alSourcefv(ALuint source, ALenum param, const ALfloat *values) {
    (void) source;
    (void) param;
    (void) values;
}

void alSourcei(ALuint source, ALenum param, ALint value) {
    (void) source;
    (void) param;
    (void) value;
}

void alSource3i(ALuint source, ALenum param, ALint value1, ALint value2, ALint value3) {
    (void) source;
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alSourceiv(ALuint source, ALenum param, const ALint *values) {
    (void) source;
    (void) param;
    (void) values;
}

void alGetSourcef(ALuint source, ALenum param, ALfloat *value) {
    (void) source;
    (void) param;
    if (value != NULL) {
        value[0] = 0.0f;
    }
}

void alGetSource3f(ALuint source, ALenum param, ALfloat *value1, ALfloat *value2,
        ALfloat *value3) {
    (void) source;
    (void) param;
    if (value1 != NULL) *value1 = 0.0f;
    if (value2 != NULL) *value2 = 0.0f;
    if (value3 != NULL) *value3 = 0.0f;
}

void alGetSourcefv(ALuint source, ALenum param, ALfloat *values) {
    (void) source;
    (void) param;
    if (values != NULL) {
        values[0] = 0.0f;
    }
}

void alGetSourcei(ALuint source, ALenum param, ALint *value) {
    (void) source;
    (void) param;
    if (value != NULL) {
        value[0] = 0;
    }
}

void alGetSource3i(ALuint source, ALenum param, ALint *value1, ALint *value2, ALint *value3) {
    (void) source;
    (void) param;
    if (value1 != NULL) *value1 = 0;
    if (value2 != NULL) *value2 = 0;
    if (value3 != NULL) *value3 = 0;
}

void alGetSourceiv(ALuint source, ALenum param, ALint *values) {
    (void) source;
    (void) param;
    if (values != NULL) {
        values[0] = 0;
    }
}

void alSourcePlay(ALuint source) {
    (void) source;
}

void alSourceStop(ALuint source) {
    (void) source;
}

void alSourceRewind(ALuint source) {
    (void) source;
}

void alSourcePause(ALuint source) {
    (void) source;
}

void alSourcePlayv(ALsizei n, const ALuint *sources) {
    (void) n;
    (void) sources;
}

void alSourceStopv(ALsizei n, const ALuint *sources) {
    (void) n;
    (void) sources;
}

void alSourceRewindv(ALsizei n, const ALuint *sources) {
    (void) n;
    (void) sources;
}

void alSourcePausev(ALsizei n, const ALuint *sources) {
    (void) n;
    (void) sources;
}

void alSourceQueueBuffers(ALuint source, ALsizei nb, const ALuint *buffers) {
    (void) source;
    (void) nb;
    (void) buffers;
}

void alSourceUnqueueBuffers(ALuint source, ALsizei nb, ALuint *buffers) {
    (void) source;
    (void) nb;
    (void) buffers;
}

/* ---------------------------------------------------------------- buffers */

void alGenBuffers(ALsizei n, ALuint *buffers) {
    fill_ids(n, buffers);
}

void alDeleteBuffers(ALsizei n, const ALuint *buffers) {
    (void) n;
    (void) buffers;
}

ALboolean alIsBuffer(ALuint buffer) {
    (void) buffer;
    return 1;
}

void alBufferData(ALuint buffer, ALenum format, const ALvoid *data, ALsizei size,
        ALsizei freq) {
    (void) buffer;
    (void) format;
    (void) data;
    (void) size;
    (void) freq;
}

void alBufferf(ALuint buffer, ALenum param, ALfloat value) {
    (void) buffer;
    (void) param;
    (void) value;
}

void alBuffer3f(ALuint buffer, ALenum param, ALfloat value1, ALfloat value2, ALfloat value3) {
    (void) buffer;
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alBufferfv(ALuint buffer, ALenum param, const ALfloat *values) {
    (void) buffer;
    (void) param;
    (void) values;
}

void alBufferi(ALuint buffer, ALenum param, ALint value) {
    (void) buffer;
    (void) param;
    (void) value;
}

void alBuffer3i(ALuint buffer, ALenum param, ALint value1, ALint value2, ALint value3) {
    (void) buffer;
    (void) param;
    (void) value1;
    (void) value2;
    (void) value3;
}

void alBufferiv(ALuint buffer, ALenum param, const ALint *values) {
    (void) buffer;
    (void) param;
    (void) values;
}

void alGetBufferf(ALuint buffer, ALenum param, ALfloat *value) {
    (void) buffer;
    (void) param;
    if (value != NULL) {
        value[0] = 0.0f;
    }
}

void alGetBuffer3f(ALuint buffer, ALenum param, ALfloat *value1, ALfloat *value2,
        ALfloat *value3) {
    (void) buffer;
    (void) param;
    if (value1 != NULL) *value1 = 0.0f;
    if (value2 != NULL) *value2 = 0.0f;
    if (value3 != NULL) *value3 = 0.0f;
}

void alGetBufferfv(ALuint buffer, ALenum param, ALfloat *values) {
    (void) buffer;
    (void) param;
    if (values != NULL) {
        values[0] = 0.0f;
    }
}

void alGetBufferi(ALuint buffer, ALenum param, ALint *value) {
    (void) buffer;
    (void) param;
    if (value != NULL) {
        value[0] = 0;
    }
}

void alGetBuffer3i(ALuint buffer, ALenum param, ALint *value1, ALint *value2, ALint *value3) {
    (void) buffer;
    (void) param;
    if (value1 != NULL) *value1 = 0;
    if (value2 != NULL) *value2 = 0;
    if (value3 != NULL) *value3 = 0;
}

void alGetBufferiv(ALuint buffer, ALenum param, ALint *values) {
    (void) buffer;
    (void) param;
    if (values != NULL) {
        values[0] = 0;
    }
}

/* --------------------------------------------------------------- distance */

void alDopplerFactor(ALfloat value) {
    (void) value;
}

void alDopplerVelocity(ALfloat value) {
    (void) value;
}

void alSpeedOfSound(ALfloat value) {
    (void) value;
}

ALenum alDistanceModel(ALenum distanceModel) {
    (void) distanceModel;
    return 0;
}
