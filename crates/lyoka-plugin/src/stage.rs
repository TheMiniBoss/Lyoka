//! The thread that loads and draws the scenes of the native views. The interface leaves the last state of
//! each view and takes the last complete picture. It never waits.
use crate::{
    native::{self, Compositor, Host, Painter, Picture},
    preview::{Engine, Request},
};
use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};
use veka_plugin::{Refresher, gpu::Redraw};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub type Sample = (lyoka::render::Frame, lyoka::scene::Scene);

/// Geometry is delivered with the exact picture it produced.
#[derive(Clone)]
pub struct Presentation {
    pub picture: Arc<Picture>,
    pub compositor: Arc<Mutex<Compositor>>,
    pub sample: Option<Arc<Sample>>,
    pub revision: u64,
    pub size: (u32, u32),
}

/// What both threads know of a view.
#[derive(Default)]
pub struct Screen(Mutex<Shown>);
#[derive(Default)]
struct Shown {
    latest: Option<Presentation>,
    /// `latest` was not taken yet.
    fresh: bool,
    /// The scene the interface wants. An error of an older one is not shown.
    revision: u64,
    error: Option<String>,
}
impl Screen {
    /// The interface wants another scene.
    pub fn change(&self, revision: u64) {
        let mut shown = lock(&self.0);
        shown.revision = revision;
        shown.error = None;
    }
    pub fn error(&self) -> Option<String> {
        lock(&self.0).error.clone()
    }
    pub fn has_picture(&self) -> bool {
        lock(&self.0).latest.is_some()
    }
    /// The last complete picture, and whether it is a new one.
    pub fn take(&self) -> Option<(Presentation, bool)> {
        let mut shown = lock(&self.0);
        let fresh = std::mem::take(&mut shown.fresh);
        Some((shown.latest.clone()?, fresh))
    }
}

/// A picture to draw.
pub struct Job {
    pub feedback: lyoka::input::Feedback,
    pub view: i64,
    pub host: Host,
    pub request: Arc<Request>,
    pub revision: u64,
    pub seconds: f32,
    pub size: (u32, u32),
    pub screen: Arc<Screen>,
    pub redraw: Redraw,
}

#[derive(Default)]
struct Board {
    /// At most one per view: a newer one replaces it.
    jobs: Vec<Job>,
    closed: Vec<i64>,
    stop: bool,
}
type Shared = Arc<(Mutex<Board>, Condvar)>;

