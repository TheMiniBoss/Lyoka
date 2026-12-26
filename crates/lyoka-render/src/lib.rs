//! Offscreen rasterization for Lyoka.
mod batch;
pub mod luma;
mod mesh;
pub mod query;
mod surface;
pub use lyoka_assets::{Material, Mesh};
use lyoka_core::{Mat4, Vec3};

use wgpu::{self as w, util::DeviceExt};

const HDR: w::TextureFormat = w::TextureFormat::Rgba16Float;
const COLOR: w::TextureFormat = w::TextureFormat::Rgba8UnormSrgb;
const DEPTH: w::TextureFormat = w::TextureFormat::Depth32Float;
/// Number of coverage samples per pixel in the preview pass.
pub const SAMPLES: u32 = 4;

/// Check the output size before allocating the render targets.
pub fn validate_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 8_388_608 {
        return Err("expected dimensions in 1..4096 and at most 8388608 pixels".into());
    }
    Ok(())
}

/// Centered primitives. Discriminants index the shared geometry ranges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Primitive {
    /// Unit side length.
    Cube = 0,
    /// Unit diameter.
    Sphere = 1,
    /// Unit square in the XZ plane with an upward normal.
    Plane = 2,
    /// Closed Y cylinder of unit height and diameter.
    Cylinder = 3,
    /// Closed cone of unit height and base diameter with its tip at +Y.
    Cone = 4,
    /// Y capsule of unit total height and diameter 0.5.
    Capsule = 5,
}

/// A single draw in world space.
#[derive(Clone, Copy)]
pub struct Object {
    /// Mesh to draw.
    pub shape: Primitive,
    /// Local-to-world transform.
    pub world: Mat4,
    /// Linear RGB reflectance.
    pub color: Vec3,
}

/// Perspective view and single preview light.
pub struct Frame {
    /// Camera-to-world transform, looking toward local -Z.
    pub camera: Mat4,
    /// Vertical field of view in radians.
    pub fov: f32,
    /// Vertical span in meters for a parallel camera, or None for perspective.
    pub orthographic_height: Option<f32>,
    /// Near clipping depth.
    pub near_clip: f32,
    /// Far clipping depth.
    pub far_clip: f32,
    /// World direction from the surface toward the light.
    pub toward_light: Vec3,
    /// Linear RGB strength.
    pub radiance: Vec3,
    /// Enable preview shadows from solid primitives.
    pub shadows: bool,
    /// Linear sky tint.
    pub sky: Vec3,
    /// Optional Radiance panorama.
    pub environment: Option<std::sync::Arc<lyoka_assets::Rgb32FImage>>,
    /// Exposure multiplier.
    pub exposure: f32,
    /// Highlight glow strength.
    pub bloom: f32,
    /// Edge darkening strength.
    pub vignette: f32,
    /// Exponential atmospheric extinction per meter.
    pub fog: f32,
    /// Tiled local lights.
    pub lights: Vec<luma::Light>,
    /// Visible shapes.
    pub objects: Vec<Object>,
    /// Imported or generated triangle lists.
    pub meshes: Vec<Mesh>,
    /// Surface overrides by primitive index.
    pub materials: std::collections::HashMap<usize, Material>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            camera: Mat4::from_translation(Vec3::Z * 4.),
            fov: 60_f32.to_radians(),
            orthographic_height: None,
            near_clip: 0.05,
            far_clip: 1000.,
            toward_light: Vec3::new(-0.55, 0.8, 0.45),
            radiance: Vec3::ONE,
            shadows: false,
            sky: Vec3::new(0.32, 0.38, 0.49),
            environment: None,
            exposure: 1.,
            bloom: 0.,
            vignette: 0.,
            fog: 0.,
            lights: vec![],
            objects: Vec::new(),
            meshes: vec![],
            materials: Default::default(),
        }
    }
}

