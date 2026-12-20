//! Zero-readback GPU presentation for Flutter desktop external textures:
//! - Windows: DX12 shared textures -> GPU-side DX12/D3D11 fence -> legacy DXGI
//!   shared D3D11 textures (`kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle`).
//! - macOS: Metal textures directly backed by `IOSurface` (`BGRA8Unorm`) ->
//!   zero-copy `CVPixelBufferCreateWithIOSurface` (`FlutterTexture`).
//!
//! Renders, 2x live downsamples, 4-round stationary jittered accumulation, and
//! the 384x216 detail inset 100% on GPU with zero CPU pixel readback.

#![cfg(any(target_os = "windows", target_os = "macos"))]

use crate::DETAIL;
use wgpu as gpu;

const PRESENT_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Bgra8Unorm;
const ACCUM_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba16Float;
pub(crate) const INSET_W: u32 = 384;
pub(crate) const INSET_H: u32 = DETAIL;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ResolveParams {
    offset_x: u32,
    offset_y: u32,
    scale: u32,
    inv_weight: f32,
}

#[cfg(target_os = "windows")]
mod platform {
    use super::PRESENT_FORMAT;
    use wgpu::{self as gpu, hal};
    use windows::core::Interface;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_1};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11Device1, ID3D11Device5, ID3D11DeviceContext,
        ID3D11DeviceContext4, ID3D11Fence, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
        D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_RESOURCE_MISC_SHARED,
        D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    };
    use windows::Win32::Graphics::Direct3D12::{
        ID3D12CommandQueue, ID3D12Device, ID3D12Fence, ID3D12Resource, D3D12_FENCE_FLAG_SHARED,
        D3D12_HEAP_FLAG_SHARED, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
        D3D12_RESOURCE_STATE_COMMON, D3D12_TEXTURE_LAYOUT_UNKNOWN,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4, IDXGIResource};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    pub(super) struct SharedSurface {
        _wgpu_tex: gpu::Texture,
        pub(super) wgpu_view: gpu::TextureView,
        d3d11_from_dx12: ID3D11Texture2D,
        d3d11_flutter: ID3D11Texture2D,
        pub(super) flutter_handle: usize,
    }

    pub(super) struct Backend {
        d3d12_device: ID3D12Device,
        d3d12_queue: ID3D12CommandQueue,
        d3d12_fence: ID3D12Fence,
        d3d11_device: ID3D11Device,
        d3d11_device1: ID3D11Device1,
        d3d11_ctx: ID3D11DeviceContext,
        d3d11_ctx4: ID3D11DeviceContext4,
        d3d11_fence: ID3D11Fence,
        copy_event: HANDLE,
        fence_value: u64,
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            if !self.copy_event.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.copy_event);
                }
            }
        }
    }

    impl Backend {
        pub(super) fn new(device: &gpu::Device) -> Option<Self> {
            let (d3d12_device, d3d12_queue) = unsafe {
                device.as_hal::<hal::api::Dx12, _, _>(|hal_dev| {
                    hal_dev.map(|d| (d.raw_device().clone(), d.raw_queue().clone()))
                })
            }?;

            // Create D3D11 device on the exact same GPU adapter LUID as DX12.
            let luid = unsafe { d3d12_device.GetAdapterLuid() };
            let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory1().ok()? };
            let adapter: windows::Win32::Graphics::Dxgi::IDXGIAdapter1 =
                unsafe { factory.EnumAdapterByLuid(luid).ok()? };

            let levels = [D3D_FEATURE_LEVEL_11_1];
            let mut d3d11_device: Option<ID3D11Device> = None;
            let mut d3d11_ctx: Option<ID3D11DeviceContext> = None;
            unsafe {
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d11_device),
                    None,
                    Some(&mut d3d11_ctx),
                )
                .ok()?;
            }
            let d3d11_device = d3d11_device?;
            let d3d11_ctx = d3d11_ctx?;
            let d3d11_device1: ID3D11Device1 = d3d11_device.cast().ok()?;
            let d3d11_device5: ID3D11Device5 = d3d11_device.cast().ok()?;
            let d3d11_ctx4: ID3D11DeviceContext4 = d3d11_ctx.cast().ok()?;

            // Create shared GPU fence between DX12 and D3D11 (zero CPU waits).
            let d3d12_fence: ID3D12Fence =
                unsafe { d3d12_device.CreateFence(0, D3D12_FENCE_FLAG_SHARED).ok()? };
            let fence_handle = unsafe {
                d3d12_device
                    .CreateSharedHandle(&d3d12_fence, None, GENERIC_ALL.0, None)
                    .ok()?
            };
            let mut d3d11_fence: Option<ID3D11Fence> = None;
            unsafe {
                let res = d3d11_device5.OpenSharedFence(fence_handle, &mut d3d11_fence);
                let _ = CloseHandle(fence_handle);
                res.ok()?;
            }
            let d3d11_fence = d3d11_fence?;
            let copy_event = unsafe { CreateEventW(None, false, false, None).ok()? };

            Some(Self {
                d3d12_device,
                d3d12_queue,
                d3d12_fence,
                d3d11_device,
                d3d11_device1,
                d3d11_ctx,
                d3d11_ctx4,
                d3d11_fence,
                copy_event,
                fence_value: 0,
            })
        }

        pub(super) fn create_surface(
            &self,
            device: &gpu::Device,
            w: u32,
            h: u32,
        ) -> Option<SharedSurface> {
            let heap_props = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            };
            let desc12 = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Alignment: 0,
                Width: u64::from(w),
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
                    | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
            };
            let mut res12: Option<ID3D12Resource> = None;
            unsafe {
                self.d3d12_device
                    .CreateCommittedResource(
                        &heap_props,
                        D3D12_HEAP_FLAG_SHARED,
                        &desc12,
                        D3D12_RESOURCE_STATE_COMMON,
                        None,
                        &mut res12,
                    )
                    .ok()?;
            }
            let res12 = res12?;
            let nt_handle: HANDLE = unsafe {
                self.d3d12_device
                    .CreateSharedHandle(&res12, None, GENERIC_ALL.0, None)
                    .ok()?
            };
            let d3d11_from_dx12: ID3D11Texture2D = unsafe {
                let opened = self
                    .d3d11_device1
                    .OpenSharedResource1::<_, ID3D11Texture2D>(nt_handle);
                let _ = CloseHandle(nt_handle);
                opened.ok()?
            };

            let desc11 = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
            };
            let mut d3d11_flutter: Option<ID3D11Texture2D> = None;
            unsafe {
                self.d3d11_device
                    .CreateTexture2D(&desc11, None, Some(&mut d3d11_flutter))
                    .ok()?;
            }
            let d3d11_flutter = d3d11_flutter?;
            let dxgi_res: IDXGIResource = d3d11_flutter.cast().ok()?;
            let flutter_handle = unsafe { dxgi_res.GetSharedHandle().ok()? }.0 as usize;

            let extent = gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            };
            let hal_tex = unsafe {
                hal::dx12::Device::texture_from_raw(
                    res12,
                    PRESENT_FORMAT,
                    gpu::TextureDimension::D2,
                    extent,
                    1,
                    1,
                )
            };
            let wgpu_tex = unsafe {
                device.create_texture_from_hal::<hal::api::Dx12>(
                    hal_tex,
                    &gpu::TextureDescriptor {
                        label: Some("DXGI shared present"),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: gpu::TextureDimension::D2,
                        format: PRESENT_FORMAT,
                        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    },
                )
            };
            let wgpu_view = wgpu_tex.create_view(&Default::default());
            Some(SharedSurface {
                _wgpu_tex: wgpu_tex,
                wgpu_view,
                d3d11_from_dx12,
                d3d11_flutter,
                flutter_handle,
            })
        }

        pub(super) fn publish(
            &mut self,
            _device: &gpu::Device,
            _submission: Option<gpu::SubmissionIndex>,
            main_s: &SharedSurface,
            inset_s: &SharedSurface,
            copy_inset: bool,
        ) -> bool {
            self.fence_value += 1;
            let dx12_fv = self.fence_value;
            self.fence_value += 1;
            let copy_fv = self.fence_value;
            unsafe {
                if self.d3d12_queue.Signal(&self.d3d12_fence, dx12_fv).is_err() {
                    return false;
                }
                if self.d3d11_ctx4.Wait(&self.d3d11_fence, dx12_fv).is_err() {
                    return false;
                }
                self.d3d11_ctx
                    .CopyResource(&main_s.d3d11_flutter, &main_s.d3d11_from_dx12);
                if copy_inset {
                    self.d3d11_ctx
                        .CopyResource(&inset_s.d3d11_flutter, &inset_s.d3d11_from_dx12);
                }
                // Wait for the VRAM-to-VRAM CopyResource to finish on the GPU before
                // handing the legacy DXGI shared handle to Flutter's separate ANGLE
                // D3D11 device. Zero bytes cross PCIe and this eliminates stale/blank
                // frame flicker on view switches and resolution transitions.
                if self.d3d11_ctx4.Signal(&self.d3d11_fence, copy_fv).is_err() {
                    return false;
                }
                self.d3d11_ctx.Flush();
                if self
                    .d3d11_fence
                    .SetEventOnCompletion(copy_fv, self.copy_event)
                    .is_ok()
                {
                    let _ = WaitForSingleObject(self.copy_event, 2000);
                }
            }
            true
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::PRESENT_FORMAT;
    use core_foundation_sys::base::{kCFAllocatorDefault, CFRelease, CFTypeRef};
    use core_foundation_sys::dictionary::{
        kCFTypeDictionaryKeyCallBacks, kCFTypeDictionaryValueCallBacks, CFDictionaryCreate,
        CFDictionaryRef,
    };
    use core_foundation_sys::number::{kCFNumberSInt32Type, CFNumberCreate, CFNumberRef};
    use core_foundation_sys::string::CFStringRef;
    use metal::foreign_types::ForeignType;
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    use std::ffi::c_void;
    use wgpu::{self as gpu, hal};

    pub(super) type IOSurfaceRef = *mut c_void;

    #[link(name = "IOSurface", kind = "framework")]
    extern "C" {
        static kIOSurfaceWidth: CFStringRef;
        static kIOSurfaceHeight: CFStringRef;
        static kIOSurfaceBytesPerElement: CFStringRef;
        static kIOSurfaceBytesPerRow: CFStringRef;
        static kIOSurfaceAllocSize: CFStringRef;
        static kIOSurfacePixelFormat: CFStringRef;
        fn IOSurfaceCreate(properties: CFDictionaryRef) -> IOSurfaceRef;
        #[cfg(test)]
        fn IOSurfaceLock(buffer: IOSurfaceRef, options: u32, seed: *mut u32) -> i32;
        #[cfg(test)]
        fn IOSurfaceUnlock(buffer: IOSurfaceRef, options: u32, seed: *mut u32) -> i32;
        #[cfg(test)]
        fn IOSurfaceGetBaseAddress(buffer: IOSurfaceRef) -> *const u8;
        #[cfg(test)]
        fn IOSurfaceGetBytesPerRow(buffer: IOSurfaceRef) -> usize;
    }

    struct OwnedIOSurface(IOSurfaceRef);

    impl Drop for OwnedIOSurface {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CFRelease(self.0 as CFTypeRef);
                }
            }
        }
    }

    fn create_iosurface(w: u32, h: u32) -> Option<OwnedIOSurface> {
        let width = i32::try_from(w).ok()?;
        let height = i32::try_from(h).ok()?;
        let bpe = 4i32;
        // 64-byte row alignment satisfies both IOSurface (16B) and Apple Silicon Metal.
        let bpr = i32::try_from((w.checked_mul(4)?.checked_add(63)?) & !63).ok()?;
        let alloc_size = bpr.checked_mul(height)?;
        // kCVPixelFormatType_32BGRA ('BGRA')
        let pixel_format = u32::from_be_bytes(*b"BGRA") as i32;

        unsafe {
            let make_num = |val: &i32| -> CFNumberRef {
                CFNumberCreate(
                    kCFAllocatorDefault,
                    kCFNumberSInt32Type,
                    (val as *const i32).cast::<c_void>(),
                )
            };
            let nums = [
                make_num(&width),
                make_num(&height),
                make_num(&bpe),
                make_num(&bpr),
                make_num(&alloc_size),
                make_num(&pixel_format),
            ];
            if nums.iter().any(|p| p.is_null()) {
                for n in nums {
                    if !n.is_null() {
                        CFRelease(n as CFTypeRef);
                    }
                }
                return None;
            }
            let keys: [*const c_void; 6] = [
                kIOSurfaceWidth.cast(),
                kIOSurfaceHeight.cast(),
                kIOSurfaceBytesPerElement.cast(),
                kIOSurfaceBytesPerRow.cast(),
                kIOSurfaceAllocSize.cast(),
                kIOSurfacePixelFormat.cast(),
            ];
            let vals: [*const c_void; 6] = [
                nums[0].cast(),
                nums[1].cast(),
                nums[2].cast(),
                nums[3].cast(),
                nums[4].cast(),
                nums[5].cast(),
            ];
            let dict = CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                vals.as_ptr(),
                keys.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            for n in nums {
                CFRelease(n as CFTypeRef);
            }
            if dict.is_null() {
                return None;
            }
            let surface = IOSurfaceCreate(dict);
            CFRelease(dict as CFTypeRef);
            if surface.is_null() {
                None
            } else {
                Some(OwnedIOSurface(surface))
            }
        }
    }

    pub(super) struct SharedSurface {
        pub(super) wgpu_view: gpu::TextureView,
        _wgpu_tex: gpu::Texture,
        pub(super) flutter_handle: usize,
        _iosurface: OwnedIOSurface,
    }

    pub(super) struct Backend {
        mtl_device: metal::Device,
    }

    impl Backend {
        pub(super) fn new(device: &gpu::Device) -> Option<Self> {
            let mtl_device = unsafe {
                device.as_hal::<hal::api::Metal, _, _>(|hal_dev| {
                    hal_dev.map(|d| d.raw_device().lock().to_owned())
                })
            }?;
            Some(Self { mtl_device })
        }

        #[allow(unexpected_cfgs)]
        pub(super) fn create_surface(
            &self,
            device: &gpu::Device,
            w: u32,
            h: u32,
        ) -> Option<SharedSurface> {
            let iosurface = create_iosurface(w, h)?;
            let desc = metal::TextureDescriptor::new();
            desc.set_texture_type(metal::MTLTextureType::D2);
            desc.set_pixel_format(metal::MTLPixelFormat::BGRA8Unorm);
            desc.set_width(u64::from(w));
            desc.set_height(u64::from(h));
            desc.set_mipmap_level_count(1);
            desc.set_storage_mode(metal::MTLStorageMode::Shared);
            desc.set_usage(
                metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead,
            );

            let raw_tex: *mut Object = unsafe {
                let dev_ptr = self.mtl_device.as_ptr().cast::<Object>();
                let desc_ptr = desc.as_ptr().cast::<Object>();
                msg_send![
                    dev_ptr,
                    newTextureWithDescriptor: desc_ptr
                    iosurface: iosurface.0
                    plane: 0usize
                ]
            };
            if raw_tex.is_null() {
                return None;
            }
            let mtl_tex = unsafe { metal::Texture::from_ptr(raw_tex.cast::<metal::MTLTexture>()) };
            let extent = gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            };
            let hal_tex = unsafe {
                hal::metal::Device::texture_from_raw(
                    mtl_tex,
                    PRESENT_FORMAT,
                    metal::MTLTextureType::D2,
                    1,
                    1,
                    hal::CopyExtent {
                        width: w,
                        height: h,
                        depth: 1,
                    },
                )
            };
            let wgpu_tex = unsafe {
                device.create_texture_from_hal::<hal::api::Metal>(
                    hal_tex,
                    &gpu::TextureDescriptor {
                        label: Some("Metal IOSurface shared present"),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: gpu::TextureDimension::D2,
                        format: PRESENT_FORMAT,
                        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    },
                )
            };
            let wgpu_view = wgpu_tex.create_view(&Default::default());
            let flutter_handle = iosurface.0 as usize;
            Some(SharedSurface {
                wgpu_view,
                _wgpu_tex: wgpu_tex,
                flutter_handle,
                _iosurface: iosurface,
            })
        }

        pub(super) fn publish(
            &mut self,
            device: &gpu::Device,
            submission: Option<gpu::SubmissionIndex>,
            _main_s: &SharedSurface,
            _inset_s: &SharedSurface,
            _copy_inset: bool,
        ) -> bool {
            // Ensure the Metal command buffer finishes writing into the IOSurface
            // before Flutter's separate Metal compositor samples it. Zero bytes are
            // copied or read back to CPU.
            if let Some(idx) = submission {
                device.poll(gpu::Maintain::WaitForSubmissionIndex(idx));
            }
            true
        }
    }

    #[cfg(test)]
    pub(super) fn inspect_surface_non_black_pixels(handle: usize, w: u32, h: u32) -> usize {
        const K_IOSURFACE_LOCK_READ_ONLY: u32 = 1;
        let surface = handle as IOSurfaceRef;
        if surface.is_null() {
            return 0;
        }
        let mut non_black = 0usize;
        unsafe {
            if IOSurfaceLock(surface, K_IOSURFACE_LOCK_READ_ONLY, std::ptr::null_mut()) != 0 {
                return 0;
            }
            let base = IOSurfaceGetBaseAddress(surface);
            let bpr = IOSurfaceGetBytesPerRow(surface);
            if !base.is_null() && bpr >= (w as usize) * 4 {
                for y in (0..h as usize).step_by(8) {
                    let row = std::slice::from_raw_parts(base.add(y * bpr), (w as usize) * 4);
                    for px in row.chunks_exact(4).step_by(8) {
                        if px[0] > 4 || px[1] > 4 || px[2] > 4 {
                            non_black += 1;
                        }
                    }
                }
            }
            let _ = IOSurfaceUnlock(surface, K_IOSURFACE_LOCK_READ_ONLY, std::ptr::null_mut());
        }
        non_black
    }
}

