/*
 * The library of arboard-java 1.1.3, which copies pictures to a computer's clipboard. Android
 * gives a game no such clipboard, so this one stands in for a mod that needs the library to
 * start (Screencopy): it takes the picture and copies nothing.
 */
#include <jni.h>

#define CLIPBOARD(type, name) \
  JNIEXPORT type JNICALL Java_io_github_imurx_arboard_Clipboard_##name
#define IMAGE(type, name) \
  JNIEXPORT type JNICALL Java_io_github_imurx_arboard_ImageData_##name

/* The mod's Java keeps what these give as a pointer and only hands it back here. */
static const jlong NOTHING = 1;

CLIPBOARD(jlong, clipboardNew)(JNIEnv *env, jclass self) { return NOTHING; }

CLIPBOARD(void, clipboardDrop)(JNIEnv *env, jclass self, jlong clipboard) {}

CLIPBOARD(jstring, clipboardGetText)(JNIEnv *env, jclass self, jlong clipboard) {
  return (*env)->NewStringUTF(env, "");
}

CLIPBOARD(void, clipboardSetText)(JNIEnv *env, jclass self, jlong clipboard, jstring text) {}

CLIPBOARD(jlong, clipboardGetImage)(JNIEnv *env, jclass self, jlong clipboard) {
  return NOTHING;
}

CLIPBOARD(void, clipboardSetImage)(JNIEnv *env, jclass self, jlong clipboard, jlong image) {}

IMAGE(jlong, imageDataNew)(JNIEnv *env, jclass self, jint width, jint height, jbyteArray bytes) {
  return NOTHING;
}

IMAGE(jbyteArray, imageDataGetBytes)(JNIEnv *env, jclass self, jlong image) {
  return (*env)->NewByteArray(env, 0);
}

IMAGE(void, imageDataDrop)(JNIEnv *env, jclass self, jlong image) {}
