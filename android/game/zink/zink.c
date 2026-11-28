// libzink.so: the OpenGL library the game's LWJGL is given when the installation draws
// with zink (stage 8). LWJGL finds OpenGL's
// functions through glXGetProcAddress in the library it is given, and Mesa's EGL, the only
// part of our Mesa a game sees, offers them through eglGetProcAddress only. This library
// hands them over from the Mesa EGL the GLFW stand-in has already loaded from our Mesa's
// folder in the app's files: it loads nothing itself.

#include <dlfcn.h>
#include <limits.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define EXPORT __attribute__((visibility("default")))

typedef void *(*get_proc_fn)(const char *);

static get_proc_fn mesa_get_proc(void) {
  static get_proc_fn get;
  if (get != NULL) return get;
  // Our Mesa's folder, as the GLFW stand-in took it (LAUNCHER_MESA).
  const char *dir = getenv("LAUNCHER_MESA");
  char path[PATH_MAX];
  if (dir == NULL || dir[0] != '/' || strstr(dir, "/..") != NULL) return NULL;
  int written = snprintf(path, sizeof path, "%s/libEGL_mesa.so", dir);
  if (written <= 0 || (size_t)written >= sizeof path) return NULL;
  // RTLD_NOLOAD: only the Mesa the stand-in already loaded, with the environment it set.
  void *mesa = dlopen(path, RTLD_NOW | RTLD_LOCAL | RTLD_NOLOAD);
  if (mesa == NULL) return NULL;
  get = (get_proc_fn)dlsym(mesa, "eglGetProcAddress");
  return get;
}

EXPORT void *glXGetProcAddress(const char *name) {
  if (name == NULL) return NULL;
  get_proc_fn get = mesa_get_proc();
  return get != NULL ? get(name) : NULL;
}

EXPORT void *glXGetProcAddressARB(const char *name) { return glXGetProcAddress(name); }
