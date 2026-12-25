//! The graphics device of the window (ABI 1.4), shared by the thread that draws the scenes and the thread
//! of the interface. Each one has its own wgpu device and queue on it: they never wait for one another.
#![allow(unsafe_code)]
use lyoka::render::{Frame, Renderer};
use std::sync::Arc;
use veka_plugin::gpu::{Backend, Frame as Target};
use wgpu as w;

#[cfg(target_os = "macos")]
use objc2::{Message, rc::Retained, runtime::ProtocolObject};
#[cfg(target_os = "macos")]
use objc2_metal::{MTLCommandQueue, MTLDevice, MTLTexture, MTLTextureType};
#[cfg(windows)]
use windows::{
    Win32::Graphics::{Direct3D12::*, Dxgi::Common::*},
    core::Interface,
};

const FORMAT: w::TextureFormat = w::TextureFormat::Bgra8Unorm;

#[cfg(windows)]
type Raw = ID3D12Resource;
#[cfg(target_os = "macos")]
type Raw = Retained<ProtocolObject<dyn MTLTexture>>;

/// The device and the queue of the window, retained.
#[derive(Clone)]
pub struct Host {
    #[cfg(windows)]
    device: ID3D12Device,
    #[cfg(windows)]
    queue: ID3D12CommandQueue,
    #[cfg(target_os = "macos")]
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    #[cfg(target_os = "macos")]
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

impl Host {
    pub fn of(t: &Target) -> Result<Self, String> {
        if t.queue.is_null() || t.device.is_null() {
            return Err("Veka has no native graphics queue".into());
        }
        match t.backend {
            Backend::D3d12 if cfg!(windows) => {}
            Backend::Metal if cfg!(target_os = "macos") => {}
            _ => return Err("Unsupported Veka graphics backend".into()),
        }
        #[cfg(windows)]
        // SAFETY: ABI 1.4 lends an ID3D12Device and its direct queue for the call. Both are retained.
        unsafe {
            Ok(Self {
                device: ID3D12Device::from_raw_borrowed(&t.device)
                    .ok_or("missing DX12 device")?
                    .clone(),
                queue: ID3D12CommandQueue::from_raw_borrowed(&t.queue)
                    .ok_or("missing DX12 queue")?
                    .clone(),
            })
        }
        #[cfg(target_os = "macos")]
        // SAFETY: ABI 1.4 lends an MTLDevice and its queue for the call. Both are retained.
        unsafe {
            Ok(Self {
                device: Retained::retain(t.device.cast()).ok_or("nil device")?,
                queue: Retained::retain(t.queue.cast()).ok_or("nil queue")?,
            })
        }
    }

    pub fn matches(&self, t: &Target) -> bool {
        self.pointers() == (t.device as usize, t.queue as usize)
    }

    pub fn same(&self, other: &Self) -> bool {
        self.pointers() == other.pointers()
    }

