//! ABI 1.4 native textures. All pointers come from the current Veka render callback.
#![allow(unsafe_code)]
use lyoka::render::{Frame, Renderer};
use veka_plugin::gpu::{Backend, Frame as Target};
use wgpu as w;
#[cfg(windows)]
use windows::{Win32::Graphics::Direct3D12::*, core::Interface};

pub struct Native {
    device: w::Device,
    renderer: Renderer,
    identity: (usize, usize),
    #[cfg(windows)]
    sync: SyncQueues,
}
impl Native {
    pub fn matches(&self, t: &Target) -> bool {
        self.identity == (t.device as usize, t.queue as usize)
    }
    pub fn new(t: &Target) -> Result<Self, String> {
        if t.queue.is_null() || t.device.is_null() {
            return Err("Veka has no native graphics queue".into());
        }
        let backends = match t.backend {
            Backend::D3d12 if cfg!(windows) => w::Backends::DX12,
            Backend::Metal if cfg!(target_os = "macos") => w::Backends::METAL,
            _ => return Err("Unsupported Veka graphics backend".into()),
        };
        let instance = w::Instance::new(w::InstanceDescriptor {
            backends,
            ..w::InstanceDescriptor::new_without_display_handle()
        });
        for adapter in pollster::block_on(instance.enumerate_adapters(backends)) {
            let desc = w::DeviceDescriptor::default();
            #[cfg(windows)]
            let (device, queue, sync) = {
                let Ok((device, queue)) = pollster::block_on(adapter.request_device(&desc)) else {
                    continue;
                };
                let Some(sync) = SyncQueues::matching(t, &device)? else {
                    continue;
                };
                (device, queue, sync)
            };
            #[cfg(target_os = "macos")]
            let (device, queue) = {
                use objc2::{rc::Retained, runtime::ProtocolObject};
                use objc2_metal::{MTLCommandQueue, MTLDevice};
                use w::hal::{api::Metal, metal};
                // SAFETY: verify adapter identity and retain both native objects before wrapping.
                unsafe {
                    let Some(a) = adapter.as_hal::<Metal>() else {
                        continue;
                    };
                    if std::ptr::from_ref(a.raw_device())
                        .cast_mut()
                        .cast::<std::ffi::c_void>()
                        != t.device
                    {
                        continue;
                    }
                    let raw = Retained::<ProtocolObject<dyn MTLDevice>>::retain(t.device.cast())
                        .ok_or("nil device")?;
                    let q = Retained::<ProtocolObject<dyn MTLCommandQueue>>::retain(t.queue.cast())
                        .ok_or("nil queue")?;
                    let device = metal::Device::device_from_raw(
                        raw,
                        desc.required_features,
                        &desc.required_limits,
                    );
                    let queue = metal::Queue::queue_from_raw(q, 1.);
                    adapter
                        .create_device_from_hal::<Metal>(
                            w::hal::OpenDevice { device, queue },
                            &desc,
                        )
                        .map_err(|e| e.to_string())?
                }
            };
            let renderer = Renderer::from_device(device.clone(), queue, adapter.get_info())?;
            return Ok(Self {
                renderer,
                device,
                identity: (t.device as usize, t.queue as usize),
                #[cfg(windows)]
                sync,
            });
        }
        Err("Could not match the Veka GPU device".into())
    }

    pub fn draw(&mut self, t: &Target, frame: &Frame) -> Result<(), String> {
        if !self.matches(t) || t.texture.is_null() {
            return Err("Missing compositor texture".into());
        }
        lyoka::render::validate_size(t.width, t.height)?;
        let desc = w::TextureDescriptor {
            label: Some("Veka view"),
            size: w::Extent3d {
                width: t.width,
                height: t.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Bgra8Unorm,
            usage: w::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        #[cfg(windows)]
        // SAFETY: ABI 1.4 supplies a simultaneous-access BGRA render target on this
        // exact device. Retain the resource for wgpu's in-flight submissions.
        let texture = unsafe {
            let resource = ID3D12Resource::from_raw_borrowed(&t.texture)
                .ok_or("missing D3D12 texture")?
                .clone();
            let raw = w::hal::dx12::Device::texture_from_raw(
                resource,
                desc.format,
                desc.dimension,
                desc.size,
                1,
                1,
            );
            self.device.create_texture_from_hal::<w::hal::api::Dx12>(
                raw,
                &desc,
                w::TextureUses::UNINITIALIZED,
            )
        };
        #[cfg(target_os = "macos")]
        // SAFETY: retain the Veka-owned 2D texture while Metal tracks its usage on the shared queue.
        let texture = unsafe {
            use objc2::{rc::Retained, runtime::ProtocolObject};
            use objc2_metal::{MTLTexture, MTLTextureType};
            let resource = Retained::<ProtocolObject<dyn MTLTexture>>::retain(t.texture.cast())
                .ok_or("nil texture")?;
            let raw = w::hal::metal::Device::texture_from_raw(
                resource,
                desc.format,
                MTLTextureType::Type2D,
                1,
                1,
                desc.size.into(),
                None,
            );
            self.device.create_texture_from_hal::<w::hal::api::Metal>(
                raw,
                &desc,
                w::TextureUses::UNINITIALIZED,
            )
        };
        #[cfg(windows)]
        self.sync.transfer(true)?;
        self.renderer.present(frame, &texture)?;
        #[cfg(windows)]
        self.sync.transfer(false)?;
        Ok(())
    }
}

// wgpu 30 creates its own direct queue on DX12. Chain it to Veka's queue in
// both directions with GPU-side waits, including before reusing a target.
#[cfg(windows)]
struct SyncQueues {
    host: ID3D12CommandQueue,
    render: ID3D12CommandQueue,
    fence: ID3D12Fence,
    value: u64,
}
#[cfg(windows)]
impl SyncQueues {
    fn matching(t: &Target, device: &w::Device) -> Result<Option<Self>, String> {
        // SAFETY: a DX12 frame borrows a direct queue and device. D3D12 devices
        // are singletons per adapter. Only accept the identical COM device.
        unsafe {
            let raw = device
                .as_hal::<w::hal::api::Dx12>()
                .ok_or("missing DX12 device")?;
            if raw.raw_device().as_raw() != t.device {
                return Ok(None);
            }
            let host = ID3D12CommandQueue::from_raw_borrowed(&t.queue)
                .ok_or("missing DX12 queue")?
                .clone();
            let fence = raw
                .raw_device()
                .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                .map_err(|e| e.to_string())?;
            Ok(Some(Self {
                host,
                render: raw.raw_queue().clone(),
                fence,
                value: 0,
            }))
        }
    }
    fn transfer(&mut self, to_renderer: bool) -> Result<(), String> {
        let (src, dst) = if to_renderer {
            (&self.host, &self.render)
        } else {
            (&self.render, &self.host)
        };
        self.value += 1;
        // SAFETY: both queues and the monotonic fence belong to the same device.
        unsafe {
            src.Signal(&self.fence, self.value)
                .and_then(|_| dst.Wait(&self.fence, self.value))
        }
        .map_err(|e| e.to_string())
    }
}
