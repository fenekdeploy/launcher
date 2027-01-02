// The game's Vulkan on Android,
// libgamevulkan.so: one library for both window stand-ins, SDL3's (android/game/sdl,
// Minecraft 26.x) and GLFW's (android/game/glfw, a mod that draws the versions before it
// with Vulkan).

#include "gamevulkan.h"

#include <android/log.h>
#include <android/native_window.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "../host/gamehost.h"

#define EXPORT __attribute__((visibility("default")))
#define LOG_ERROR(...) __android_log_print(ANDROID_LOG_ERROR, "game", __VA_ARGS__)

// The phone's own driver, the system's libvulkan.so, never one from the game or a folder it names. LWJGL takes its
// Vulkan functions from this library too (org.lwjgl.vulkan.libname, GameActivity.kt), and
// the game checks that both give one vkGetInstanceProcAddr: ours, below.
//
// The game makes its surface once, but the activity's window comes and goes with the
// screen (background, rotation) and Vulkan cannot move a surface to a new window. So the
// game holds a surface of ours: each call that takes it reaches the driver's surface on
// the window of now, made anew when the window changed. Acquiring an image on a swapchain
// of an older window answers "out of date", and the game makes a new swapchain, on the
// new window; while there is none, the game is told so at once and its frames wait. Each
// image presented counts as a shown frame for the game host, as eglSwapBuffers does.

#define VK_SURFACES 2
#define VK_SWAPCHAINS 8
#define VK_RETIRED 8

typedef struct {
  int used;
  VkSurfaceKHR real;      // on `native`, or VK_NULL_HANDLE while there is no window
  ANativeWindow *native;  // acquired
  uint32_t generation;    // the window's when `real` was made
} vk_surface;

typedef struct {
  VkSwapchainKHR swapchain;
  VkSurfaceKHR real;
  uint32_t generation;
} vk_swapchain;

static struct {
  pthread_mutex_t lock;
  void *library;
  PFN_vkGetInstanceProcAddr instance_proc;
  PFN_vkGetDeviceProcAddr device_proc;
  VkInstance instance;
  PFN_vkCreateAndroidSurfaceKHR create_surface;
  PFN_vkDestroySurfaceKHR destroy_surface;
  PFN_vkGetPhysicalDeviceSurfaceSupportKHR surface_support;
  PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR surface_capabilities;
  PFN_vkGetPhysicalDeviceSurfaceFormatsKHR surface_formats;
  PFN_vkGetPhysicalDeviceSurfacePresentModesKHR surface_present_modes;
  PFN_vkCreateSwapchainKHR create_swapchain;
  PFN_vkDestroySwapchainKHR destroy_swapchain;
  PFN_vkGetSwapchainImagesKHR swapchain_images;
  PFN_vkAcquireNextImageKHR acquire;
  PFN_vkQueuePresentKHR present;
  PFN_vkQueueSubmit submit;
  // The game draws and submits its frame also when no image could be acquired, waiting on
  // the semaphore of that acquire (VulkanMod): with nothing to signal it, its next frame
  // waits forever. Such a frame gets the semaphore signalled here, is drawn into the old
  // image and never presented (`skipped`). The queue is the one its last frame went to.
  int draws_on;
  VkQueue queue;
  int skipped;
  // Such a game waits for its last frame without an end, also when the driver refused it:
  // no crash report ever came (`vk_wait_fences`). The fence of the work refused last, which
  // nothing will signal until work with it is taken.
  PFN_vkWaitForFences wait_fences;
  _Atomic(VkFence) refused;
  // One hand at a time on a queue, and on `queue` above: a mod may upload from a thread of
  // its own.
  pthread_mutex_t queue_lock;
  PFN_vkEnumerateDeviceExtensionProperties device_extensions;
  PFN_vkCreateDevice create_device;
  VkPhysicalDevice physical;  // of the device the game made last
  PFN_vkGetPhysicalDeviceQueueFamilyProperties queue_families;
  PFN_vkGetPhysicalDeviceProperties2 properties2;
  PFN_vkGetPhysicalDeviceProperties2 properties2_khr;
  vk_surface surfaces[VK_SURFACES];
  vk_swapchain swapchains[VK_SWAPCHAINS];
  // Surfaces of windows gone, kept until no swapchain is made on them.
  VkSurfaceKHR retired[VK_RETIRED];
} vk = {.lock = PTHREAD_MUTEX_INITIALIZER, .queue_lock = PTHREAD_MUTEX_INITIALIZER};

// Whether the activity has a window now.
static int vk_window_there(int wait_seconds) {
  ANativeWindow *now = gamehost_window_wait(wait_seconds);
  gamehost_window_release(now);
  return now != NULL;
}

static void vk_pause(void) {
  struct timespec pause = {0, 50 * 1000 * 1000};
  nanosleep(&pause, NULL);
}

// The game's frame is over and its window gone: the host's screen waits for the window to be
// let go of before it closes (`wait_window_left` in gamehost.c). A game that draws on never
// asks about its surface meanwhile, so `vk_current` alone would hold it until the next one.
// The driver's surface keeps a hold of its own until it goes.
static void vk_leave_window(void) {
  pthread_mutex_lock(&vk.lock);
  uint32_t generation = gamehost_window_generation();
  for (int i = 0; i < VK_SURFACES; i++) {
    vk_surface *s = &vk.surfaces[i];
    if (!s->used || s->native == NULL || s->generation == generation) continue;
    gamehost_window_release(s->native);
    s->native = NULL;
  }
  pthread_mutex_unlock(&vk.lock);
}

