//! One rendering thread per plugin, with bounded pending work and frame reuse.
use lyoka::{Mat4, assets::Assets, render::Renderer, runtime, scene};
use lyoka_vk::ChildView;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use veka_plugin::Refresher;

pub const WIDTH: u32 = 576;
pub const HEIGHT: u32 = 324;

#[derive(Clone, PartialEq)]
pub struct Request {
    pub base: PathBuf,
    pub root: PathBuf,
    pub children: Vec<ChildView>,
    pub angle: i64,
    pub zoom: i64,
    pub tick: i64,
    pub revision: i64,
}
pub struct Snapshot {
    pub pixels: Vec<u8>,
    pub positions: Vec<[f32; 3]>,
}
type Output = Result<Arc<Snapshot>, String>;
type Entries = Arc<Mutex<VecDeque<(Request, Option<Output>)>>>;

#[derive(Default)]
pub struct Engine {
    playback: runtime::Playback,
    renderer: Option<Renderer>,
    revision: i64,
    resources: Option<(PathBuf, Assets)>,
}
impl Engine {
    pub fn sample(
        &mut self,
        req: &Request,
        time: f32,
    ) -> Result<(lyoka::render::Frame, scene::Scene), String> {
        if self.revision != req.revision {
            self.resources = None;
            self.revision = req.revision;
        }
        let scene = scene::from_views(&req.children)?;
        let base = &req.base;
        if self
            .resources
            .as_ref()
            .is_none_or(|(path, _)| path != &req.root)
        {
            self.playback = runtime::Playback::default();
            self.resources = Some((req.root.clone(), Assets::new(&req.root)?));
        }
        let assets = &mut self.resources.as_mut().unwrap().1;
        let (mut frame, sampled) = self
            .playback
            .sample(scene, base, assets, time)
            .map_err(|e| format!("{e} (asset root: {})", base.display()))?;
        frame.camera = Mat4::from_rotation_y((req.angle as f32).to_radians()) * frame.camera;
        frame.fov = (frame.fov * 0.9f32.powi(req.zoom as i32)).clamp(0.01, 3.13);
        Ok((frame, sampled))
    }
    fn draw(&mut self, req: &Request) -> Output {
        let (frame, sampled) = self.sample(req, req.tick as f32 * 0.1)?;
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        let pixels = self
            .renderer
            .as_ref()
            .unwrap()
            .rgba(&frame, WIDTH, HEIGHT)?;
        let positions = sampled
            .nodes
            .iter()
            .map(|n| n.world.w_axis.truncate().to_array())
            .collect();
        Ok(Arc::new(Snapshot { pixels, positions }))
    }
}

pub struct Worker {
    entries: Entries,
    tx: Option<mpsc::SyncSender<Request>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn start(refresh: Refresher) -> Result<Self, String> {
        let entries: Entries = Arc::default();
        let cache = entries.clone();
        let (tx, rx) = mpsc::sync_channel::<Request>(8);
        let thread = thread::Builder::new()
            .name("Lyoka preview".into())
            .spawn(move || {
                let mut engine = Engine::default();
                while let Ok(req) = rx.recv() {
                    if !cache.lock().unwrap().iter().any(|(key, _)| key == &req) {
                        continue;
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        engine.draw(&req)
                    }))
                    .unwrap_or_else(|_| {
                        engine = Engine::default();
                        Err("Preview renderer failed".into())
                    });
                    let mut entries = cache.lock().unwrap();
                    if let Some((_, output)) = entries.iter_mut().find(|(key, _)| key == &req) {
                        *output = Some(result);
                        drop(entries);
                        refresh.refresh();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            entries,
            tx: Some(tx),
            thread: Some(thread),
        })
    }
    pub fn request(&self, req: Request) -> Option<Output> {
        let mut entries = self.entries.lock().unwrap();
        if let Some((_, result)) = entries.iter().find(|(key, _)| key == &req) {
            return result.clone();
        }
        if let Err(e) = self.tx.as_ref()?.try_send(req.clone()) {
            return match e {
                mpsc::TrySendError::Full(_) => None,
                mpsc::TrySendError::Disconnected(_) => Some(Err("Renderer stopped".into())),
            };
        }
        if entries.len() >= 8 {
            entries.pop_front();
        }
        entries.push_back((req, None));
        None
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.entries.lock().unwrap().clear();
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