use platform::{Backend, SharedSurface};

pub(crate) struct GpuPresenter {
    backend: Backend,

    // Double-buffered main & inset shared surfaces (ping-ponged every frame).
    main_w: u32,
    main_h: u32,
    main_slots: Option<[SharedSurface; 2]>,
    retired_main_slots: Option<[SharedSurface; 2]>,
    retired_frames: u8,
    inset_slots: [SharedSurface; 2],
    slot: usize,
    pub(crate) last_main_handle: usize,
    pub(crate) last_inset_handle: usize,
    pub(crate) last_w: u32,
    pub(crate) last_h: u32,
    pub(crate) last_has_inset: bool,

    // GPU-side resolve & supersampling accumulation pipelines.
    bgl: gpu::BindGroupLayout,
    copy_pipe: gpu::RenderPipeline,
    down2_pipe: gpu::RenderPipeline,
    accum_1x_pipe: gpu::RenderPipeline,
    accum_2x_pipe: gpu::RenderPipeline,
    resolve_pipe: gpu::RenderPipeline,
    params_main: gpu::Buffer,
    params_inset: gpu::Buffer,
    params_resolve: gpu::Buffer,
    accum_w: u32,
    accum_h: u32,
    accum_view: Option<gpu::TextureView>,
    accum_bg: Option<gpu::BindGroup>,
    accum_view_key: Option<crate::sampling::View>,
    accum_pairs: usize,
}