fn inverse(matrix: Mat4) -> Result<Mat4, String> {
    if !matrix.is_finite() || matrix.determinant() == 0. {
        return Err("expected a finite invertible transform".into());
    }
    let inverse = matrix.inverse();
    if !inverse.is_finite() {
        return Err("transform inverse is not finite".into());
    }
    Ok(inverse)
}

impl Frame {
    /// Color draws before culling. Each transparent layer draws separately.
    pub fn draw_count(&self) -> usize {
        let meshes = self
            .meshes
            .iter()
            .filter(|m| !m.material.transparent)
            .map(|m| m.vertices.as_ptr())
            .collect::<std::collections::HashSet<_>>();
        let mut opaque = [false; Primitive::ALL.len()];
        let mut count = meshes.len()
            + self
                .meshes
                .iter()
                .filter(|m| m.material.transparent)
                .count();
        for (i, obj) in self.objects.iter().enumerate() {
            if self.materials.get(&i).is_some_and(|m| m.transparent) {
                count += 1;
            } else {
                opaque[obj.shape as usize] = true;
            }
        }
        count + opaque.into_iter().filter(|used| *used).count()
    }

    /// Triangle-list vertices before culling, counting every instance.
    pub fn vertex_count(&self) -> usize {
        self.objects
            .iter()
            .map(|o| o.shape.vertex_count() as usize)
            .sum::<usize>()
            + self.meshes.iter().map(|m| m.vertices.len()).sum::<usize>()
    }
    fn validate_camera(&self) -> Result<(), String> {
        if !(self.near_clip > 0. && self.far_clip > self.near_clip && self.far_clip.is_finite())
            || self
                .orthographic_height
                .is_some_and(|h| !h.is_finite() || h <= 0.)
        {
            return Err("invalid camera depth range or orthographic height".into());
        }
        Ok(())
    }

    fn buffers(&self, width: u32, height: u32) -> Result<(Vec<f32>, surface::Surfaces), String> {
        validate_size(width, height)?;
        if !(self.fov > 0. && self.fov < std::f32::consts::PI)
            || !self.radiance.is_finite()
            || self.radiance.min_element() < 0.
        {
            return Err("invalid field of view or light strength".into());
        }
        let light = self
            .toward_light
            .try_normalize()
            .ok_or("invalid light direction")?;
        let aspect = width as f32 / height as f32;
        self.validate_camera()?;
        let projection = if let Some(height) = self.orthographic_height {
            let y = height * 0.5;
            let x = y * aspect;
            glam::camera::rh::proj::directx::orthographic(
                -x,
                x,
                -y,
                y,
                self.near_clip,
                self.far_clip,
            )
        } else {
            glam::camera::rh::proj::directx::perspective(
                self.fov,
                aspect,
                self.near_clip,
                self.far_clip,
            )
        };
        let vp = projection * inverse(self.camera)?;
        if !vp.is_finite() {
            return Err("invalid projection".into());
        }
        let mut frame = vp.to_cols_array().to_vec();
        frame.extend(self.camera.w_axis.to_array());
        frame.extend(light.extend(u8::from(self.shadows) as f32).to_array());
        frame.extend(self.radiance.extend(0.).to_array());
        frame.extend(luma::projection(self, light).to_cols_array());
        let (ew, eh) = self.environment.as_ref().map_or((0, 0), |e| e.dimensions());
        frame.extend([width as f32, height as f32, ew as f32, eh as f32]);
        frame.extend(self.sky.extend(self.exposure).to_array());
        frame.extend([
            self.bloom,
            self.vignette,
            self.fog,
            u8::from(self.orthographic_height.is_some()) as f32,
        ]);
        frame.extend(inverse(vp)?.to_cols_array());
        frame.extend(luma::far_projection(self, light).to_cols_array());
        if self.objects.is_empty() && self.meshes.is_empty() {
            return Err("no drawable primitives".into());
        }
        Ok((frame, surface::Surfaces::new(self)?))
    }
}

