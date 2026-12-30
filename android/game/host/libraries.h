// Android builds of the native libraries that mods carry for computers only
//
#ifndef LAUNCHER_LIBRARIES_H
#define LAUNCHER_LIBRARIES_H

#include <jni.h>

// Which files are swapped, one per line of this variable: `<size> <sha256> <path>`, the
// size and the sum of the mod's own file, and the path of our build of the same library.
#define LIBRARIES_ENV "LAUNCHER_LIBRARIES"

// Takes over the runtime's loading of native libraries when the variable names any; `jvm`
// is the path of the runtime's libjvm.so. The number of libraries it watches for, or -1
// when this runtime cannot be asked: a mod's own library then fails as it would.
int libraries_watch(JNIEnv *env, const char *jvm);

#endif
