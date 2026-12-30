// The native parts of libraries.sh: a library that says which build it is (LIBRARY), one
// that opens libraries as JNA's does (JNA), and a program that starts Java with the swap and asks LibrariesCheck.
#include <jni.h>

#ifdef LIBRARY

JNIEXPORT jint JNICALL Java_LibrariesCheck_first(JNIEnv *env, jclass type) {
  (void)env;
  (void)type;
  return WHAT;
}

JNIEXPORT jint JNICALL Java_LibrariesCheck_00024Second_second(JNIEnv *env, jclass type) {
  (void)env;
  (void)type;
  return WHAT;
}

__attribute__((visibility("default"))) int which(void) { return WHAT; }

#elif defined(JNA)

#include <dlfcn.h>
#include <stdint.h>

JNIEXPORT jlong JNICALL Java_com_sun_jna_Native_open(JNIEnv *env, jclass type, jstring name,
                                                     jint flags) {
  (void)type;
  const char *path = (*env)->GetStringUTFChars(env, name, NULL);
  void *library = path == NULL ? NULL : dlopen(path, flags);
  if (path != NULL) (*env)->ReleaseStringUTFChars(env, name, path);
  return (jlong)(intptr_t)library;
}

JNIEXPORT jint JNICALL Java_com_sun_jna_Native_which(JNIEnv *env, jclass type, jlong library) {
  (void)env;
  (void)type;
  int (*which)(void) = (int (*)(void))dlsym((void *)(intptr_t)library, "which");
  return which == NULL ? 0 : which();
}

#else

#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

#include "libraries.h"

typedef jint(JNICALL *create_fn)(JavaVM **, void **, void *);

int main(int count, char **args) {
  if (count != 6) return 2;
  void *libjvm = dlopen(args[1], RTLD_NOW | RTLD_LOCAL);
  create_fn create = libjvm == NULL ? NULL : (create_fn)dlsym(libjvm, "JNI_CreateJavaVM");
  if (create == NULL) return 2;
  char path[4096];
  snprintf(path, sizeof path, "-Djava.class.path=%s", args[2]);
  JavaVMOption option = {.optionString = path};
  JavaVMInitArgs init = {.version = 0x00010008, .nOptions = 1, .options = &option};
  JavaVM *vm = NULL;
  JNIEnv *env = NULL;
  if (create(&vm, (void **)&env, &init) != JNI_OK) return 2;
  int watched = libraries_watch(env, args[1]);
  jclass type = (*env)->FindClass(env, "LibrariesCheck");
  jmethodID what = type == NULL ? NULL
                                : (*env)->GetStaticMethodID(
                                      env, type, "what",
                                      "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
  if (what == NULL) return 2;
  jstring said = (jstring)(*env)->CallStaticObjectMethod(env, type, what,
                                                         (*env)->NewStringUTF(env, args[3]),
                                                         (*env)->NewStringUTF(env, args[4]),
                                                         (*env)->NewStringUTF(env, args[5]));
  if (said == NULL) {
    (*env)->ExceptionDescribe(env);
    return 1;
  }
  printf("watched %d: %s\n", watched, (*env)->GetStringUTFChars(env, said, NULL));
  return 0;
}

#endif
