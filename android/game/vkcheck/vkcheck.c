// What the phone's own Vulkan driver offers, for the launcher's choice of how a 26.2+ game
// draws. One call from the launcher's process
// (VulkanCheck.kt): an instance without a window on the system's libvulkan.so, the first
// physical device's properties, the device extensions and features Minecraft asks for, and
// nothing else. The answer is a short JSON object of fixed keys; the driver's own strings
// go through as printable ASCII, cut short, and the core checks every value again.

#define VK_USE_PLATFORM_ANDROID_KHR 1
#include <dlfcn.h>
#include <jni.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

#define EXPORT __attribute__((visibility("default")))

// The extensions the game names (26.2 to 26.4, VulkanFeatureSets), by name.
static const char *const EXTENSIONS[] = {
    "VK_KHR_swapchain",          "VK_KHR_synchronization2", "VK_EXT_vertex_attribute_divisor",
    "VK_KHR_dynamic_rendering",  "VK_KHR_push_descriptor",  "VK_KHR_portability_subset",
    // The divisor's promoted twin, which the SDL3 stand-in hands the game under the EXT name.
    "VK_KHR_vertex_attribute_divisor",
};
#define EXTENSION_COUNT (sizeof EXTENSIONS / sizeof EXTENSIONS[0])

typedef struct {
  char text[2048];
  size_t used;
  bool full;
} out;

static void put(out *o, const char *format, ...) {
  if (o->full) return;
  va_list args;
  va_start(args, format);
  int n = vsnprintf(o->text + o->used, sizeof o->text - o->used, format, args);
  va_end(args);
  if (n < 0 || (size_t)n >= sizeof o->text - o->used) {
    o->full = true;
    return;
  }
  o->used += (size_t)n;
}

// A driver's string as printable ASCII without quotes or backslashes, at most 96 long.
static void put_text(out *o, const char *key, const char *value, size_t size) {
  char clean[97];
  size_t n = 0;
  for (size_t i = 0; i < size && value[i] != '\0' && n < sizeof clean - 1; i++) {
    char c = value[i];
    if (c >= ' ' && c <= '~' && c != '"' && c != '\\') clean[n++] = c;
  }
  clean[n] = '\0';
  put(o, ",\"%s\":\"%s\"", key, clean);
}