    fn pointers(&self) -> (usize, usize) {
        #[cfg(windows)]
        return (self.device.as_raw() as usize, self.queue.as_raw() as usize);
        #[cfg(target_os = "macos")]
        return (
            Retained::as_ptr(&self.device).cast::<()>() as usize,
            Retained::as_ptr(&self.queue).cast::<()>() as usize,
        );
    }
}

/// A picture of a scene. One thread writes it, then the other one reads it: never both at once.
pub struct Picture {
    raw: Raw,
    size: (u32, u32),
}
// SAFETY: Metal textures may be used from any thread (objc2 leaves it to the caller, as the contents are
// not synchronized). The contents are written and read in turn, see above.
#[cfg(target_os = "macos")]
unsafe impl Send for Picture {}
// SAFETY: as above.
#[cfg(target_os = "macos")]
unsafe impl Sync for Picture {}

/// Sees a native texture of the device of the window as a texture of `device`.
///
/// # Safety
/// `raw` is a BGRA texture of `size` made on the native device of `device`.
unsafe fn wrap(
    device: &w::Device,
    raw: Raw,
    (width, height): (u32, u32),
    usage: w::TextureUsages,
) -> w::Texture {
    let desc = w::TextureDescriptor {
        label: Some("Lyoka picture"),
        size: w::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: FORMAT,
        usage,
        view_formats: &[],
    };
    // SAFETY: per this function. On D3D12 these textures allow simultaneous access: they return to the
    // common state after each submission, which is what UNINITIALIZED says. Metal has no such state.
    unsafe {
        #[cfg(windows)]
        {
            let raw = w::hal::dx12::Device::texture_from_raw(
                raw,
                desc.format,
                desc.dimension,
                desc.size,
                1,
                1,
            );
            device.create_texture_from_hal::<w::hal::api::Dx12>(
                raw,
                &desc,
                w::TextureUses::UNINITIALIZED,
            )
        }
        #[cfg(target_os = "macos")]
        {
            let raw = w::hal::metal::Device::texture_from_raw(
                raw,
                desc.format,
                MTLTextureType::Type2D,
                1,
                1,
                desc.size.into(),
                None,
            );
            device.create_texture_from_hal::<w::hal::api::Metal>(
                raw,
                &desc,
                w::TextureUses::UNINITIALIZED,
            )
        }
    }
}

/// Draws the scenes, on their thread.
pub struct Painter {
    device: w::Device,
    renderer: Renderer,
}

impl Painter {
    /// A picture of this size that both threads can use.
    pub fn picture(&self, host: &Host, size: (u32, u32)) -> Result<Picture, String> {
        lyoka::render::validate_size(size.0, size.1)?;
        #[cfg(windows)]
        // SAFETY: a texture made on the device of the window, with a valid description.
        let raw = unsafe {
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: size.0.into(),
                Height: size.1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET
                    | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
                ..Default::default()
            };
            let mut raw: Option<ID3D12Resource> = None;
            host.device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut raw,
                )
                .map_err(|e| e.to_string())?;
            raw.ok_or("missing D3D12 texture")?
        };
        #[cfg(target_os = "macos")]
        let raw = {
            let _ = host;
            let texture = self.device.create_texture(&w::TextureDescriptor {
                label: Some("Lyoka picture"),
                size: w::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: FORMAT,
                usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            // SAFETY: the native texture is retained before the wgpu one goes.
            unsafe { texture.as_hal::<w::hal::api::Metal>() }
                .ok_or("missing Metal texture")?
                .raw_handle()
                .retain()
        };
        Ok(Picture { raw, size })
    }

    /// Draws `frame` and waits for the graphics card: the picture is complete when this returns.
    pub fn draw(&self, frame: &Frame, picture: &Picture) -> Result<(), String> {
        // SAFETY: made by `picture` on this native device.
        let texture = unsafe {
            wrap(
                &self.device,
                picture.raw.clone(),
                picture.size,
                w::TextureUsages::RENDER_ATTACHMENT,
            )
        };
        self.renderer.present(frame, &texture)?;
        self.device
            .poll(w::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Puts the pictures in the textures of the window, on the thread of the interface.
pub struct Compositor {
    host: Host,
    device: w::Device,
    queue: w::Queue,
    pipeline: w::RenderPipeline,
    sampler: w::Sampler,
    #[cfg(windows)]
    sync: SyncQueues,
}

/// Opens the device of the window for both threads. Slow: it compiles the shaders.
pub fn open(host: &Host) -> Result<(Painter, Compositor), String> {
    let backends = if cfg!(windows) {
        w::Backends::DX12
    } else {
        w::Backends::METAL
    };
    let instance = w::Instance::new(w::InstanceDescriptor {
        backends,
        ..w::InstanceDescriptor::new_without_display_handle()
    });
    let desc = w::DeviceDescriptor::default();
    for adapter in pollster::block_on(instance.enumerate_adapters(backends)) {
        #[cfg(target_os = "macos")]
        // SAFETY: only reads the identity of the device.
        if unsafe { adapter.as_hal::<w::hal::api::Metal>() }
            .is_none_or(|a| !std::ptr::addr_eq(a.raw_device(), &*host.device))
        {
            continue;
        }
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&desc)) else {
            continue;
        };
        // SAFETY: only reads the identity of the device: D3D12 has a single one per adapter.
        #[cfg(windows)]
        if unsafe { device.as_hal::<w::hal::api::Dx12>() }
            .is_none_or(|d| d.raw_device().as_raw() != host.device.as_raw())
        {
            continue;
        }
        let painter = Painter {
            renderer: Renderer::from_device(device.clone(), queue, adapter.get_info())?,
            device,
        };
        return Ok((painter, Compositor::new(host, &adapter, &desc)?));
    }
    Err("Could not match the Veka GPU device".into())
}

impl Compositor {
    fn new(
        host: &Host,
        adapter: &w::Adapter,
        desc: &w::DeviceDescriptor<'_>,
    ) -> Result<Self, String> {
        // wgpu makes its own direct queue on D3D12, chained to the one of the window by a fence.
        #[cfg(windows)]
        let (device, queue) =
            pollster::block_on(adapter.request_device(desc)).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let sync = SyncQueues::new(host, &device)?;
        #[cfg(target_os = "macos")]
        // SAFETY: the adapter has the device of the window (`open`). The device and the queue are retained.
        let (device, queue) = unsafe {
            use w::hal::{api::Metal, metal};
            let device = metal::Device::device_from_raw(
                host.device.clone(),
                desc.required_features,
                &desc.required_limits,
            );
            let queue = metal::Queue::queue_from_raw(host.queue.clone(), 1.);
            adapter
                .create_device_from_hal::<Metal>(w::hal::OpenDevice { device, queue }, desc)
                .map_err(|e| e.to_string())?
        };
        let module = device.create_shader_module(w::include_wgsl!("compositor.wgsl"));
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Lyoka compositor"),
            layout: None,
            vertex: w::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(w::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(FORMAT.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        Ok(Self {
            host: host.clone(),
            device,
            queue,
            pipeline,
            sampler,
            #[cfg(windows)]
            sync,
        })
    }

    pub fn matches(&self, t: &Target) -> bool {
        self.host.matches(t)
    }

    /// The device, to ask from the other thread what the graphics card has finished reading.
    pub fn device(&self) -> w::Device {
        self.device.clone()
    }

    /// Shows a complete picture, stretched while one of the right size is drawn. It is held until the
    /// graphics card has read it.
    pub fn present(&mut self, t: &Target, picture: &Arc<Picture>) -> Result<(), String> {
        if !self.matches(t) || t.texture.is_null() {
            return Err("Missing compositor texture".into());
        }
        #[cfg(windows)]
        // SAFETY: ABI 1.4 lends a texture of this device for the call. It is retained.
        let raw = unsafe { ID3D12Resource::from_raw_borrowed(&t.texture) }
            .ok_or("missing D3D12 texture")?
            .clone();
        #[cfg(target_os = "macos")]
        // SAFETY: as above.
        let raw: Raw = unsafe { Retained::retain(t.texture.cast()) }.ok_or("nil texture")?;
        // SAFETY: both textures belong to the native device of this one.
        let (output, input) = unsafe {
            (
                wrap(
                    &self.device,
                    raw,
                    (t.width, t.height),
                    w::TextureUsages::RENDER_ATTACHMENT,
                ),
                wrap(
                    &self.device,
                    picture.raw.clone(),
                    picture.size,
                    w::TextureUsages::TEXTURE_BINDING,
                ),
            )
        };
        let group = self.device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(
                        &input.create_view(&Default::default()),
                    ),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &output.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::BLACK),
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        #[cfg(windows)]
        self.sync.transfer(true)?;
        self.queue.submit([encoder.finish()]);
        let read = picture.clone();
        self.queue.on_submitted_work_done(move || drop(read));
        #[cfg(windows)]
        self.sync.transfer(false)?;
        Ok(())
    }
}

/// Chains the queue of the compositor to the one of the window, in both directions, with waits of the
/// graphics card.
#[cfg(windows)]
struct SyncQueues {
    host: ID3D12CommandQueue,
    own: ID3D12CommandQueue,
    fence: ID3D12Fence,
    value: u64,
}
#[cfg(windows)]
impl SyncQueues {
    fn new(host: &Host, device: &w::Device) -> Result<Self, String> {
        // SAFETY: both queues are direct queues of the same D3D12 device (`open`).
        unsafe {
            let raw = device
                .as_hal::<w::hal::api::Dx12>()
                .ok_or("missing DX12 device")?;
            Ok(Self {
                host: host.queue.clone(),
                own: raw.raw_queue().clone(),
                fence: raw
                    .raw_device()
                    .CreateFence(0, D3D12_FENCE_FLAG_NONE)
                    .map_err(|e| e.to_string())?,
                value: 0,
            })
        }
    }
    fn transfer(&mut self, to_compositor: bool) -> Result<(), String> {
        let (src, dst) = if to_compositor {
            (&self.host, &self.own)
        } else {
            (&self.own, &self.host)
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
