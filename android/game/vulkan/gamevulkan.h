// What libgamevulkan.so (vulkan.c) gives the two window stand-ins (android/game/sdl and
// android/game/glfw). LWJGL takes its Vulkan functions from the same library
// (org.lwjgl.vulkan.libname, GameActivity.kt).

#ifndef LAUNCHER_GAMEVULKAN_H
#define LAUNCHER_GAMEVULKAN_H

#define VK_USE_PLATFORM_ANDROID_KHR 1
#include <stdint.h>
#include <vulkan/vulkan.h>

// Loads the phone's own driver: 0 when it has none.
int gamevulkan_load(void);

// The library's own vkGetInstanceProcAddr (vulkan.h declares it) is the driver's, with the
// functions that take the game's surface or a swapchain on it replaced.

// The instance extensions a surface needs.
const char *const *gamevulkan_extensions(uint32_t *count);

// Makes the game's surface (a VkSurfaceKHR at `surface`) on whatever window the activity
// has now: NULL, or why it could not.
const char *gamevulkan_create_surface(void *instance, void *surface);
void gamevulkan_destroy_surface(void *instance, uint64_t surface, const void *allocator);

// For a game that draws on after an image it could not acquire (vk.draws_on in
// gamevulkan.c): asked once, before its first frame.
void gamevulkan_draws_on(void);

#endif
