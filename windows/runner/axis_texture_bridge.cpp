#include "axis_texture_bridge.h"

#include <cstring>

namespace {
std::mutex g_bridge_mutex;
AxisTextureBridge* g_bridge = nullptr;
}  // namespace

AxisTextureBridge::AxisTextureBridge(
    FlutterDesktopPluginRegistrarRef registrar) {
  if (!registrar) return;
  registrar_ = FlutterDesktopRegistrarGetTextureRegistrar(registrar);
  if (!registrar_) return;

  FlutterDesktopTextureInfo main_info{};
  main_info.type = kFlutterDesktopGpuSurfaceTexture;
  main_info.gpu_surface_config.struct_size =
      sizeof(FlutterDesktopGpuSurfaceTextureConfig);
  main_info.gpu_surface_config.type =
      kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle;
  main_info.gpu_surface_config.callback = &AxisTextureBridge::ObtainMain;
  main_info.gpu_surface_config.user_data = this;
  main_id_ = FlutterDesktopTextureRegistrarRegisterExternalTexture(registrar_,
                                                                   &main_info);

  FlutterDesktopTextureInfo detail_info{};
  detail_info.type = kFlutterDesktopGpuSurfaceTexture;
  detail_info.gpu_surface_config.struct_size =
      sizeof(FlutterDesktopGpuSurfaceTextureConfig);
  detail_info.gpu_surface_config.type =
      kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle;
  detail_info.gpu_surface_config.callback = &AxisTextureBridge::ObtainDetail;
  detail_info.gpu_surface_config.user_data = this;
  detail_id_ = FlutterDesktopTextureRegistrarRegisterExternalTexture(
      registrar_, &detail_info);

  std::lock_guard<std::mutex> lock(g_bridge_mutex);
  g_bridge = this;
}

AxisTextureBridge::~AxisTextureBridge() {
  {
    std::lock_guard<std::mutex> lock(g_bridge_mutex);
    if (g_bridge == this) {
      g_bridge = nullptr;
    }
  }
  if (registrar_) {
    if (main_id_ >= 0) {
      FlutterDesktopTextureRegistrarUnregisterExternalTexture(
          registrar_, main_id_, nullptr, nullptr);
    }
    if (detail_id_ >= 0) {
      FlutterDesktopTextureRegistrarUnregisterExternalTexture(
          registrar_, detail_id_, nullptr, nullptr);
    }
  }
}

void AxisTextureBridge::Present(uintptr_t main_handle,
                                uintptr_t detail_handle,
                                uint32_t width,
                                uint32_t height,
                                bool has_detail) {
  if (!registrar_) return;
  if (main_id_ >= 0 && main_handle != 0 && width > 0 && height > 0) {
    int next = 1 - main_ch_.active.load(std::memory_order_relaxed);
    auto& d = main_ch_.descs[next];
    std::memset(&d, 0, sizeof(d));
    d.struct_size = sizeof(FlutterDesktopGpuSurfaceDescriptor);
    d.handle = reinterpret_cast<void*>(main_handle);
    d.width = width;
    d.height = height;
    d.visible_width = width;
    d.visible_height = height;
    d.format = kFlutterDesktopPixelFormatBGRA8888;
    main_ch_.active.store(next, std::memory_order_release);
    main_ch_.ready.store(true, std::memory_order_release);
    FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(registrar_,
                                                                    main_id_);
  }
  if (has_detail && detail_id_ >= 0 && detail_handle != 0) {
    int next = 1 - detail_ch_.active.load(std::memory_order_relaxed);
    auto& d = detail_ch_.descs[next];
    std::memset(&d, 0, sizeof(d));
    d.struct_size = sizeof(FlutterDesktopGpuSurfaceDescriptor);
    d.handle = reinterpret_cast<void*>(detail_handle);
    d.width = 384;
    d.height = 216;
    d.visible_width = 384;
    d.visible_height = 216;
    d.format = kFlutterDesktopPixelFormatBGRA8888;
    detail_ch_.active.store(next, std::memory_order_release);
    detail_ch_.ready.store(true, std::memory_order_release);
    FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(registrar_,
                                                                    detail_id_);
  }
}

const FlutterDesktopGpuSurfaceDescriptor* AxisTextureBridge::ObtainMain(
    size_t /*width*/,
    size_t /*height*/,
    void* user_data) {
  auto* self = static_cast<AxisTextureBridge*>(user_data);
  if (!self || !self->main_ch_.ready.load(std::memory_order_acquire)) {
    return nullptr;
  }
  int idx = self->main_ch_.active.load(std::memory_order_acquire);
  return &self->main_ch_.descs[idx];
}

const FlutterDesktopGpuSurfaceDescriptor* AxisTextureBridge::ObtainDetail(
    size_t /*width*/,
    size_t /*height*/,
    void* user_data) {
  auto* self = static_cast<AxisTextureBridge*>(user_data);
  if (!self || !self->detail_ch_.ready.load(std::memory_order_acquire)) {
    return nullptr;
  }
  int idx = self->detail_ch_.active.load(std::memory_order_acquire);
  return &self->detail_ch_.descs[idx];
}

extern "C" {

int64_t axis_texture_main_id() {
  std::lock_guard<std::mutex> lock(g_bridge_mutex);
  return g_bridge ? g_bridge->main_texture_id() : -1;
}

int64_t axis_texture_detail_id() {
  std::lock_guard<std::mutex> lock(g_bridge_mutex);
  return g_bridge ? g_bridge->detail_texture_id() : -1;
}

void axis_texture_present(uintptr_t main_handle,
                          uintptr_t detail_handle,
                          uint32_t width,
                          uint32_t height,
                          uint32_t has_detail) {
  std::lock_guard<std::mutex> lock(g_bridge_mutex);
  if (g_bridge) {
    g_bridge->Present(main_handle, detail_handle, width, height,
                      has_detail != 0);
  }
}

}  // extern "C"
