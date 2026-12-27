//! Project-scoped loading of glTF 2.0 assets and textures.
use base64::{Engine, engine::general_purpose::STANDARD};
use glam::{Mat4, Vec3};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
mod animation;
mod controls;
pub use controls::{BlendShapeOverride, BlendShapeSet};
mod geometry;
mod model;
mod morph;
mod playback;
pub use image::Rgb32FImage;
pub use image::RgbaImage;
pub use model::Model;
pub use playback::{ClipController, ClipEvent, ClipLayer, ClipMode, ClipState, MarkerCrossings};

/// Position, normal and UV0.
pub type Vertex = [f32; 8];

/// Metallic-roughness surface parameters in linear color space.
#[derive(Clone)]
pub struct Material {
    /// Composite base alpha over the background after opaque draws.
    pub transparent: bool,
    /// Linear multiplier for base texture alpha.
    pub opacity: f32,
    /// Discard samples below this value. Zero keeps all samples.
    pub opacity_threshold: f32,
    /// Linear base color multiplier.
    pub color: Vec3,
    /// Metal fraction.
    pub metallic: f32,
    /// Perceptual roughness.
    pub roughness: f32,
    /// Base color map in sRGB.
    pub albedo: Option<Arc<RgbaImage>>,
    /// Linear map with roughness in G and metallic in B.
    pub orm: Option<Arc<RgbaImage>>,
    /// Ignore direct and environment lighting.
    pub unlit: bool,
    /// Linear emission color.
    pub emissive: Vec3,
    /// HDR multiplier for emission.
    pub emissive_intensity: f32,
    /// Emission color map in sRGB.
    pub emissive_map: Option<Arc<RgbaImage>>,
    /// Red channel attenuates indirect lighting.
    pub occlusion: Option<Arc<RgbaImage>>,
    /// Weight of the occlusion texture, from zero to one.
    pub occlusion_strength: f32,
    /// Scale of normal map X and Y components.
    pub normal_scale: f32,
    /// Tangent-space normal map.
    pub normal: Option<Arc<RgbaImage>>,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            transparent: false,
            opacity: 1.,
            opacity_threshold: 0.,
            color: Vec3::ONE,
            metallic: 0.,
            roughness: 0.55,
            albedo: None,
            orm: None,
            normal: None,
            normal_scale: 1.,
            unlit: false,
            emissive: Vec3::ZERO,
            emissive_intensity: 1.,
            emissive_map: None,
            occlusion: None,
            occlusion_strength: 1.,
        }
    }
}

/// Triangle list ready for submission.
#[derive(Clone)]
pub struct Mesh {
    /// Local triangle vertices shared by instances.
    pub vertices: Arc<[Vertex]>,
    /// Mesh-to-world matrix.
    pub world: Mat4,
    /// Surface response.
    pub material: Material,
}

type Result<T> = std::result::Result<T, String>;
type Stamp = (PathBuf, SystemTime, u64);
fn stamp(path: &Path) -> Result<Stamp> {
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 128 * 1024 * 1024 {
        return Err("expected a regular asset up to 128 MiB".into());
    }
    Ok((
        path.into(),
        meta.modified().map_err(|e| e.to_string())?,
        meta.len(),
    ))
}

struct Entry<T> {
    value: Arc<T>,
    files: Vec<Stamp>,
}
impl<T> Entry<T> {
    fn fresh(&self) -> bool {
        self.files.iter().all(|s| stamp(&s.0).as_ref() == Ok(s))
    }
}