pub struct Stage {
    shared: Shared,
    thread: Option<thread::JoinHandle<()>>,
}
impl Stage {
    pub fn start(refresh: Refresher) -> Result<Self, String> {
        let shared = Shared::default();
        let board = shared.clone();
        let thread = thread::Builder::new()
            .name("Lyoka scenes".into())
            .spawn(move || run(&board, &refresh))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn post(&self, job: Job) {
        let mut board = lock(&self.shared.0);
        match board.jobs.iter_mut().find(|j| j.view == job.view) {
            Some(waiting) => *waiting = job,
            None => board.jobs.push(job),
        }
        self.shared.1.notify_one();
    }

    /// The view is gone.
    pub fn close(&self, view: i64) {
        let mut board = lock(&self.shared.0);
        board.jobs.retain(|j| j.view != view);
        board.closed.push(view);
        self.shared.1.notify_one();
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        lock(&self.shared.0).stop = true;
        self.shared.1.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The device of a window.
struct Device {
    host: Host,
    painter: Painter,
    compositor: Arc<Mutex<Compositor>>,
    /// The device of `compositor`, reached without its lock.
    reader: wgpu::Device,
}

#[derive(Default)]
struct Player {
    engine: Engine,
    pictures: Vec<Arc<Picture>>,
    size: (u32, u32),
}

/// The pictures of a view: one shown, one that the graphics card may still read, one to draw, and a spare.
const PICTURES: usize = 4;

impl Player {
    /// A picture that nobody reads.
    fn free(&mut self, device: &Device, size: (u32, u32)) -> Result<Arc<Picture>, String> {
        if self.size != size {
            self.pictures.clear();
            self.size = size;
        }
        for _ in 0..2000 {
            // Runs the callbacks of the pictures read since.
            let _ = device.reader.poll(wgpu::PollType::Poll);
            if let Some(free) = self.pictures.iter().find(|p| Arc::strong_count(p) == 1) {
                return Ok(free.clone());
            }
            if self.pictures.len() < PICTURES {
                let picture = Arc::new(device.painter.picture(&device.host, size)?);
                self.pictures.push(picture.clone());
                return Ok(picture);
            }
            thread::sleep(Duration::from_millis(1));
        }
        Err("The graphics card does not answer".into())
    }
}

#[derive(Default)]
struct Worker {
    /// Kept when their views go: opening a device compiles the shaders again.
    devices: Vec<Device>,
    players: HashMap<i64, Player>,
    /// The engine of the last view gone, with its models and textures. A view that comes back, once its
    /// code is right again, takes it.
    spare: Option<Engine>,
}

/// Devices kept: one per window that shows scenes.
const DEVICES: usize = 4;

fn run(shared: &Shared, refresh: &Refresher) {
    let mut worker = Worker::default();
    loop {
        let (job, closed) = {
            let mut board = lock(&shared.0);
            while !board.stop && board.jobs.is_empty() && board.closed.is_empty() {
                board = shared.1.wait(board).unwrap_or_else(PoisonError::into_inner);
            }
            if board.stop {
                return;
            }
            let job = (!board.jobs.is_empty()).then(|| board.jobs.remove(0));
            (job, std::mem::take(&mut board.closed))
        };
        for view in closed {
            if let Some(player) = worker.players.remove(&view) {
                worker.spare = Some(player.engine);
            }
        }
        let Some(job) = job else { continue };
        let result = catch_unwind(AssertUnwindSafe(|| worker.draw(&job))).unwrap_or_else(|_| {
            // A lost device or a broken scene: start again from nothing.
            worker = Worker::default();
            Err("Native drawing failed".into())
        });
        let tell = {
            let mut shown = lock(&job.screen.0);
            let current = shown.revision == job.revision;
            match result {
                Ok(latest) => {
                    // The interface shows that it waits until the first picture, and the last error.
                    let tell = shown.latest.is_none() || current && shown.error.take().is_some();
                    shown.latest = Some(latest);
                    shown.fresh = true;
                    tell
                }
                Err(e) if current && shown.error.as_ref() != Some(&e) => {
                    eprintln!("Lyoka viewport: {e}");
                    shown.error = Some(e);
                    true
                }
                Err(_) => false,
            }
        };
        if tell {
            refresh.refresh();
        }
        job.redraw.request();
    }
}

impl Worker {
    fn draw(&mut self, job: &Job) -> Result<Presentation, String> {
        let index = match self.devices.iter().position(|d| d.host.same(&job.host)) {
            Some(index) => index,
            None => {
                let (painter, compositor) = native::open(&job.host)?;
                if self.devices.len() >= DEVICES {
                    self.devices.remove(0);
                }
                self.devices.push(Device {
                    host: job.host.clone(),
                    painter,
                    reader: compositor.device(),
                    compositor: Arc::new(Mutex::new(compositor)),
                });
                self.devices.len() - 1
            }
        };
        let device = &self.devices[index];
        let spare = &mut self.spare;
        let player = self.players.entry(job.view).or_insert_with(|| Player {
            engine: spare.take().unwrap_or_default(),
            ..Default::default()
        });
        let (mut frame, scene) = player.engine.sample(&job.request, job.seconds)?;
        job.feedback.apply(&mut frame, &scene)?;
        let picture = player.free(device, job.size)?;
        device.painter.draw(&frame, &picture)?;
        let sample = scene
            .nodes
            .iter()
            .any(|n| n.declaration.name == "lyoka.InputTarget")
            .then(|| Arc::new((frame, scene)));
        Ok(Presentation {
            picture,
            compositor: device.compositor.clone(),
            sample,
            revision: job.revision,
            size: job.size,
        })
    }
}
