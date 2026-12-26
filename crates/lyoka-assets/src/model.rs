use super::*;
use gltf::{buffer, mesh::Mode};

/// A validated glTF scene. Meshes share their decoded textures.
pub struct Model {
    pub(crate) document: gltf::Document,
    pub(crate) buffers: Vec<Vec<u8>>,
    pub(crate) parts: Vec<Part>,
    pub(crate) order: Vec<(usize, Option<usize>)>,
}
pub(crate) struct Part {
    pub node: usize,
    pub shapes: Option<crate::morph::Shapes>,
    pub mesh: Mesh,
    pub weights: Vec<([u16; 4], [f32; 4])>,
}
impl Model {
    /// Number of animation clips.
    pub fn clips(&self) -> usize {
        self.document.animations().len()
    }
    /// Meshes in the default pose, transformed by the Lyoka entity.
    pub fn meshes(&self, world: Mat4) -> Vec<Mesh> {
        self.parts
            .iter()
            .map(|p| Mesh {
                world: world * p.mesh.world,
                ..p.mesh.clone()
            })
            .collect()
    }
}

pub(super) fn load(cache: &Assets, path: &Path, files: &mut Vec<Stamp>) -> Result<Model> {
    let base = path.parent().ok_or("missing asset directory")?;
    let gltf::Gltf { document, mut blob } =
        gltf::Gltf::open(path).map_err(|e| format!("glTF: {e}"))?;
    let mut buffers = Vec::new();
    for b in document.buffers() {
        let data = match b.source() {
            buffer::Source::Bin => blob.take().ok_or("missing GLB binary chunk")?,
            buffer::Source::Uri(s) => cache.uri(base, s, files, false)?,
        };
        if data.len() < b.length() {
            return Err("truncated glTF buffer".into());
        }
        buffers.push(data);
    }
    for v in document.views() {
        if v.offset().saturating_add(v.length()) > buffers[v.buffer().index()].len() {
            return Err("buffer view out of bounds".into());
        }
    }
    for a in document.accessors() {
        if a.sparse().is_some() || a.count() == 0 || a.count() > 6_000_000 {
            return Err("sparse, empty or oversized accessor".into());
        }
        let view = a.view().ok_or("missing accessor view")?;
        let stride = view.stride().unwrap_or(a.size());
        if stride < a.size()
            || a.offset()
                .saturating_add((a.count() - 1).saturating_mul(stride))
                .saturating_add(a.size())
                > view.length()
        {
            return Err("accessor out of bounds".into());
        }
    }
    let mut images = Vec::new();
    for image in document.images() {
        let pixels = match image.source() {
            gltf::image::Source::Uri { uri, .. } => decode(&cache.uri(base, uri, files, true)?)?,
            gltf::image::Source::View { view, .. } => decode(
                &buffers[view.buffer().index()][view.offset()..view.offset() + view.length()],
            )?,
        };
        images.push(pixels);
    }
    let texture = |info: gltf::texture::Info| -> Result<_> {
        if info.tex_coord() != 0 {
            return Err("only TEXCOORD_0 is supported".into());
        }
        Ok(images[info.texture().source().index()].clone())
    };
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or("no glTF scene")?;
    let mut stack: Vec<_> = scene.nodes().map(|n| (n, None, Mat4::IDENTITY)).collect();
    let mut seen = vec![false; document.nodes().len()];
    let mut order = Vec::new();
    let mut parts = Vec::new();
    // Bound decoded displacement vectors across primitives and repeated nodes.
    let mut morph_budget = 12_000_000usize;
    while let Some((node, parent, base)) = stack.pop() {
        let id = node.index();
        if std::mem::replace(&mut seen[id], true) {
            return Err("cyclic or repeated node".into());
        }
        order.push((id, parent));
        let world = base * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|n| (n, Some(id), world)));
        let Some(mesh) = node.mesh() else { continue };
        let mut target_count = None;
        for primitive in mesh.primitives() {
            let count = primitive.morph_targets().len();
            if *target_count.get_or_insert(count) != count
                || [node.weights(), mesh.weights()]
                    .into_iter()
                    .flatten()
                    .any(|w| w.len() != count || w.iter().any(|v| !v.is_finite()))
            {
                return Err("inconsistent morph target count or weights".into());
            }
            if primitive.mode() != Mode::Triangles {
                return Err("only triangle lists are supported".into());
            }
            let surface = primitive.material();
            use gltf::material::AlphaMode;
            let opacity_threshold = match surface.alpha_mode() {
                AlphaMode::Opaque | AlphaMode::Blend => 0.,
                AlphaMode::Mask => surface.alpha_cutoff().unwrap_or(0.5),
            };
            let pbr = surface.pbr_metallic_roughness();
            let [r, g, b, opacity] = pbr.base_color_factor();
            let material = Material {
                transparent: surface.alpha_mode() == AlphaMode::Blend,
                opacity,
                opacity_threshold,
                color: Vec3::new(r, g, b),
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                albedo: pbr.base_color_texture().map(texture).transpose()?,
                orm: pbr.metallic_roughness_texture().map(texture).transpose()?,
                unlit: surface.unlit(),
                emissive: Vec3::from_array(surface.emissive_factor()),
                emissive_intensity: surface.emissive_strength().unwrap_or(1.),
                emissive_map: surface.emissive_texture().map(texture).transpose()?,
                occlusion: match surface.occlusion_texture() {
                    Some(o) if o.tex_coord() == 0 => {
                        Some(images[o.texture().source().index()].clone())
                    }
                    Some(_) => return Err("only TEXCOORD_0 is supported".into()),
                    None => None,
                },
                occlusion_strength: surface.occlusion_texture().map_or(1., |o| o.strength()),
                normal_scale: surface.normal_texture().map_or(1., |n| n.scale()),
                normal: match surface.normal_texture() {
                    Some(n) if n.tex_coord() == 0 => {
                        Some(images[n.texture().source().index()].clone())
                    }
                    Some(_) => return Err("only TEXCOORD_0 is supported".into()),
                    None => None,
                },
            };
            let reader = primitive.reader(|b| Some(&buffers[b.index()]));
            let positions: Vec<Vec3> = reader
                .read_positions()
                .ok_or("missing positions")?
                .map(Vec3::from_array)
                .collect();
            let normals = reader.read_normals().map(|n| n.collect::<Vec<_>>());
            let uv = reader
                .read_tex_coords(0)
                .map(|uv| uv.into_f32().collect::<Vec<_>>());
            let joints = reader
                .read_joints(0)
                .map(|v| v.into_u16().collect::<Vec<_>>());
            let influences = reader
                .read_weights(0)
                .map(|v| v.into_f32().collect::<Vec<_>>());
            for len in [
                normals.as_ref().map(Vec::len),
                uv.as_ref().map(Vec::len),
                joints.as_ref().map(Vec::len),
                influences.as_ref().map(Vec::len),
            ]
            .into_iter()
            .flatten()
            {
                if len != positions.len() {
                    return Err("attribute count mismatch".into());
                }
            }
            if uv.is_none()
                && (material.albedo.is_some()
                    || material.orm.is_some()
                    || material.normal.is_some())
            {
                return Err("textured mesh needs TEXCOORD_0".into());
            }
            let indices: Vec<_> = if let Some(idx) = reader.read_indices() {
                idx.into_u32().collect()
            } else {
                (0..positions.len() as u32).collect()
            };
            if !indices.len().is_multiple_of(3)
                || indices.iter().any(|&i| i as usize >= positions.len())
            {
                return Err("invalid triangle indices".into());
            }
            let mut vertices = Vec::with_capacity(indices.len());
            let mut weights = Vec::new();
            for tri in indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| positions[i as usize]);
                let face = (b - a).cross(c - a).try_normalize().unwrap_or(Vec3::Y);
                for i in tri.map(|i| i as usize) {
                    let [x, y, z] = positions[i].to_array();
                    let [nx, ny, nz] = normals.as_ref().map_or_else(|| face.to_array(), |v| v[i]);
                    let [u, v] = uv.as_ref().map_or([0., 0.], |v| v[i]);
                    let vertex = [x, y, z, nx, ny, nz, u, v];
                    if !vertex.iter().all(|v| v.is_finite()) {
                        return Err("non-finite mesh data".into());
                    }
                    vertices.push(vertex);
                    if let (Some(j), Some(w)) = (&joints, &influences) {
                        weights.push((j[i], w[i]));
                    }
                }
            }
            let mut vertices: Arc<[Vertex]> = vertices.into();
            let shapes = if count == 0 {
                None
            } else {
                let shapes = crate::morph::Shapes::read(
                    &primitive,
                    &buffers,
                    vertices.clone(),
                    indices,
                    positions.len(),
                    normals.is_none(),
                    &mut morph_budget,
                )?;
                if let Some(defaults) = node.weights().or_else(|| mesh.weights()) {
                    vertices = shapes.apply(defaults)?;
                }
                Some(shapes)
            };
            parts.push(Part {
                node: id,
                shapes,
                mesh: Mesh {
                    vertices,
                    world,
                    material,
                },
                weights,
            });
        }
    }
    if parts.is_empty() {
        return Err("no triangle mesh in scene".into());
    }
    Ok(Model {
        document,
        buffers,
        parts,
        order,
    })
}