// One of ours, or NULL for a handle we never gave (the driver then answers for it).
static vk_surface *vk_ours(VkSurfaceKHR handle) {
  for (int i = 0; i < VK_SURFACES; i++) {
    if (vk.surfaces[i].used && (VkSurfaceKHR)(uintptr_t)&vk.surfaces[i] == handle)
      return &vk.surfaces[i];
  }
  return NULL;
}

static int vk_in_use(VkSurfaceKHR real) {
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (vk.swapchains[i].swapchain != VK_NULL_HANDLE && vk.swapchains[i].real == real) return 1;
  }
  return 0;
}

// A driver's surface no swapchain is made on goes now; one still in use waits.
static void vk_retire(VkSurfaceKHR real) {
  if (real == VK_NULL_HANDLE) return;
  if (!vk_in_use(real)) {
    vk.destroy_surface(vk.instance, real, NULL);
    return;
  }
  for (int i = 0; i < VK_RETIRED; i++) {
    if (vk.retired[i] == VK_NULL_HANDLE) {
      vk.retired[i] = real;
      return;
    }
  }
  // More windows gone than kept: the oldest goes, as a lost window's surface.
  vk.destroy_surface(vk.instance, vk.retired[0], NULL);
  memmove(&vk.retired[0], &vk.retired[1], sizeof vk.retired[0] * (VK_RETIRED - 1));
  vk.retired[VK_RETIRED - 1] = real;
}

static void vk_sweep(void) {
  for (int i = 0; i < VK_RETIRED; i++) {
    if (vk.retired[i] != VK_NULL_HANDLE && !vk_in_use(vk.retired[i])) {
      vk.destroy_surface(vk.instance, vk.retired[i], NULL);
      vk.retired[i] = VK_NULL_HANDLE;
    }
  }
}

// The driver's surface on the window of now: VK_NULL_HANDLE while there is none.
static VkSurfaceKHR vk_current(vk_surface *s) {
  uint32_t generation = gamehost_window_generation();
  if (s->real != VK_NULL_HANDLE && s->generation == generation) return s->real;
  vk_retire(s->real);
  s->real = VK_NULL_HANDLE;
  gamehost_window_release(s->native);
  s->native = gamehost_window_wait(0);
  s->generation = generation;
  if (s->native == NULL || vk.create_surface == NULL) return VK_NULL_HANDLE;
  VkAndroidSurfaceCreateInfoKHR info = {
      .sType = VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR,
      .window = s->native,
  };
  VkSurfaceKHR made = VK_NULL_HANDLE;
  if (vk.create_surface(vk.instance, &info, NULL, &made) != VK_SUCCESS) {
    LOG_ERROR("vulkan: no surface on the game's window");
    return VK_NULL_HANDLE;
  }
  s->real = made;
  return made;
}