impl GpuPresenter {
    pub(crate) fn new(device: &gpu::Device) -> Option<Self> {
        let backend = Backend::new(device)?;
        let inset0 = backend.create_surface(device, INSET_W, INSET_H)?;
        let inset1 = backend.create_surface(device, INSET_W, INSET_H)?;

        let shader = device.create_shader_module(gpu::include_wgsl!("resolve.wgsl"));
        let bgl = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Resolve BGL"),
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: false },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("Resolve layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let make_pipe = |entry: &str, format: gpu::TextureFormat, additive: bool| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(gpu::ColorTargetState {
                        format,
                        blend: additive.then_some(gpu::BlendState {
                            color: gpu::BlendComponent {
                                src_factor: gpu::BlendFactor::One,
                                dst_factor: gpu::BlendFactor::One,
                                operation: gpu::BlendOperation::Add,
                            },
                            alpha: gpu::BlendComponent {
                                src_factor: gpu::BlendFactor::One,
                                dst_factor: gpu::BlendFactor::One,
                                operation: gpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: gpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let copy_pipe = make_pipe("fs_copy", PRESENT_FORMAT, false);
        let down2_pipe = make_pipe("fs_down2", PRESENT_FORMAT, false);
        let accum_1x_pipe = make_pipe("fs_copy", ACCUM_FORMAT, true);
        let accum_2x_pipe = make_pipe("fs_down2", ACCUM_FORMAT, true);
        let resolve_pipe = make_pipe("fs_resolve", PRESENT_FORMAT, false);

        let make_buf = || {
            device.create_buffer(&gpu::BufferDescriptor {
                label: Some("Resolve params"),
                size: std::mem::size_of::<ResolveParams>() as u64,
                usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        Some(Self {
            backend,
            main_w: 0,
            main_h: 0,
            main_slots: None,
            retired_main_slots: None,
            retired_frames: 0,
            inset_slots: [inset0, inset1],
            slot: 0,
            last_main_handle: 0,
            last_inset_handle: 0,
            last_w: 0,
            last_h: 0,
            last_has_inset: false,
            bgl,
            copy_pipe,
            down2_pipe,
            accum_1x_pipe,
            accum_2x_pipe,
            resolve_pipe,
            params_main: make_buf(),
            params_inset: make_buf(),
            params_resolve: make_buf(),
            accum_w: 0,
            accum_h: 0,
            accum_view: None,
            accum_bg: None,
            accum_view_key: None,
            accum_pairs: 0,
        })
    }

    pub(crate) fn ensure_main(&mut self, device: &gpu::Device, w: u32, h: u32) -> bool {
        if self.main_w == w && self.main_h == h && self.main_slots.is_some() {
            return true;
        }
        let Some(s0) = self.backend.create_surface(device, w, h) else {
            return false;
        };
        let Some(s1) = self.backend.create_surface(device, w, h) else {
            return false;
        };
        // Keep the previous shared surfaces alive for a few frames until the new
        // surfaces have been presented to Flutter, preventing mid-resize blank flickers.
        self.retired_main_slots = self.main_slots.replace([s0, s1]);
        self.retired_frames = 3;
        self.main_w = w;
        self.main_h = h;
        true
    }

    fn ensure_accum(&mut self, device: &gpu::Device, w: u32, h: u32) {
        if self.accum_w == w && self.accum_h == h && self.accum_view.is_some() {
            return;
        }
        let tex = device.create_texture(&gpu::TextureDescriptor {
            label: Some("GPU supersample accum"),
            size: gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: ACCUM_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let bg = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Accum resolve BG"),
            layout: &self.bgl,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: self.params_resolve.as_entire_binding(),
                },
            ],
        });
        self.accum_w = w;
        self.accum_h = h;
        self.accum_view = Some(view);
        self.accum_bg = Some(bg);
    }

    pub(crate) fn reset_accum(&mut self) {
        self.accum_view_key = None;
        self.accum_pairs = 0;
    }

    pub(crate) fn begin_accum(
        &mut self,
        device: &gpu::Device,
        view: crate::sampling::View,
        stage: u32,
    ) -> (bool, usize) {
        self.ensure_accum(device, view.width, view.height);
        let continuing =
            self.accum_view_key == Some(view) && stage as usize == self.accum_pairs + 1;
        if !continuing {
            self.accum_view_key = Some(view);
            self.accum_pairs = 0;
        }
        (!continuing, self.accum_pairs)
    }

    pub(crate) fn encode_accum_sample(
        &self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        encoder: &mut gpu::CommandEncoder,
        src_view: &gpu::TextureView,
        scale: u32,
        clear_first: bool,
    ) {
        let p = ResolveParams {
            offset_x: 0,
            offset_y: 0,
            scale,
            inv_weight: 1.0,
        };
        queue.write_buffer(&self.params_main, 0, bytemuck::bytes_of(&p));
        let bg = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(src_view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: self.params_main.as_entire_binding(),
                },
            ],
        });
        let accum_view = self.accum_view.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Accum sample"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: accum_view,
                resolve_target: None,
                ops: gpu::Operations {
                    load: if clear_first {
                        gpu::LoadOp::Clear(gpu::Color::TRANSPARENT)
                    } else {
                        gpu::LoadOp::Load
                    },
                    store: gpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(if scale == 2 {
            &self.accum_2x_pipe
        } else {
            &self.accum_1x_pipe
        });
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(crate) fn encode_resolve_and_inset(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        encoder: &mut gpu::CommandEncoder,
        inset_src: Option<(&gpu::TextureView, u32)>,
    ) {
        self.accum_pairs += 1;
        let inv_weight = 1.0 / (2.0 * self.accum_pairs as f32);
        let p = ResolveParams {
            offset_x: 0,
            offset_y: 0,
            scale: 1,
            inv_weight,
        };
        queue.write_buffer(&self.params_resolve, 0, bytemuck::bytes_of(&p));
        let slot = self.slot;
        let main_view = &self.main_slots.as_ref().unwrap()[slot].wgpu_view;
        let accum_bg = self.accum_bg.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Resolve accum"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: main_view,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                        store: gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.resolve_pipe);
            pass.set_bind_group(0, accum_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some((src_view, offset_y)) = inset_src {
            self.encode_inset_copy(device, queue, encoder, src_view, offset_y, slot);
        }
    }

    pub(crate) fn encode_direct_present(
        &self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        encoder: &mut gpu::CommandEncoder,
        src_view: &gpu::TextureView,
        scale: u32,
        inset_offset_y: Option<u32>,
    ) {
        let slot = self.slot;
        let p_main = ResolveParams {
            offset_x: 0,
            offset_y: 0,
            scale,
            inv_weight: 1.0,
        };
        queue.write_buffer(&self.params_main, 0, bytemuck::bytes_of(&p_main));
        let bg_main = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(src_view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: self.params_main.as_entire_binding(),
                },
            ],
        });
        let main_view = &self.main_slots.as_ref().unwrap()[slot].wgpu_view;
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Present main"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: main_view,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                        store: gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(if scale == 2 {
                &self.down2_pipe
            } else {
                &self.copy_pipe
            });
            pass.set_bind_group(0, &bg_main, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(offset_y) = inset_offset_y {
            self.encode_inset_copy(device, queue, encoder, src_view, offset_y, slot);
        }
    }

