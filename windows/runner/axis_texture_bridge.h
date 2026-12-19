#ifndef RUNNER_AXIS_TEXTURE_BRIDGE_H_
#define RUNNER_AXIS_TEXTURE_BRIDGE_H_

#include <flutter_plugin_registrar.h>
#include <flutter_texture_registrar.h>

#include <atomic>
#include <cstdint>
#include <mutex>

// Bridges zero-readback DXGI shared texture handles produced by cnc_engine.dll
// directly into Flutter's ANGLE/D3D11 compositor via GpuSurfaceTexture.
class AxisTextureBridge {
 public:
  explicit AxisTextureBridge(FlutterDesktopPluginRegistrarRef registrar);
  ~AxisTextureBridge();

  AxisTextureBridge(const AxisTextureBridge&) = delete;
  AxisTextureBridge& operator=(const AxisTextureBridge&) = delete;

  int64_t main_texture_id() const { return main_id_; }
  int64_t detail_texture_id() const { return detail_id_; }

  void Present(uintptr_t main_handle,
               uintptr_t detail_handle,
               uint32_t width,
               uint32_t height,
               bool has_detail);

 private:
  struct Channel {
    FlutterDesktopGpuSurfaceDescriptor descs[2]{};
    std::atomic<int> active{0};
    std::atomic<bool> ready{false};
  };

  static const FlutterDesktopGpuSurfaceDescriptor* ObtainMain(
      size_t width,
      size_t height,
      void* user_data);
  static const FlutterDesktopGpuSurfaceDescriptor* ObtainDetail(
      size_t width,
      size_t height,
      void* user_data);

  FlutterDesktopTextureRegistrarRef registrar_ = nullptr;
  int64_t main_id_ = -1;
  int64_t detail_id_ = -1;
  Channel main_ch_;
  Channel detail_ch_;
};

extern "C" {
__declspec(dllexport) int64_t axis_texture_main_id();
__declspec(dllexport) int64_t axis_texture_detail_id();
__declspec(dllexport) void axis_texture_present(uintptr_t main_handle,
                                                uintptr_t detail_handle,
                                                uint32_t width,
                                                uint32_t height,
                                                uint32_t has_detail);
}

#endif  // RUNNER_AXIS_TEXTURE_BRIDGE_H_