/// A reusable native GPU device, shader pipeline and primitive vertex buffer.
pub struct Renderer {
    device: w::Device,
    queue: w::Queue,
    pipeline: w::RenderPipeline,
    blend: w::RenderPipeline,
    shadow: w::RenderPipeline,
    post: w::RenderPipeline,
    native_post: w::RenderPipeline,
    vertices: w::Buffer,
    ranges: crate::mesh::DrawRanges,
    adapter: String,
    info: w::AdapterInfo,
    uploaded: std::sync::Mutex<std::collections::HashMap<usize, UploadedMesh>>,
}

struct UploadedMesh {
    source: std::sync::Weak<[lyoka_assets::Vertex]>,
    buffer: w::Buffer,
}

impl Renderer {
    /// Open a D3D12 device on Windows or a Metal device on macOS.
    pub fn new() -> Result<Self, String> {
        let instance = w::Instance::new(w::InstanceDescriptor {
            backends: w::Backends::DX12 | w::Backends::METAL,
            ..w::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
            power_preference: w::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no native graphics adapter: {e}"))?;
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&w::DeviceDescriptor::default()))
                .map_err(|e| e.to_string())?;
        Self::from_device(device, queue, info)
    }

    /// Build pipelines on an existing graphics device and its submission queue.
    pub fn from_device(
        device: w::Device,
        queue: w::Queue,
        info: w::AdapterInfo,
    ) -> Result<Self, String> {
        let scope = device.push_error_scope(w::ErrorFilter::Validation);
        let module = device.create_shader_module(w::include_wgsl!("preview.wgsl"));
        let descriptor = w::RenderPipelineDescriptor {
            label: Some("Lyoka preview"),
            layout: None,
            vertex: w::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(w::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: w::VertexStepMode::Vertex,
                    attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
                })],
            },
            fragment: Some(w::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(HDR.into())],
            }),
            primitive: Default::default(),
            depth_stencil: Some(w::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: w::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        };
        let pipeline = device.create_render_pipeline(&descriptor);
        // Blend linear HDR before MSAA resolve and tone mapping. Preserve
        // opaque depth and accumulate coverage for the sky in mapped().
        let blend = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Translucent surfaces"),
            fragment: Some(w::FragmentState {
                targets: &[Some(w::ColorTargetState {
                    format: HDR,
                    blend: Some(w::BlendState::ALPHA_BLENDING),
                    write_mask: w::ColorWrites::ALL,
                })],
                ..descriptor.fragment.clone().unwrap()
            }),
            depth_stencil: Some(w::DepthStencilState {
                depth_write_enabled: Some(false),
                ..descriptor.depth_stencil.clone().unwrap()
            }),
            ..descriptor.clone()
        });
        let build_post = |entry, format: w::TextureFormat| {
            device.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some("HDR resolve"),
                layout: None,
                vertex: w::VertexState {
                    module: &module,
                    entry_point: Some("fullscreen"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(w::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(format.into())],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let post = build_post("post", COLOR);
        let native_post = build_post("present", w::TextureFormat::Bgra8Unorm);
        let shadow = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Luma depth"),
            vertex: w::VertexState {
                entry_point: Some("shadow_vs"),
                ..descriptor.vertex
            },
            fragment: Some(w::FragmentState {
                module: &module,
                entry_point: Some("shadow_fs"),
                targets: &[],
                compilation_options: Default::default(),
            }),
            multisample: Default::default(),
            ..descriptor
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(e.to_string());
        }
        let (data, ranges) = mesh::geometry();
        let vertices = device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: Some("Primitives"),
            contents: bytemuck::cast_slice(&data),
            usage: w::BufferUsages::VERTEX,
        });
        Ok(Self {
            device,
            queue,
            pipeline,
            blend,
            shadow,
            post,
            native_post,
            vertices,
            ranges,
            adapter: format!("{} ({:?})", info.name, info.backend),
            info,
            uploaded: Default::default(),
        })
    }

    /// Adapter name and graphics API for diagnostics.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// Properties of the adapter selected for this renderer.
    pub fn adapter_info(&self) -> &w::AdapterInfo {
        &self.info
    }

    /// Draw into a sampleable GPU texture without a CPU readback.
    pub fn render(&self, frame: &Frame, width: u32, height: u32) -> Result<w::Texture, String> {
        self.draw(frame, width, height, None)?
            .ok_or("missing offscreen target".into())
    }

    /// Write sRGB-encoded BGRA directly into the compositor texture.
    pub fn present(&self, frame: &Frame, output: &w::Texture) -> Result<(), String> {
        if output.format() != w::TextureFormat::Bgra8Unorm {
            return Err("expected BGRA8Unorm".into());
        }
        self.draw(frame, output.width(), output.height(), Some(output))
            .map(|_| ())
    }

    fn draw(
        &self,
        frame: &Frame,
        width: u32,
        height: u32,
        external: Option<&w::Texture>,
    ) -> Result<Option<w::Texture>, String> {
        let (globals, mut instances) = frame.buffers(width, height)?;
        let batches = batch::pack(
            frame,
            Mat4::from_cols_slice(&globals[..16]),
            &mut instances.data,
        );
        let d = &self.device;
        if instances.data.len() * 4 > d.limits().max_storage_buffer_binding_size as usize {
            return Err("too many primitives".into());
        }
        let buffer = |data: &[f32], usage| {
            d.create_buffer_init(&w::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(data),
                usage,
            })
        };
        let camera = buffer(&globals, w::BufferUsages::UNIFORM);
        let models = buffer(&instances.data, w::BufferUsages::STORAGE);
        let pixels = d.create_buffer_init(&w::util::BufferInitDescriptor {
            label: Some("Texture pixels"),
            contents: bytemuck::cast_slice(&instances.pixels),
            usage: w::BufferUsages::STORAGE,
        });
        let mut uploaded = self.uploaded.lock().map_err(|_| "mesh cache unavailable")?;
        uploaded.retain(|_, entry| entry.source.strong_count() > 0);
        let meshes: Vec<w::Buffer> = frame
            .meshes
            .iter()
            .map(|mesh| {
                uploaded
                    .entry(mesh.vertices.as_ptr() as usize)
                    .or_insert_with(|| UploadedMesh {
                        source: std::sync::Arc::downgrade(&mesh.vertices),
                        buffer: d.create_buffer_init(&w::util::BufferInitDescriptor {
                            label: Some("Mesh"),
                            contents: bytemuck::cast_slice(&mesh.vertices),
                            usage: w::BufferUsages::VERTEX,
                        }),
                    })
                    .buffer
                    .clone()
            })
            .collect();
        drop(uploaded);
        let map = d
            .create_texture(&w::TextureDescriptor {
                label: Some("Sun shadow"),
                size: w::Extent3d {
                    width: if frame.shadows { 4096 } else { 1 },
                    height: if frame.shadows { 2048 } else { 1 },
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: DEPTH,
                usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shadow_group = |uniform: &w::Buffer| {
            d.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout: &self.shadow.get_bind_group_layout(0),
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: models.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 2,
                        resource: pixels.as_entire_binding(),
                    },
                ],
            })
        };
        let (lights, tiles) =
            luma::tiles(frame, Mat4::from_cols_slice(&globals[..16]), width, height)?;
        let local = buffer(&lights, w::BufferUsages::STORAGE);
        let lists = d.create_buffer_init(&w::util::BufferInitDescriptor {
            label: Some("Forward+ tiles"),
            contents: bytemuck::cast_slice(&tiles),
            usage: w::BufferUsages::STORAGE,
        });
        let environment = buffer(
            frame
                .environment
                .as_ref()
                .map_or(&[0.0, 0.0, 0.0][..], |e| e.as_raw().as_slice()),
            w::BufferUsages::STORAGE,
        );
        let scene_group = |pipeline: &w::RenderPipeline| {
            d.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: camera.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: models.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 2,
                        resource: pixels.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 3,
                        resource: w::BindingResource::TextureView(&map),
                    },
                    w::BindGroupEntry {
                        binding: 4,
                        resource: local.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 5,
                        resource: lists.as_entire_binding(),
                    },
                    w::BindGroupEntry {
                        binding: 6,
                        resource: environment.as_entire_binding(),
                    },
                ],
            })
        };
        let group = scene_group(&self.pipeline);
        let blend_group = batches
            .last()
            .filter(|b| b.transparent)
            .map(|_| scene_group(&self.blend));
        let size = w::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |format, sample_count, usage| {
            d.create_texture(&w::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count,
                dimension: w::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let render = w::TextureUsages::RENDER_ATTACHMENT;
        let post = if external.is_some() {
            &self.native_post
        } else {
            &self.post
        };
        let output = external.is_none().then(|| {
            texture(
                COLOR,
                1,
                render | w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_SRC,
            )
        });
        let target = external
            .or(output.as_ref())
            .unwrap()
            .create_view(&Default::default());
        let resolve = texture(HDR, 1, render | w::TextureUsages::TEXTURE_BINDING)
            .create_view(&Default::default());
        let post_group = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &post.get_bind_group_layout(0),
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 6,
                    resource: environment.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 7,
                    resource: w::BindingResource::TextureView(&resolve),
                },
            ],
        });
        let color = texture(HDR, SAMPLES, render).create_view(&Default::default());
        let depth = texture(DEPTH, SAMPLES, render).create_view(&Default::default());
        let mut encoder = d.create_command_encoder(&Default::default());
        let draw = |pass: &mut w::RenderPass<'_>, shadow: bool| {
            let mut blending = false;
            for b in &batches {
                let ids = b.instances(shadow);
                if ids.is_empty() {
                    continue;
                }
                if b.transparent && !blending {
                    pass.set_pipeline(&self.blend);
                    pass.set_bind_group(0, blend_group.as_ref().unwrap(), &[]);
                    blending = true;
                }
                match b.shape {
                    batch::Shape::Primitive(shape) => {
                        pass.set_vertex_buffer(0, self.vertices.slice(..));
                        pass.draw(self.ranges[shape as usize].clone(), ids);
                    }
                    batch::Shape::Mesh(i) => {
                        pass.set_vertex_buffer(0, meshes[i].slice(..));
                        pass.draw(0..frame.meshes[i].vertices.len() as u32, ids);
                    }
                }
            }
        };
        if frame.shadows {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &map,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.shadow);
            // Replace the near matrix in a second shadow uniform. The color pass
            // receives both matrices and blends the cascades at their boundary.
            let mut far = globals.clone();
            far[28..44].copy_from_slice(&globals[globals.len() - 16..]);
            let far_buffer = buffer(&far, w::BufferUsages::UNIFORM);
            let groups = [shadow_group(&camera), shadow_group(&far_buffer)];
            for (i, group) in groups.iter().enumerate() {
                pass.set_viewport(2048. * i as f32, 0., 2048., 2048., 0., 1.);
                pass.set_bind_group(0, group, &[]);
                draw(&mut pass, true);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &color,
                    resolve_target: Some(&resolve),
                    depth_slice: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            draw(&mut pass, false);
        }
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::BLACK),
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(post);
            pass.set_bind_group(0, &post_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        Ok(output)
    }

    /// Render and read back a tightly packed RGBA8 sRGB image.
    pub fn rgba(&self, frame: &Frame, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let texture = self.render(frame, width, height)?;
        let stride = (width * 4).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&w::BufferDescriptor {
            label: Some("Image export"),
            size: u64::from(stride * height),
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(w::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(w::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in data.chunks_exact(stride as usize) {
            pixels.extend_from_slice(&row[..width as usize * 4]);
        }
        Ok(pixels)
    }

    /// Render a frame and encode a PNG for export.
    pub fn png(&self, frame: &Frame, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let pixels = self.rgba(frame, width, height)?;
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}

#[test]
fn validate_preview_shader_without_device() {
    use wgpu::naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let module = wgsl::parse_str(include_str!("preview.wgsl")).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
}