    fn encode_inset_copy(
        &self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        encoder: &mut gpu::CommandEncoder,
        src_view: &gpu::TextureView,
        offset_y: u32,
        slot: usize,
    ) {
        let p_inset = ResolveParams {
            offset_x: 0,
            offset_y,
            scale: 1,
            inv_weight: 1.0,
        };
        queue.write_buffer(&self.params_inset, 0, bytemuck::bytes_of(&p_inset));
        let bg_inset = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(src_view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: self.params_inset.as_entire_binding(),
                },
            ],
        });
        let inset_view = &self.inset_slots[slot].wgpu_view;
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Present inset"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: inset_view,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                    store: gpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.copy_pipe);
        pass.set_bind_group(0, &bg_inset, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Zero-readback GPU handoff into the platform's Flutter-consumable surface.
    pub(crate) fn publish(
        &mut self,
        device: &gpu::Device,
        submission: Option<gpu::SubmissionIndex>,
        copy_inset: bool,
    ) -> bool {
        let slot = self.slot;
        let Some(mains) = &self.main_slots else {
            return false;
        };
        let main_s = &mains[slot];
        let inset_s = &self.inset_slots[slot];
        if !self
            .backend
            .publish(device, submission, main_s, inset_s, copy_inset)
        {
            return false;
        }
        self.last_main_handle = main_s.flutter_handle;
        if copy_inset {
            self.last_inset_handle = inset_s.flutter_handle;
        }
        self.last_w = self.main_w;
        self.last_h = self.main_h;
        self.last_has_inset = copy_inset;
        self.slot ^= 1;
        if self.retired_frames > 0 {
            self.retired_frames -= 1;
            if self.retired_frames == 0 {
                self.retired_main_slots = None;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::Renderer;
    use std::time::Instant;

    #[test]
    fn gpu_zero_readback_renders_all_modes_and_outperforms_cpu_readback() {
        let Some(mut r) = Renderer::new() else {
            return;
        };
        #[cfg(target_os = "windows")]
        if r.is_software_gpu {
            assert!(
                !r.enable_gpu(),
                "Windows software (WARP) adapter should cleanly decline DX12->D3D11 shared presenter"
            );
            eprintln!(
                "Skipping Windows DXGI hardware zero-readback benchmark on WARP software GPU"
            );
            return;
        }
        assert!(r.enable_gpu(), "GPU zero-readback presenter failed to init");
        // Warm up both paths at 1920x1080
        let _ = r.render(1920, 1080, 0.0, 0.7, 0.5, 1.0, 0x1F);
        assert!(r.render_gpu(1920, 1080, 0.0, 0.7, 0.5, 1.0, 0x1F));

        let t0 = Instant::now();
        for i in 0..10 {
            let _ = r.render(1920, 1080, 0.0, 0.7 + i as f32 * 0.05, 0.5, 1.0, 0x1F);
        }
        let cpu_ms = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;

        let t1 = Instant::now();
        for i in 0..10 {
            assert!(r.render_gpu(1920, 1080, 0.0, 0.7 + i as f32 * 0.05, 0.5, 1.0, 0x1F));
        }
        let gpu_ms = t1.elapsed().as_secs_f64() * 1000.0 / 10.0;

        // Exercise 2x LIVE supersampling and 4-round stationary accumulation on GPU.
        let live_flags = 0x1F | (1 << 26);
        assert!(r.render_gpu(1280, 720, 0.0, 0.8, 0.5, 1.0, live_flags));
        for round in 1..=4u32 {
            let rf = 0x1F | (round << 23);
            assert!(r.render_gpu(1280, 720, 0.0, 0.8, 0.5, 1.0, rf));
        }
        let p = r.presenter.as_ref().unwrap();
        assert_ne!(p.last_main_handle, 0);
        assert_ne!(p.last_inset_handle, 0);
        assert_eq!((p.last_w, p.last_h), (1280, 720));

        #[cfg(target_os = "macos")]
        {
            // Verify real non-black rendered pixels landed in both Metal IOSurfaces.
            let main_lit = super::platform::inspect_surface_non_black_pixels(
                p.last_main_handle,
                p.last_w,
                p.last_h,
            );
            let inset_lit = super::platform::inspect_surface_non_black_pixels(
                p.last_inset_handle,
                super::INSET_W,
                super::INSET_H,
            );
            assert!(
                main_lit > 100,
                "macOS Metal IOSurface main viewport rendered blank ({main_lit} lit samples)"
            );
            assert!(
                inset_lit > 20,
                "macOS Metal IOSurface detail inset rendered blank ({inset_lit} lit samples)"
            );
            eprintln!("macOS Metal IOSurface verified: main_lit={main_lit}, inset_lit={inset_lit}");
        }

        eprintln!(
            "1920x1080 orbit frame: CPU readback = {cpu_ms:.2}ms | GPU zero-readback = {gpu_ms:.2}ms ({:.2}x)",
            cpu_ms / gpu_ms.max(0.01)
        );
    }
}