/// Cache scoped to one asset root. Dependencies are checked at each lookup.
pub struct Assets {
    root: PathBuf,
    models: HashMap<PathBuf, Entry<Model>>,
    textures: HashMap<PathBuf, Entry<RgbaImage>>,
    sky: Option<Entry<Rgb32FImage>>,
}
impl Assets {
    /// Resolve all asset paths within this directory.
    pub fn new(root: &Path) -> Result<Self> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if !root.is_dir() {
            return Err("expected an asset directory".into());
        }
        Ok(Self {
            root,
            models: HashMap::new(),
            textures: HashMap::new(),
            sky: None,
        })
    }
    /// Decode an equirectangular Radiance HDR map without clamping radiance.
    pub fn environment(&mut self, base: &Path, path: &str) -> Result<Arc<Rgb32FImage>> {
        let file = self.resolve(base, path)?;
        let files = vec![stamp(&file)?];
        if let Some(entry) = self.sky.as_ref().filter(|e| e.files == files) {
            return Ok(entry.value.clone());
        }
        let mut reader = image::ImageReader::open(file).map_err(|e| e.to_string())?;
        reader.set_format(image::ImageFormat::Hdr);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(2048);
        reader.limits(limits);
        let value = Arc::new(reader.decode().map_err(|e| e.to_string())?.into_rgb32f());
        self.sky = Some(Entry {
            value: value.clone(),
            files,
        });
        Ok(value)
    }
    fn resolve(&self, base: &Path, path: &str) -> Result<PathBuf> {
        if path.contains([':', '\\', '\0']) || Path::new(path).is_absolute() {
            return Err("expected a relative asset path using forward slashes".into());
        }
        let resolved = base
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{path}: {e}"))?;
        if !resolved.starts_with(&self.root) {
            return Err("asset outside project root".into());
        }
        Ok(resolved)
    }
    fn model_path(&self, base: &Path, path: &str) -> Result<PathBuf> {
        let file = self.resolve(base, path)?;
        if !matches!(
            file.extension().and_then(|s| s.to_str()),
            Some("glb" | "gltf")
        ) {
            return Err("expected .gltf or .glb".into());
        }
        Ok(file)
    }

    fn decode_model(&self, file: &Path) -> Result<Entry<Model>> {
        let mut files = vec![stamp(file)?];
        let value = Arc::new(model::load(self, file, &mut files)?);
        Ok(Entry { value, files })
    }

    /// Decode independent cache misses on up to four workers. A single model
    /// stays on the calling thread. Join before mutating the shared cache.
    pub fn preload(&mut self, base: &Path, paths: &[&str]) -> Result<()> {
        let mut missing = std::collections::BTreeSet::new();
        for path in paths {
            let file = self.model_path(base, path)?;
            if !self.models.get(&file).is_some_and(Entry::fresh) {
                missing.insert(file);
            }
        }
        let missing: Vec<_> = missing.into_iter().collect();
        for batch in missing.chunks(4) {
            let entries = if batch.len() == 1 {
                vec![self.decode_model(&batch[0])?]
            } else {
                let cache = &*self;
                std::thread::scope(|scope| {
                    let jobs: Vec<_> = batch
                        .iter()
                        .map(|file| scope.spawn(move || cache.decode_model(file)))
                        .collect();
                    jobs.into_iter()
                        .map(|j| j.join().map_err(|_| "model worker failed")?)
                        .collect::<Result<Vec<_>>>()
                })?
            };
            for (file, entry) in batch.iter().zip(entries) {
                if self.models.len() >= 32 {
                    self.models.clear();
                }
                self.models.insert(file.clone(), entry);
            }
        }
        Ok(())
    }

    /// Load a model relative to the scene directory.
    pub fn model(&mut self, base: &Path, path: &str) -> Result<Arc<Model>> {
        self.preload(base, &[path])?;
        self.models
            .get(&self.model_path(base, path)?)
            .map(|e| e.value.clone())
            .ok_or_else(|| "asset changed while loading".into())
    }
    /// Load a PNG or JPEG relative to the scene directory.
    pub fn texture(&mut self, base: &Path, path: &str) -> Result<Arc<RgbaImage>> {
        let file = self.resolve(base, path)?;
        if let Some(entry) = self.textures.get(&file).filter(|e| e.fresh()) {
            return Ok(entry.value.clone());
        }
        let files = vec![stamp(&file)?];
        let value = decode(&std::fs::read(&file).map_err(|e| e.to_string())?)?;
        if self.textures.len() >= 64 {
            self.textures.clear();
        }
        self.textures.insert(
            file,
            Entry {
                value: value.clone(),
                files,
            },
        );
        Ok(value)
    }
    fn uri(&self, base: &Path, uri: &str, files: &mut Vec<Stamp>, image: bool) -> Result<Vec<u8>> {
        if uri.starts_with("data:") {
            let (_, data) = uri
                .split_once(";base64,")
                .ok_or("expected base64 data URI")?;
            return STANDARD.decode(data).map_err(|e| e.to_string());
        }
        let path = self.resolve(base, &uri.replace("%20", " "))?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !(if image {
            matches!(ext.as_str(), "png" | "jpeg" | "jpg")
        } else {
            ext == "bin"
        }) {
            return Err("unsupported external glTF resource".into());
        }
        files.push(stamp(&path)?);
        std::fs::read(path).map_err(|e| e.to_string())
    }
}
fn decode(bytes: &[u8]) -> Result<Arc<RgbaImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    Ok(Arc::new(
        reader.decode().map_err(|e| e.to_string())?.into_rgba8(),
    ))
}