static void check(out *o) {
  void *library = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
  if (library == NULL) {
    put(o, "{\"result\":\"no_loader\"}");
    return;
  }
  PFN_vkGetInstanceProcAddr gipa =
      (PFN_vkGetInstanceProcAddr)dlsym(library, "vkGetInstanceProcAddr");
  PFN_vkCreateInstance create_instance =
      gipa ? (PFN_vkCreateInstance)gipa(VK_NULL_HANDLE, "vkCreateInstance") : NULL;
  PFN_vkEnumerateInstanceVersion instance_version =
      gipa ? (PFN_vkEnumerateInstanceVersion)gipa(VK_NULL_HANDLE, "vkEnumerateInstanceVersion")
           : NULL;
  if (create_instance == NULL) {
    put(o, "{\"result\":\"no_loader\"}");
    dlclose(library);
    return;
  }
  uint32_t loader = VK_API_VERSION_1_0;
  if (instance_version != NULL) instance_version(&loader);
  VkApplicationInfo app = {
      .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
      .pApplicationName = "launcher check",
      .apiVersion = loader >= VK_API_VERSION_1_2 ? VK_API_VERSION_1_2 : VK_API_VERSION_1_1,
  };
  VkInstanceCreateInfo info = {
      .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
      .pApplicationInfo = &app,
  };
  VkInstance instance = VK_NULL_HANDLE;
  if (loader < VK_API_VERSION_1_1 || create_instance(&info, NULL, &instance) != VK_SUCCESS) {
    put(o, "{\"result\":\"no_instance\",\"loader\":%u}", loader);
    dlclose(library);
    return;
  }
  PFN_vkDestroyInstance destroy_instance =
      (PFN_vkDestroyInstance)gipa(instance, "vkDestroyInstance");
  PFN_vkEnumeratePhysicalDevices devices =
      (PFN_vkEnumeratePhysicalDevices)gipa(instance, "vkEnumeratePhysicalDevices");
  PFN_vkGetPhysicalDeviceProperties2 properties2 =
      (PFN_vkGetPhysicalDeviceProperties2)gipa(instance, "vkGetPhysicalDeviceProperties2");
  PFN_vkGetPhysicalDeviceFeatures2 features2 =
      (PFN_vkGetPhysicalDeviceFeatures2)gipa(instance, "vkGetPhysicalDeviceFeatures2");
  PFN_vkEnumerateDeviceExtensionProperties extensions =
      (PFN_vkEnumerateDeviceExtensionProperties)gipa(instance,
                                                     "vkEnumerateDeviceExtensionProperties");
  VkPhysicalDevice device = VK_NULL_HANDLE;
  uint32_t count = 1;
  VkResult listed = devices ? devices(instance, &count, &device) : VK_ERROR_INITIALIZATION_FAILED;
  if ((listed != VK_SUCCESS && listed != VK_INCOMPLETE) || count == 0 || device == VK_NULL_HANDLE ||
      properties2 == NULL || features2 == NULL || extensions == NULL) {
    put(o, "{\"result\":\"no_device\",\"loader\":%u}", loader);
    if (destroy_instance) destroy_instance(instance, NULL);
    dlclose(library);
    return;
  }

  VkPhysicalDeviceDriverProperties driver = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRIVER_PROPERTIES};
  VkPhysicalDeviceProperties2 properties = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2};
  VkPhysicalDeviceProperties plain;
  properties2(device, &properties);
  plain = properties.properties;
  // The driver's own name and build only where the device has Vulkan 1.2 (or the
  // extension): an older driver may not fill the struct.
  bool has[EXTENSION_COUNT] = {false};
  bool driver_properties = plain.apiVersion >= VK_API_VERSION_1_2;
  uint32_t total = 0;
  if (extensions(device, NULL, &total, NULL) == VK_SUCCESS && total > 0 && total <= 1024) {
    VkExtensionProperties *list = calloc(total, sizeof *list);
    uint32_t got = total;
    VkResult r = list ? extensions(device, NULL, &got, list) : VK_ERROR_OUT_OF_HOST_MEMORY;
    if ((r == VK_SUCCESS || r == VK_INCOMPLETE) && got <= total) {
      for (uint32_t i = 0; i < got; i++) {
        for (size_t k = 0; k < EXTENSION_COUNT; k++) {
          if (strncmp(list[i].extensionName, EXTENSIONS[k], VK_MAX_EXTENSION_NAME_SIZE) == 0)
            has[k] = true;
        }
        if (strncmp(list[i].extensionName, "VK_KHR_driver_properties",
                    VK_MAX_EXTENSION_NAME_SIZE) == 0)
          driver_properties = true;
      }
    }
    free(list);
  }
  if (driver_properties) {
    properties.pNext = &driver;
    properties2(device, &properties);
  }

  // The features, each struct only where the device has it: Vulkan 1.1 and 1.2 by
  // version, the others by their extension (or Vulkan 1.3, for the two that joined it).
  VkPhysicalDeviceVulkan11Features v11 = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES};
  VkPhysicalDeviceVulkan12Features v12 = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES};
  VkPhysicalDeviceSynchronization2Features sync2 = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES};
  VkPhysicalDeviceDynamicRenderingFeatures rendering = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES};
  VkPhysicalDeviceVertexAttributeDivisorFeaturesEXT divisor = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_ATTRIBUTE_DIVISOR_FEATURES_EXT};
  VkPhysicalDeviceFeatures2 features = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
  void **next = &features.pNext;
  bool v12_ok = plain.apiVersion >= VK_API_VERSION_1_2;
  bool v13 = plain.apiVersion >= VK_API_VERSION_1_3;
  if (v12_ok) {
    *next = &v11;
    next = &v11.pNext;
    *next = &v12;
    next = &v12.pNext;
  }
  if (has[1] || v13) {
    *next = &sync2;
    next = &sync2.pNext;
  }
  if (has[3] || v13) {
    *next = &rendering;
    next = &rendering.pNext;
  }
  bool divisor_there = has[2] || has[6];
  if (divisor_there) {
    *next = &divisor;
    next = &divisor.pNext;
  }
  features2(device, &features);

  put(o, "{\"result\":\"ok\",\"loader\":%u,\"api\":%u,\"vendor\":%u,\"device\":%u,\"driver\":%u",
      loader, plain.apiVersion, plain.vendorID, plain.deviceID, plain.driverVersion);
  put_text(o, "name", plain.deviceName, sizeof plain.deviceName);
  if (driver_properties) {
    put(o, ",\"driverId\":%u", (unsigned)driver.driverID);
    put_text(o, "driverName", driver.driverName, sizeof driver.driverName);
    put_text(o, "driverInfo", driver.driverInfo, sizeof driver.driverInfo);
  }
  put(o, ",\"extensions\":[");
  bool first = true;
  for (size_t k = 0; k < EXTENSION_COUNT; k++) {
    if (!has[k]) continue;
    put(o, "%s\"%s\"", first ? "" : ",", EXTENSIONS[k]);
    first = false;
  }
  put(o, "],\"features\":{");
  put(o, "\"multiDrawIndirect\":%s", features.features.multiDrawIndirect ? "true" : "false");
  put(o, ",\"drawIndirectFirstInstance\":%s",
      features.features.drawIndirectFirstInstance ? "true" : "false");
  put(o, ",\"samplerAnisotropy\":%s", features.features.samplerAnisotropy ? "true" : "false");
  if (v12_ok) {
    put(o, ",\"shaderDrawParameters\":%s", v11.shaderDrawParameters ? "true" : "false");
    put(o, ",\"timelineSemaphore\":%s", v12.timelineSemaphore ? "true" : "false");
    put(o, ",\"hostQueryReset\":%s", v12.hostQueryReset ? "true" : "false");
  }
  if (has[1] || v13) put(o, ",\"synchronization2\":%s", sync2.synchronization2 ? "true" : "false");
  if (has[3] || v13)
    put(o, ",\"dynamicRendering\":%s", rendering.dynamicRendering ? "true" : "false");
  if (divisor_there)
    put(o, ",\"vertexAttributeInstanceRateDivisor\":%s",
        divisor.vertexAttributeInstanceRateDivisor ? "true" : "false");
  put(o, "}}");
  if (destroy_instance) destroy_instance(instance, NULL);
  dlclose(library);
}

EXPORT JNIEXPORT jstring JNICALL Java_to_fenek_launcher_game_VulkanCheck_read(JNIEnv *env,
                                                                        jclass type) {
  (void)type;
  // On this call's own stack: two reads at once (a slow driver and a second ask) never
  // write into one answer. VulkanCheck.kt runs one read at a time as well.
  out o;
  memset(&o, 0, sizeof o);
  check(&o);
  if (o.full) {
    memset(&o, 0, sizeof o);
    put(&o, "{\"result\":\"too_long\"}");
  }
  return (*env)->NewStringUTF(env, o.text);
}
