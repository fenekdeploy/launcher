// libhardware.so for our Mesa build (android/mesa/build.sh). Mesa's gralloc readers ask
// Android's hardware module loader for the gralloc module; an app may not load the
// system's libhardware.so, so the app carries this one, which finds no module. Mesa then
// uses its own fallback reader (u_gralloc_fallback.c), which reads a window buffer's
// dma-buf and stride from the buffer itself.

#include <errno.h>
#include <stddef.h>

struct hw_module_t;

__attribute__((visibility("default"))) int hw_get_module(const char *id,
                                                         const struct hw_module_t **module) {
  (void)id;
  if (module != NULL) *module = NULL;
  return -ENOENT;
}

__attribute__((visibility("default"))) int hw_get_module_by_class(
    const char *class_id, const char *inst, const struct hw_module_t **module) {
  (void)class_id;
  (void)inst;
  if (module != NULL) *module = NULL;
  return -ENOENT;
}
