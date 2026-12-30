// Android builds of the native libraries that mods carry for computers only.
//
// A mod such as Distant Horizons unpacks its library, built for Linux on a computer, into
// a temporary file under a name with a random number and calls System.load on it. Android
// has no glibc and refuses the file. Java hands every such file to one native method;
// this one is put in its place, and a file whose size and SHA-256 are on the launcher's
// list is loaded from our build of the same library instead. Any other file goes on as it
// came: the name of a file is never enough, since mods carry different versions of one
// library under one name. The mod's files are not changed.
//
// JNA opens libraries past Java, with dlopen in a native method of its own, and so do the
// mods built on it (Controllable's SDL). That method is taken over the same way once Java
// has loaded JNA's native part.

#define _GNU_SOURCE
#include "libraries.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

// The most files one game watches for (MAX_WATCHED in src-tauri/src/phone_mod_libraries.rs).
#define MAX_LIBRARIES 128
// The largest file on the list (MAX_FILE_BYTES in src-tauri/src/phone_natives.rs).
#define MAX_SIZE (64 * 1024 * 1024)

struct library {
  off_t size;
  unsigned char sum[32];
  char *path;
};
static struct library libraries[MAX_LIBRARIES];
static int library_count;

// -------------------------------------------------------------------------------- SHA-256

struct sha256 {
  uint32_t state[8];
  uint64_t length;
  unsigned char block[64];
};

static uint32_t rotated(uint32_t x, int by) { return (x >> by) | (x << (32 - by)); }

static void sha256_block(struct sha256 *sha, const unsigned char *data) {
  static const uint32_t k[64] = {
      0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
      0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
      0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
      0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
      0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
      0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
      0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
      0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};
  uint32_t w[64];
  for (int i = 0; i < 16; i++)
    w[i] = (uint32_t)data[i * 4] << 24 | (uint32_t)data[i * 4 + 1] << 16 |
           (uint32_t)data[i * 4 + 2] << 8 | (uint32_t)data[i * 4 + 3];
  for (int i = 16; i < 64; i++) {
    uint32_t a = rotated(w[i - 15], 7) ^ rotated(w[i - 15], 18) ^ (w[i - 15] >> 3);
    uint32_t b = rotated(w[i - 2], 17) ^ rotated(w[i - 2], 19) ^ (w[i - 2] >> 10);
    w[i] = w[i - 16] + a + w[i - 7] + b;
  }
  uint32_t s[8];
  memcpy(s, sha->state, sizeof s);
  for (int i = 0; i < 64; i++) {
    uint32_t e = rotated(s[4], 6) ^ rotated(s[4], 11) ^ rotated(s[4], 25);
    uint32_t one = s[7] + e + ((s[4] & s[5]) ^ (~s[4] & s[6])) + k[i] + w[i];
    uint32_t a = rotated(s[0], 2) ^ rotated(s[0], 13) ^ rotated(s[0], 22);
    uint32_t two = a + ((s[0] & s[1]) ^ (s[0] & s[2]) ^ (s[1] & s[2]));
    memmove(s + 1, s, 7 * sizeof *s);
    s[4] += one;
    s[0] = one + two;
  }
  for (int i = 0; i < 8; i++) sha->state[i] += s[i];
}