static VkSurfaceKHR vk_real(VkSurfaceKHR handle) {
  vk_surface *s = vk_ours(handle);
  if (s == NULL) return handle;
  VkSurfaceKHR real = vk_current(s);
  // A game that draws on takes no "surface lost" either: it asks about the surface only
  // when there was a window a moment ago, so it waits for the next one here.
  // Not for ever on a window that takes no surface.
  for (int tries = 0; real == VK_NULL_HANDLE && vk.draws_on && tries < 100; tries++) {
    if (!gamehost_wait_shown()) break;
    real = vk_current(s);
    if (real == VK_NULL_HANDLE) vk_pause();
  }
  return real;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_support(VkPhysicalDevice device,
                                                         uint32_t family, VkSurfaceKHR surface,
                                                         VkBool32 *supported) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_support(device, family, real, supported);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

// How the swapchains fare, said on the game's output after 300 and 3000 frames: frames
// shown, how many of them and of the acquires Android called suboptimal, and how many
// swapchains the game made. A swapchain made again for every suboptimal frame shows here
// as many swapchains (the screen's turn below was one cause), and the phone lab reads it.
static atomic_int vk_frames, vk_suboptimal, vk_suboptimal_acquired, vk_made;

static void vk_count(VkResult result) {
  if (result == VK_SUBOPTIMAL_KHR) atomic_fetch_add(&vk_suboptimal, 1);
  if (result != VK_SUCCESS && result != VK_SUBOPTIMAL_KHR) return;
  int frames = atomic_fetch_add(&vk_frames, 1) + 1;
  if (frames != 300 && frames != 3000) return;
  printf("gamehost: vulkan frames %d, suboptimal %d, suboptimal acquires %d, swapchains %d\n",
         frames, atomic_load(&vk_suboptimal), atomic_load(&vk_suboptimal_acquired),
         atomic_load(&vk_made));
  fflush(stdout);
}

// The screen's turn: a landscape game on a phone whose screen stands upright
// reads a currentTransform of 90 or 270 degrees, with the extents of the upright screen.
// The game passes that transform on as its swapchain's preTransform, telling Android its
// frames are already turned, but it draws them as it would on a computer: the picture came
// out sideways. So the game reads no turn and the extents of the screen as it shows, and
// its swapchain says no turn (vk_create_swapchain): Android turns the frames itself.
static void vk_upright(VkSurfaceCapabilitiesKHR *c) {
  VkSurfaceTransformFlagBitsKHR turn = c->currentTransform;
  if (turn & (VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR | VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR |
              VK_SURFACE_TRANSFORM_HORIZONTAL_MIRROR_ROTATE_90_BIT_KHR |
              VK_SURFACE_TRANSFORM_HORIZONTAL_MIRROR_ROTATE_270_BIT_KHR)) {
    VkExtent2D e = c->currentExtent;
    // 0xFFFFFFFF in both means the swapchain sets the size: nothing to turn.
    if (e.width != UINT32_MAX) c->currentExtent = (VkExtent2D){e.height, e.width};
    e = c->minImageExtent;
    c->minImageExtent = (VkExtent2D){e.height, e.width};
    e = c->maxImageExtent;
    c->maxImageExtent = (VkExtent2D){e.height, e.width};
  }
  c->currentTransform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
  c->supportedTransforms |= VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_capabilities(
    VkPhysicalDevice device, VkSurfaceKHR surface, VkSurfaceCapabilitiesKHR *capabilities) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_capabilities(device, real, capabilities);
  pthread_mutex_unlock(&vk.lock);
  if (result == VK_ERROR_SURFACE_LOST_KHR) vk_pause();
  if (result == VK_SUCCESS && capabilities != NULL) vk_upright(capabilities);
  return result;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_formats(VkPhysicalDevice device,
                                                         VkSurfaceKHR surface, uint32_t *count,
                                                         VkSurfaceFormatKHR *formats) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE ? VK_ERROR_SURFACE_LOST_KHR
                                           : vk.surface_formats(device, real, count, formats);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_present_modes(VkPhysicalDevice device,
                                                               VkSurfaceKHR surface,
                                                               uint32_t *count,
                                                               VkPresentModeKHR *modes) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_present_modes(device, real, count, modes);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR void VKAPI_CALL vk_destroy_surface(VkInstance instance, VkSurfaceKHR surface,
                                                     const VkAllocationCallbacks *allocator) {
  pthread_mutex_lock(&vk.lock);
  vk_surface *s = vk_ours(surface);
  if (s == NULL) {
    if (surface != VK_NULL_HANDLE && vk.destroy_surface != NULL)
      vk.destroy_surface(instance, surface, allocator);
  } else {
    vk_retire(s->real);
    vk_sweep();
    gamehost_window_release(s->native);
    memset(s, 0, sizeof *s);
  }
  pthread_mutex_unlock(&vk.lock);
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_create_swapchain(VkDevice device,
                                                          const VkSwapchainCreateInfoKHR *info,
                                                          const VkAllocationCallbacks *allocator,
                                                          VkSwapchainKHR *swapchain) {
  if (info == NULL || swapchain == NULL) return VK_ERROR_INITIALIZATION_FAILED;
  pthread_mutex_lock(&vk.lock);
  VkSwapchainCreateInfoKHR mine = *info;
  // No turn of the game's own (vk_upright): Android turns its frames for the screen.
  mine.preTransform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
  vk_surface *s = vk_ours(info->surface);
  mine.surface = vk_real(info->surface);
  // VulkanMod copies its screenshots, a new world's icon among them, from an image it never
  // said it would copy from.
  VkSurfaceCapabilitiesKHR can;
  if (vk.draws_on && mine.surface != VK_NULL_HANDLE && vk.physical != VK_NULL_HANDLE &&
      vk.surface_capabilities != NULL &&
      vk.surface_capabilities(vk.physical, mine.surface, &can) == VK_SUCCESS)
    mine.imageUsage |= can.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
  if (mine.surface == VK_NULL_HANDLE) {
    pthread_mutex_unlock(&vk.lock);
    vk_pause();
    return VK_ERROR_SURFACE_LOST_KHR;
  }
  // An old swapchain hands its images over only on its own window.
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (mine.oldSwapchain != VK_NULL_HANDLE && vk.swapchains[i].swapchain == mine.oldSwapchain &&
        vk.swapchains[i].real != mine.surface)
      mine.oldSwapchain = VK_NULL_HANDLE;
  }
  int slot = -1;
  for (int i = 0; i < VK_SWAPCHAINS && slot < 0; i++) {
    if (vk.swapchains[i].swapchain == VK_NULL_HANDLE) slot = i;
  }
  VkResult result = slot < 0 ? VK_ERROR_OUT_OF_HOST_MEMORY
                             : vk.create_swapchain(device, &mine, allocator, swapchain);
  if (result == VK_SUCCESS) {
    atomic_fetch_add(&vk_made, 1);
    vk.swapchains[slot].swapchain = *swapchain;
    vk.swapchains[slot].real = mine.surface;
    vk.swapchains[slot].generation = s ? s->generation : gamehost_window_generation();
  }
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR void VKAPI_CALL vk_destroy_swapchain(VkDevice device, VkSwapchainKHR swapchain,
                                                       const VkAllocationCallbacks *allocator) {
  pthread_mutex_lock(&vk.lock);
  vk.destroy_swapchain(device, swapchain, allocator);
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (swapchain != VK_NULL_HANDLE && vk.swapchains[i].swapchain == swapchain)
      memset(&vk.swapchains[i], 0, sizeof vk.swapchains[i]);
  }
  vk_sweep();
  pthread_mutex_unlock(&vk.lock);
}

// VulkanMod keeps a semaphore for each image of its swapchain, and when it makes a new one
// it frees them by the new count. Android gives the first swapchain of a window fewer images
// than the next (the phone lab: the game stopped on "Index 5 out of bounds for length 5"),
// so such a game is always told of the same number: the places past the real images repeat
// the first one. An acquire only ever answers with a real image, so they are never drawn to.
#define VK_IMAGES_TOLD 8
static VKAPI_ATTR VkResult VKAPI_CALL vk_swapchain_images(VkDevice device,
                                                          VkSwapchainKHR swapchain,
                                                          uint32_t *count, VkImage *images) {
  if (count == NULL) return VK_ERROR_INITIALIZATION_FAILED;
  uint32_t room = *count;
  VkResult result = vk.swapchain_images(device, swapchain, count, images);
  if (result != VK_SUCCESS || *count == 0 || *count >= VK_IMAGES_TOLD) return result;
  if (images == NULL) {
    static _Atomic uint32_t said;
    uint32_t before = atomic_exchange(&said, *count);
    if (before != *count) {
      printf("gamehost: vulkan images %u, before %u\n", *count, before);
      fflush(stdout);
    }
    *count = VK_IMAGES_TOLD;
    return VK_SUCCESS;
  }
  while (*count < room && *count < VK_IMAGES_TOLD) {
    images[*count] = images[0];
    (*count)++;
  }
  return *count < VK_IMAGES_TOLD ? VK_INCOMPLETE : VK_SUCCESS;
}

// The window went between two checks: Android lost the surface under a swapchain the game
// still draws on (the app sent to the background mid-frame). Games 26.x make their
// swapchain again on OUT_OF_DATE, while they stop with a crash report on SURFACE_LOST
// ("Render Frame", VK_ERROR_SURFACE_LOST_KHR: Failed to present image). They hear it from an
// acquire (vk_present says why).
static VkResult vk_lost_as_out_of_date(VkResult result) {
  if (result != VK_ERROR_SURFACE_LOST_KHR) return result;
  static atomic_int told;
  if (!atomic_exchange(&told, 1)) {
    fputs("gamehost: vulkan surface lost under a swapchain, told out of date\n", stdout);
    fflush(stdout);
  }
  return VK_ERROR_OUT_OF_DATE_KHR;
}

// The driver's surfaces under these swapchains are made again on the next ask, on the
// window there is then: one Android lost stays lost even when the window stays the same.
// The game drops its swapchain before it asks (configure), so the window is free again.
static void vk_forget_surfaces(const VkSwapchainKHR *swapchains, uint32_t count) {
  if (swapchains == NULL) return;
  pthread_mutex_lock(&vk.lock);
  uint32_t stale = gamehost_window_generation() - 1;
  for (uint32_t c = 0; c < count; c++) {
    for (int i = 0; i < VK_SWAPCHAINS; i++) {
      if (swapchains[c] == VK_NULL_HANDLE || vk.swapchains[i].swapchain != swapchains[c]) continue;
      vk.swapchains[i].generation = stale;
      for (int j = 0; j < VK_SURFACES; j++) {
        if (vk.surfaces[j].used && vk.surfaces[j].real == vk.swapchains[i].real)
          vk.surfaces[j].generation = stale;
      }
    }
  }
  pthread_mutex_unlock(&vk.lock);
}

// An empty submit that signals `signal` and `fence`, or waits on `wait`: what a frame
// without an image of the driver's owes its semaphores (vk.draws_on).
static int vk_settle(uint32_t waits, const VkSemaphore *wait, VkSemaphore signal, VkFence fence) {
  VkPipelineStageFlags stages[8];
  if (vk.submit == NULL || waits > 8) return 0;
  for (uint32_t i = 0; i < waits; i++) stages[i] = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;
  VkSubmitInfo info = {
      .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
      .waitSemaphoreCount = waits,
      .pWaitSemaphores = wait,
      .pWaitDstStageMask = stages,
      .signalSemaphoreCount = signal != VK_NULL_HANDLE ? 1 : 0,
      .pSignalSemaphores = &signal,
  };
  pthread_mutex_lock(&vk.queue_lock);
  VkResult result = VK_NOT_READY;
  if (vk.queue != VK_NULL_HANDLE) result = vk.submit(vk.queue, 1, &info, fence);
  pthread_mutex_unlock(&vk.queue_lock);
  return result == VK_SUCCESS;
}

// The answer to an acquire that got no image: `there` is whether a window to make a new
// swapchain on is there. A game that draws on is told so only then, and draws unseen
// frames until it is.
static VkResult vk_no_image(int there, VkSemaphore semaphore, VkFence fence, uint32_t *index) {
  if (!vk.draws_on || !vk_settle(0, NULL, semaphore, fence)) return VK_ERROR_OUT_OF_DATE_KHR;
  vk.skipped = 1;
  if (index != NULL) *index = 0;
  return there ? VK_ERROR_OUT_OF_DATE_KHR : VK_SUCCESS;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_acquire(VkDevice device, VkSwapchainKHR swapchain,
                                                 uint64_t timeout, VkSemaphore semaphore,
                                                 VkFence fence, uint32_t *index) {
  vk.skipped = 0;
  pthread_mutex_lock(&vk.lock);
  int stale = 0;
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (vk.swapchains[i].swapchain == swapchain &&
        vk.swapchains[i].generation != gamehost_window_generation())
      stale = 1;
  }
  pthread_mutex_unlock(&vk.lock);
  if (stale) {
    // The window changed or went: a new swapchain, once there is one to make it on.
    int there = vk_window_there(0);
    if (!there) {
      vk_leave_window();
      gamehost_frame_shown(0);
      vk_pause();
    }
    return vk_no_image(there, semaphore, fence, index);
  }
  VkResult got = vk.acquire(device, swapchain, timeout, semaphore, fence, index);
  if (got == VK_SUBOPTIMAL_KHR) {
    atomic_fetch_add(&vk_suboptimal_acquired, 1);
    got = VK_SUCCESS;  // as in vk_present: the image is good to draw on
  }
  if (got == VK_ERROR_SURFACE_LOST_KHR) vk_forget_surfaces(&swapchain, 1);
  got = vk_lost_as_out_of_date(got);
  return got == VK_ERROR_OUT_OF_DATE_KHR ? vk_no_image(vk_window_there(0), semaphore, fence, index)
                                         : got;
}

// A game that draws on: a frame the driver refuses is told on the game's output, and its
// first queue serves an acquire that fails before anything was presented.
static VKAPI_ATTR VkResult VKAPI_CALL vk_submit(VkQueue queue, uint32_t count,
                                                const VkSubmitInfo *infos, VkFence fence) {
  pthread_mutex_lock(&vk.queue_lock);
  if (vk.queue == VK_NULL_HANDLE) vk.queue = queue;
  VkResult result = vk.submit(queue, count, infos, fence);
  pthread_mutex_unlock(&vk.queue_lock);
  if (result == VK_SUCCESS) {
    // Work taken on another thread says nothing of the fence refused here.
    VkFence taken = fence;
    if (fence != VK_NULL_HANDLE)
      atomic_compare_exchange_strong(&vk.refused, &taken, VK_NULL_HANDLE);
    return result;
  }
  if (fence != VK_NULL_HANDLE) atomic_store(&vk.refused, fence);
  static atomic_int told;
  if (!atomic_exchange(&told, 1)) {
    printf("gamehost: vulkan refused a frame's work, %d\n", result);
    fflush(stdout);
  }
  return result;
}

// The endless wait of a game that draws on ends when the driver refused its work, or left it
// undone for ten seconds: the game goes on to its crash report instead of standing still.
static VKAPI_ATTR VkResult VKAPI_CALL vk_wait_fences(VkDevice device, uint32_t count,
                                                     const VkFence *fences, VkBool32 all,
                                                     uint64_t timeout) {
  if (timeout != UINT64_MAX) return vk.wait_fences(device, count, fences, all, timeout);
  VkFence never = atomic_load(&vk.refused);
  int refused = 0;
  for (uint32_t i = 0; never != VK_NULL_HANDLE && i < count; i++) refused |= fences[i] == never;
  VkResult result = vk.wait_fences(device, count, fences, all, refused ? 0 : 10000000000ull);
  // Asked once more: a game Android froze in the background spent the time asleep.
  if (result == VK_TIMEOUT) result = vk.wait_fences(device, count, fences, all, 0);
  if (result != VK_TIMEOUT) return result;
  static atomic_int told;
  if (!refused && !atomic_exchange(&told, 1)) {
    fputs("gamehost: vulkan left a frame's work undone for 10 s\n", stdout);
    fflush(stdout);
  }
  return VK_ERROR_DEVICE_LOST;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_present(VkQueue queue, const VkPresentInfoKHR *info) {
  pthread_mutex_lock(&vk.queue_lock);
  vk.queue = queue;
  pthread_mutex_unlock(&vk.queue_lock);
  if (vk.skipped) {
    vk.skipped = 0;
    if (info != NULL)
      vk_settle(info->waitSemaphoreCount, info->pWaitSemaphores, VK_NULL_HANDLE, VK_NULL_HANDLE);
    gamehost_frame_shown(0);
    return vk_window_there(0) ? VK_ERROR_OUT_OF_DATE_KHR : VK_SUCCESS;
  }
  // Where the frame's work ends, for the performance hint, as before eglSwapBuffers.
  gamehost_frame_swapping();
  pthread_mutex_lock(&vk.queue_lock);
  VkResult result = vk.present(queue, info);
  pthread_mutex_unlock(&vk.queue_lock);
  vk_count(result);
  // The swapchain says no turn on a turned screen (vk_upright), so Android calls every
  // frame suboptimal, and the game made its swapchain again after each one (the phone lab:
  // 3000 swapchains in 3000 frames). A change of window or size is told by the window's
  // generation (vk_acquire), so suboptimal alone asks nothing of the game here.
  // The per-swapchain answers too: a game that reads them sees the same.
  if (info != NULL && info->pResults != NULL) {
    for (uint32_t i = 0; i < info->swapchainCount; i++) {
      if (info->pResults[i] == VK_SUBOPTIMAL_KHR) info->pResults[i] = VK_SUCCESS;
    }
  }
  if (result == VK_SUBOPTIMAL_KHR) result = VK_SUCCESS;
  // The window went under the frame. The game is not told here but at its next acquire, which
  // finds the swapchain old: told by a present, games 26.x make a new swapchain once, and with
  // no window yet they never try again (black after the background, the phone lab); told by an
  // acquire, they try at every frame until there is one.
  int gone = result == VK_ERROR_SURFACE_LOST_KHR || result == VK_ERROR_OUT_OF_DATE_KHR;
  vk_lost_as_out_of_date(result);
  if (info != NULL && info->pResults != NULL) {
    for (uint32_t i = 0; i < info->swapchainCount; i++) {
      VkResult one = vk_lost_as_out_of_date(info->pResults[i]);
      if (one != VK_ERROR_OUT_OF_DATE_KHR) continue;
      gone = 1;
      info->pResults[i] = VK_SUCCESS;
    }
  }
  if (gone && info != NULL) {
    vk_forget_surfaces(info->pSwapchains, info->swapchainCount);
    gamehost_frame_shown(0);
    return VK_SUCCESS;
  }
  if (result != VK_SUCCESS && result != VK_SUBOPTIMAL_KHR) {
    // Nothing reached the screen (the window went, the device was lost): the frame clock
    // must not count it as shown, as after a failed eglSwapBuffers.
    gamehost_frame_shown(0);
  } else {
    gamehost_frame_shown(1);
    // The launcher's black-screen clock (src-tauri/src/phone_vulkan.rs) waits for
    // this line, once a game, on the game's own output.
    static atomic_int told;
    if (!atomic_exchange(&told, 1)) {
      fputs("gamehost: first frame on vulkan\n", stdout);
      fflush(stdout);
    }
  }
  return result;
}

// The game asks for VK_EXT_vertex_attribute_divisor by name. Newer drivers (Mali-G720)
// carry only its promoted twin, VK_KHR_vertex_attribute_divisor: the same features and
// pipeline structs under the same structure types, and a properties struct of its own.
// On such a device the stand-in lists the EXT name too, asks for the KHR one when the
// game makes its device, and fills the EXT properties from the KHR ones.
#define VK_DIVISOR_EXT "VK_EXT_vertex_attribute_divisor"
#define VK_DIVISOR_KHR "VK_KHR_vertex_attribute_divisor"
#define VK_DIVISOR_PROPERTIES_EXT ((VkStructureType)1000190000)
#define VK_DIVISOR_PROPERTIES_KHR ((VkStructureType)1000525000)
#define VK_MAX_LISTED 4096

typedef struct {
  VkStructureType sType;
  void *pNext;
  uint32_t maxVertexAttribDivisor;
  VkBool32 supportsNonZeroFirstInstance;
} vk_divisor_khr;

typedef struct {
  VkStructureType sType;
  void *pNext;
  uint32_t maxVertexAttribDivisor;
} vk_divisor_ext;

// The device's own extensions (malloc'd, `*count` long), or NULL.
static VkExtensionProperties *vk_listed(VkPhysicalDevice device, uint32_t *count) {
  *count = 0;
  uint32_t total = 0;
  if (vk.device_extensions(device, NULL, &total, NULL) != VK_SUCCESS || total == 0 ||
      total > VK_MAX_LISTED)
    return NULL;
  VkExtensionProperties *list = calloc(total, sizeof *list);
  if (list == NULL) return NULL;
  uint32_t got = total;
  VkResult r = vk.device_extensions(device, NULL, &got, list);
  if ((r != VK_SUCCESS && r != VK_INCOMPLETE) || got > total) {
    free(list);
    return NULL;
  }
  *count = got;
  return list;
}

static int vk_has(const VkExtensionProperties *list, uint32_t count, const char *name) {
  for (uint32_t i = 0; i < count; i++)
    if (strncmp(list[i].extensionName, name, VK_MAX_EXTENSION_NAME_SIZE) == 0) return 1;
  return 0;
}

// Whether the device has the KHR divisor and not the EXT one.
static int vk_divisor_twin(VkPhysicalDevice device) {
  if (vk.device_extensions == NULL) return 0;
  uint32_t count;
  VkExtensionProperties *list = vk_listed(device, &count);
  if (list == NULL) return 0;
  int twin = vk_has(list, count, VK_DIVISOR_KHR) && !vk_has(list, count, VK_DIVISOR_EXT);
  free(list);
  return twin;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_device_extensions(VkPhysicalDevice device,
                                                           const char *layer, uint32_t *count,
                                                           VkExtensionProperties *properties) {
  if (layer != NULL || count == NULL) return vk.device_extensions(device, layer, count, properties);
  uint32_t total;
  VkExtensionProperties *list = vk_listed(device, &total);
  if (list == NULL) return vk.device_extensions(device, layer, count, properties);
  int twin = vk_has(list, total, VK_DIVISOR_KHR) && !vk_has(list, total, VK_DIVISOR_EXT);
  uint32_t all = total + (twin ? 1u : 0u);
  if (properties == NULL) {
    *count = all;
    free(list);
    return VK_SUCCESS;
  }
  uint32_t n = *count < all ? *count : all;
  for (uint32_t i = 0; i < n; i++) {
    if (i < total) {
      properties[i] = list[i];
    } else {
      memset(&properties[i], 0, sizeof properties[i]);
      snprintf(properties[i].extensionName, sizeof properties[i].extensionName, "%s",
               VK_DIVISOR_EXT);
      properties[i].specVersion = 3;
    }
  }
  *count = n;
  free(list);
  return n < all ? VK_INCOMPLETE : VK_SUCCESS;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_create_device(VkPhysicalDevice physical,
                                                      const VkDeviceCreateInfo *info,
                                                      const VkAllocationCallbacks *allocator,
                                                      VkDevice *device) {
  // The queue is of a device gone by now: nothing more is sent to it.
  pthread_mutex_lock(&vk.queue_lock);
  vk.queue = VK_NULL_HANDLE;
  pthread_mutex_unlock(&vk.queue_lock);
  vk.skipped = 0;
  atomic_store(&vk.refused, VK_NULL_HANDLE);
  vk.physical = physical;
  if (info == NULL || info->enabledExtensionCount == 0 || info->enabledExtensionCount > 256 ||
      !vk_divisor_twin(physical))
    return vk.create_device(physical, info, allocator, device);
  const char *names[256];
  for (uint32_t i = 0; i < info->enabledExtensionCount; i++) {
    const char *name = info->ppEnabledExtensionNames[i];
    names[i] = name != NULL && strcmp(name, VK_DIVISOR_EXT) == 0 ? VK_DIVISOR_KHR : name;
  }
  VkDeviceCreateInfo renamed = *info;
  renamed.ppEnabledExtensionNames = names;
  return vk.create_device(physical, &renamed, allocator, device);
}

static void vk_divisor_properties(PFN_vkGetPhysicalDeviceProperties2 real,
                                  VkPhysicalDevice device, VkPhysicalDeviceProperties2 *out) {
  real(device, out);
  vk_divisor_ext *wanted = NULL;
  for (VkBaseOutStructure *at = (VkBaseOutStructure *)out->pNext; at != NULL; at = at->pNext)
    if (at->sType == VK_DIVISOR_PROPERTIES_EXT) wanted = (vk_divisor_ext *)at;
  if (wanted == NULL || wanted->maxVertexAttribDivisor != 0 || !vk_divisor_twin(device)) return;
  vk_divisor_khr khr = {.sType = VK_DIVISOR_PROPERTIES_KHR};
  VkPhysicalDeviceProperties2 ask = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                                     .pNext = &khr};
  real(device, &ask);
  wanted->maxVertexAttribDivisor = khr.maxVertexAttribDivisor;
}

static VKAPI_ATTR void VKAPI_CALL vk_properties2(VkPhysicalDevice device,
                                                 VkPhysicalDeviceProperties2 *out) {
  vk_divisor_properties(vk.properties2, device, out);
}

static VKAPI_ATTR void VKAPI_CALL vk_properties2_khr(VkPhysicalDevice device,
                                                     VkPhysicalDeviceProperties2 *out) {
  vk_divisor_properties(vk.properties2_khr, device, out);
}

// Every queue that draws or computes copies too, and the driver may leave the copy flag
// unsaid (VkQueueFlagBits). Adreno does, and VulkanMod, which asks for the flag, finds no
// queue on it: here it is always said.
static VKAPI_ATTR void VKAPI_CALL vk_queue_families(VkPhysicalDevice device, uint32_t *count,
                                                    VkQueueFamilyProperties *families) {
  vk.queue_families(device, count, families);
  if (count == NULL || families == NULL) return;
  for (uint32_t i = 0; i < *count; i++) {
    if (families[i].queueFlags & (VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT))
      families[i].queueFlags |= VK_QUEUE_TRANSFER_BIT;
  }
}

static PFN_vkVoidFunction vk_device_wrapped(const char *name, PFN_vkVoidFunction real) {
  if (real == NULL) return NULL;
  if (strcmp(name, "vkCreateSwapchainKHR") == 0) {
    vk.create_swapchain = (PFN_vkCreateSwapchainKHR)real;
    return (PFN_vkVoidFunction)vk_create_swapchain;
  }
  if (strcmp(name, "vkDestroySwapchainKHR") == 0) {
    vk.destroy_swapchain = (PFN_vkDestroySwapchainKHR)real;
    return (PFN_vkVoidFunction)vk_destroy_swapchain;
  }
  if (strcmp(name, "vkGetSwapchainImagesKHR") == 0 && vk.draws_on) {
    vk.swapchain_images = (PFN_vkGetSwapchainImagesKHR)real;
    return (PFN_vkVoidFunction)vk_swapchain_images;
  }
  if (strcmp(name, "vkAcquireNextImageKHR") == 0) {
    vk.acquire = (PFN_vkAcquireNextImageKHR)real;
    return (PFN_vkVoidFunction)vk_acquire;
  }
  if (strcmp(name, "vkQueuePresentKHR") == 0) {
    vk.present = (PFN_vkQueuePresentKHR)real;
    return (PFN_vkVoidFunction)vk_present;
  }
  if (strcmp(name, "vkQueueSubmit") == 0) {
    vk.submit = (PFN_vkQueueSubmit)real;
    if (vk.draws_on) return (PFN_vkVoidFunction)vk_submit;
  }
  if (strcmp(name, "vkWaitForFences") == 0 && vk.draws_on) {
    vk.wait_fences = (PFN_vkWaitForFences)real;
    return (PFN_vkVoidFunction)vk_wait_fences;
  }
  return real;
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_get_device_proc(VkDevice device,
                                                                   const char *name) {
  if (name == NULL || vk.device_proc == NULL) return NULL;
  if (strcmp(name, "vkGetDeviceProcAddr") == 0) return (PFN_vkVoidFunction)vk_get_device_proc;
  return vk_device_wrapped(name, vk.device_proc(device, name));
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance,
                                                                      const char *name);

static int vk_load(void) {
  if (vk.instance_proc != NULL) return 1;
  // The system's loader by its name: Android finds the one public library.
  vk.library = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
  if (vk.library == NULL) return 0;
  vk.instance_proc = (PFN_vkGetInstanceProcAddr)dlsym(vk.library, "vkGetInstanceProcAddr");
  if (vk.instance_proc == NULL) {
    dlclose(vk.library);
    vk.library = NULL;
    return 0;
  }
  return 1;
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance,
                                                                      const char *name) {
  if (name == NULL || !vk_load()) return NULL;
  if (strcmp(name, "vkGetInstanceProcAddr") == 0) return (PFN_vkVoidFunction)vkGetInstanceProcAddr;
  PFN_vkVoidFunction real = vk.instance_proc(instance, name);
  if (real == NULL || instance == VK_NULL_HANDLE) return real;
  // The functions that take our surface, or a swapchain on it.
  if (strcmp(name, "vkGetDeviceProcAddr") == 0) {
    vk.device_proc = (PFN_vkGetDeviceProcAddr)real;
    return (PFN_vkVoidFunction)vk_get_device_proc;
  }
  if (strcmp(name, "vkDestroySurfaceKHR") == 0) {
    vk.destroy_surface = (PFN_vkDestroySurfaceKHR)real;
    return (PFN_vkVoidFunction)vk_destroy_surface;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceSupportKHR") == 0) {
    vk.surface_support = (PFN_vkGetPhysicalDeviceSurfaceSupportKHR)real;
    return (PFN_vkVoidFunction)vk_surface_support;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR") == 0) {
    vk.surface_capabilities = (PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR)real;
    return (PFN_vkVoidFunction)vk_surface_capabilities;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceFormatsKHR") == 0) {
    vk.surface_formats = (PFN_vkGetPhysicalDeviceSurfaceFormatsKHR)real;
    return (PFN_vkVoidFunction)vk_surface_formats;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfacePresentModesKHR") == 0) {
    vk.surface_present_modes = (PFN_vkGetPhysicalDeviceSurfacePresentModesKHR)real;
    return (PFN_vkVoidFunction)vk_surface_present_modes;
  }
  if (strcmp(name, "vkEnumerateDeviceExtensionProperties") == 0) {
    vk.device_extensions = (PFN_vkEnumerateDeviceExtensionProperties)real;
    return (PFN_vkVoidFunction)vk_device_extensions;
  }
  if (strcmp(name, "vkGetPhysicalDeviceQueueFamilyProperties") == 0) {
    vk.queue_families = (PFN_vkGetPhysicalDeviceQueueFamilyProperties)real;
    return (PFN_vkVoidFunction)vk_queue_families;
  }
  if (strcmp(name, "vkCreateDevice") == 0) {
    vk.create_device = (PFN_vkCreateDevice)real;
    return (PFN_vkVoidFunction)vk_create_device;
  }
  if (strcmp(name, "vkGetPhysicalDeviceProperties2") == 0) {
    vk.properties2 = (PFN_vkGetPhysicalDeviceProperties2)real;
    return (PFN_vkVoidFunction)vk_properties2;
  }
  if (strcmp(name, "vkGetPhysicalDeviceProperties2KHR") == 0) {
    vk.properties2_khr = (PFN_vkGetPhysicalDeviceProperties2)real;
    return (PFN_vkVoidFunction)vk_properties2_khr;
  }
  return vk_device_wrapped(name, real);
}

EXPORT int gamevulkan_load(void) { return vk_load(); }
EXPORT void gamevulkan_draws_on(void) { vk.draws_on = 1; }

EXPORT const char *const *gamevulkan_extensions(uint32_t *count) {
  static const char *const extensions[] = {"VK_KHR_surface", "VK_KHR_android_surface"};
  if (count) *count = 2;
  return extensions;
}

EXPORT const char *gamevulkan_create_surface(void *instance, void *surface) {
  if (instance == NULL || surface == NULL) return "Parameter 'instance' is invalid";
  if (!vk_load()) return "The phone has no Vulkan driver";
  pthread_mutex_lock(&vk.lock);
  VkInstance vi = (VkInstance)instance;
  if (vk.instance != VK_NULL_HANDLE && vk.instance != vi) {
    // A game that ended its instance and made another (a renderer made again in the same
    // process) starts afresh once nothing of the old one is left: no surface of ours and
    // no swapchain. A retired surface still kept was the old instance's, which may be gone
    // already, so it is let go rather than destroyed through it.
    int left = 0;
    for (int i = 0; i < VK_SURFACES; i++) left |= vk.surfaces[i].used;
    for (int i = 0; i < VK_SWAPCHAINS; i++) left |= vk.swapchains[i].swapchain != VK_NULL_HANDLE;
    if (left) {
      pthread_mutex_unlock(&vk.lock);
      return "One Vulkan instance at a time on the phone";
    }
    memset(vk.retired, 0, sizeof vk.retired);
    vk.instance = VK_NULL_HANDLE;
    vk.create_surface = NULL;
    vk.destroy_surface = NULL;
  }
  // The instance is kept only once a surface is made from it: vk_current makes the
  // surface with vk.instance, so it is set for the try and put back on a refusal.
  VkInstance was_instance = vk.instance;
  PFN_vkCreateAndroidSurfaceKHR was_create = vk.create_surface;
  vk.create_surface =
      (PFN_vkCreateAndroidSurfaceKHR)vk.instance_proc(vi, "vkCreateAndroidSurfaceKHR");
  if (vk.destroy_surface == NULL)
    vk.destroy_surface = (PFN_vkDestroySurfaceKHR)vk.instance_proc(vi, "vkDestroySurfaceKHR");
  vk_surface *s = NULL;
  for (int i = 0; i < VK_SURFACES && s == NULL; i++) {
    if (!vk.surfaces[i].used) s = &vk.surfaces[i];
  }
  if (s == NULL || vk.create_surface == NULL || vk.destroy_surface == NULL) {
    vk.create_surface = was_create;
    pthread_mutex_unlock(&vk.lock);
    return "No Vulkan surface for the game's window";
  }
  s->used = 1;
  vk.instance = vi;
  // The window it starts on: the game's first frame waits for it a little.
  vk_window_there(10);
  if (vk_current(s) == VK_NULL_HANDLE) {
    gamehost_window_release(s->native);
    s->native = NULL;
    s->used = 0;
    vk.instance = was_instance;
    vk.create_surface = was_create;
    pthread_mutex_unlock(&vk.lock);
    return "No Vulkan surface for the game's window";
  }
  *(VkSurfaceKHR *)surface = (VkSurfaceKHR)(uintptr_t)s;
  pthread_mutex_unlock(&vk.lock);
  return NULL;
}

EXPORT void gamevulkan_destroy_surface(void *instance, uint64_t surface, const void *allocator) {
  vk_destroy_surface((VkInstance)instance, (VkSurfaceKHR)(uintptr_t)surface,
                     (const VkAllocationCallbacks *)allocator);
}