static void sha256_start(struct sha256 *sha) {
  static const uint32_t start[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
  memcpy(sha->state, start, sizeof start);
  sha->length = 0;
}

static void sha256_add(struct sha256 *sha, const unsigned char *data, size_t length) {
  while (length > 0) {
    size_t at = (size_t)(sha->length % 64);
    size_t take = 64 - at < length ? 64 - at : length;
    memcpy(sha->block + at, data, take);
    sha->length += take;
    data += take;
    length -= take;
    if (at + take == 64) sha256_block(sha, sha->block);
  }
}

static void sha256_end(struct sha256 *sha, unsigned char sum[32]) {
  static const unsigned char pad[64] = {0x80};
  uint64_t bits = sha->length * 8;
  size_t at = (size_t)(sha->length % 64);
  sha256_add(sha, pad, at < 56 ? 56 - at : 120 - at);
  unsigned char length[8];
  for (int i = 0; i < 8; i++) length[i] = (unsigned char)(bits >> (56 - i * 8));
  sha256_add(sha, length, sizeof length);
  for (int i = 0; i < 32; i++) sum[i] = (unsigned char)(sha->state[i / 4] >> (24 - i % 4 * 8));
}

// The sum of a whole file of exactly `size` bytes.
static int file_sum(int file, off_t size, unsigned char sum[32]) {
  struct sha256 sha;
  sha256_start(&sha);
  unsigned char part[16384];
  for (;;) {
    ssize_t got = read(file, part, sizeof part);
    if (got < 0 && errno == EINTR) continue;
    if (got < 0) return 0;
    if (got == 0) break;
    sha256_add(&sha, part, (size_t)got);
    if (sha.length > (uint64_t)size) return 0;
  }
  if (sha.length != (uint64_t)size) return 0;
  sha256_end(&sha, sum);
  return 1;
}

// ------------------------------------------------------------------------------- the list

static int digit(char c) {
  return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

// One line of the list, or 0 when it is not in shape.
static int read_line(const char *line, size_t length, struct library *out) {
  size_t at = 0;
  off_t size = 0;
  while (at < length && at < 9 && line[at] >= '0' && line[at] <= '9')
    size = size * 10 + (line[at++] - '0');
  if (at == 0 || size <= 0 || size > MAX_SIZE || at + 1 + 64 + 2 > length || line[at] != ' ')
    return 0;
  const char *sum = line + at + 1;
  for (int i = 0; i < 32; i++) {
    int high = digit(sum[i * 2]), low = high < 0 ? -1 : digit(sum[i * 2 + 1]);
    if (low < 0) return 0;
    out->sum[i] = (unsigned char)(high << 4 | low);
  }
  if (sum[64] != ' ' || sum[65] != '/') return 0;
  out->size = size;
  out->path = strndup(sum + 65, length - (size_t)(sum + 65 - line));
  return out->path != NULL;
}

static void read_list(const char *text) {
  while (text != NULL && *text != '\0' && library_count < MAX_LIBRARIES) {
    size_t length = strcspn(text, "\n");
    if (read_line(text, length, &libraries[library_count])) library_count++;
    text += length;
    if (*text == '\n') text++;
  }
}

// Our build of the library in `name`, or NULL when it is not on the list. A mod may be told
// of our file itself (by its properties, phone_mod_libraries.rs): that is ours too.
static const char *ours(const char *name) {
  if (name[0] != '/') return NULL;
  int file = open(name, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
  if (file < 0) return NULL;
  struct stat about;
  const char *found = NULL;
  if (fstat(file, &about) == 0 && S_ISREG(about.st_mode)) {
    unsigned char sum[32];
    int summed = 0;
    struct stat own;
    for (int i = 0; i < library_count && found == NULL; i++)
      if (stat(libraries[i].path, &own) == 0 && own.st_dev == about.st_dev &&
          own.st_ino == about.st_ino)
        found = libraries[i].path;
    for (int i = 0; i < library_count && found == NULL; i++) {
      if (libraries[i].size != about.st_size) continue;
      if (!summed && !file_sum(file, about.st_size, sum)) break;
      summed = 1;
      if (memcmp(libraries[i].sum, sum, sizeof sum) == 0) found = libraries[i].path;
    }
  }
  close(file);
  return found;
}

// The name to load: ours, or the one Java gave.
static jstring swapped(JNIEnv *env, jstring name) {
  if (name == NULL) return NULL;
  const char *chars = (*env)->GetStringUTFChars(env, name, NULL);
  if (chars == NULL) {
    (*env)->ExceptionClear(env);
    return name;
  }
  const char *path = ours(chars);
  (*env)->ReleaseStringUTFChars(env, name, chars);
  if (path == NULL) return name;
  jstring other = (*env)->NewStringUTF(env, path);
  if (other == NULL) {
    (*env)->ExceptionClear(env);
    return name;
  }
  // The library's own name, never the folder it was in.
  fprintf(stderr, "host: Android's own build of a mod's library: %s\n", strrchr(path, '/') + 1);
  fflush(stderr);
  return other;
}

// ------------------------------------------------------------------------------------ JNA

typedef jlong(JNICALL *jna_open_fn)(JNIEnv *, jclass, jstring, jint);
// JNA's own; a second copy of JNA (another class loader's) opens through the first.
static _Atomic(jna_open_fn) jna_open;

static jlong JNICALL open_for_jna(JNIEnv *env, jclass type, jstring name, jint flags) {
  return atomic_load(&jna_open)(env, type, swapped(env, name), flags);
}

// After Java loaded the file `name` for the class in `library`'s `fromClass`: when it is
// JNA's native part, that class's `open` goes through the list too.
static void watch_jna(JNIEnv *env, jobject library, jstring name) {
  if (library == NULL || name == NULL || (*env)->ExceptionCheck(env)) return;
  const char *path = (*env)->GetStringUTFChars(env, name, NULL);
  if (path == NULL) {
    (*env)->ExceptionClear(env);
    return;
  }
  // Loaded already: this only finds it again.
  void *loaded = dlopen(path, RTLD_NOW | RTLD_NOLOAD);
  (*env)->ReleaseStringUTFChars(env, name, path);
  if (loaded == NULL) return;
  jna_open_fn found = (jna_open_fn)dlsym(loaded, "Java_com_sun_jna_Native_open");
  if (found == NULL) {
    dlclose(loaded);
    return;
  }
  jna_open_fn none = NULL;
  int first = atomic_compare_exchange_strong(&jna_open, &none, found);
  if (!first) dlclose(loaded);
  jclass holder = (*env)->GetObjectClass(env, library);
  jfieldID from = (*env)->GetFieldID(env, holder, "fromClass", "Ljava/lang/Class;");
  jclass type = from == NULL ? NULL : (jclass)(*env)->GetObjectField(env, library, from);
  // The first copy is never unloaded: that would free what its method works with, and
  // the later copies open through it.
  if (first && type != NULL) (*env)->NewGlobalRef(env, type);
  JNINativeMethod method = {(char *)"open", (char *)"(Ljava/lang/String;I)J",
                            (void *)open_for_jna};
  int done = type != NULL && (*env)->RegisterNatives(env, type, &method, 1) == JNI_OK;
  (*env)->ExceptionClear(env);
  fprintf(stderr, done ? "host: JNA's libraries are watched\n"
                       : "host: JNA's libraries are not watched\n");
  fflush(stderr);
  if (type != NULL) (*env)->DeleteLocalRef(env, type);
  (*env)->DeleteLocalRef(env, holder);
}

// --------------------------------------------------------------------- Java's four loaders

// Java 21 and 25, Java 17, Java 8 (NativeLibraries.c and ClassLoader.c in libjava).
typedef jboolean(JNICALL *load21_fn)(JNIEnv *, jclass, jobject, jstring, jboolean, jboolean);
typedef jboolean(JNICALL *load17_fn)(JNIEnv *, jclass, jobject, jstring, jboolean, jboolean,
                                     jboolean);
typedef void(JNICALL *load8_fn)(JNIEnv *, jobject, jstring, jboolean);
static void *java_load;

static jboolean JNICALL load21(JNIEnv *env, jclass type, jobject library, jstring name,
                               jboolean builtin, jboolean throws) {
  jstring file = builtin ? name : swapped(env, name);
  jboolean loaded = ((load21_fn)java_load)(env, type, library, file, builtin, throws);
  if (loaded && !builtin) watch_jna(env, library, file);
  return loaded;
}

static jboolean JNICALL load17(JNIEnv *env, jclass type, jobject library, jstring name,
                               jboolean builtin, jboolean jni, jboolean throws) {
  jstring file = builtin ? name : swapped(env, name);
  jboolean loaded = ((load17_fn)java_load)(env, type, library, file, builtin, jni, throws);
  if (loaded && !builtin) watch_jna(env, library, file);
  return loaded;
}

static void JNICALL load8(JNIEnv *env, jobject library, jstring name, jboolean builtin) {
  jstring file = builtin ? name : swapped(env, name);
  ((load8_fn)java_load)(env, library, file, builtin);
  if (!builtin) watch_jna(env, library, file);
}

static int take_over(JNIEnv *env, void *libjava, const char *type_name, const char *symbol,
                     const char *signature, void *with) {
  java_load = dlsym(libjava, symbol);
  if (java_load == NULL) return 0;
  jclass type = (*env)->FindClass(env, type_name);
  JNINativeMethod method = {(char *)"load", (char *)signature, with};
  int done = type != NULL && (*env)->RegisterNatives(env, type, &method, 1) == JNI_OK;
  (*env)->ExceptionClear(env);
  if (type != NULL) (*env)->DeleteLocalRef(env, type);
  return done;
}

int libraries_watch(JNIEnv *env, const char *jvm) {
  read_list(getenv(LIBRARIES_ENV));
  if (library_count == 0) return 0;
  // libjava.so is a folder above libjvm.so, on Java 8 too.
  static const char tail[] = "server/libjvm.so";
  size_t length = strlen(jvm);
  size_t base = length > sizeof tail - 1 ? length - (sizeof tail - 1) : 0;
  char *path = NULL;
  if (base == 0 || strcmp(jvm + base, tail) != 0 ||
      asprintf(&path, "%.*slibjava.so", (int)base, jvm) < 0)
    return -1;
  void *libjava = dlopen(path, RTLD_NOW | RTLD_NOLOAD);
  free(path);
  if (libjava == NULL) return -1;
  static const char type[] = "jdk/internal/loader/NativeLibraries";
  static const char symbol[] = "Java_jdk_internal_loader_NativeLibraries_load";
#define IMPL "(Ljdk/internal/loader/NativeLibraries$NativeLibraryImpl;Ljava/lang/String;"
  int done = take_over(env, libjava, type, symbol, IMPL "ZZ)Z", (void *)load21) ||
             take_over(env, libjava, type, symbol, IMPL "ZZZ)Z", (void *)load17) ||
             take_over(env, libjava, "java/lang/ClassLoader$NativeLibrary",
                       "Java_java_lang_ClassLoader_00024NativeLibrary_load",
                       "(Ljava/lang/String;Z)V", (void *)load8);
#undef IMPL
  // Java's libjava stays loaded either way: this handle only keeps it so.
  return done ? library_count : -1;
}
