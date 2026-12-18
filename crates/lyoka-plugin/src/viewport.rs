//! A persistent drawing per Veka component. Re-evaluations update its input.
use crate::{
    native::Native,
    preview::{Engine, Request},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use veka_plugin::{Element, Refresher, ViewCall, gpu};

thread_local! {
    static VIEWS:RefCell<HashMap<i64,Weak<RefCell<State>>>>=RefCell::default();
}
struct State {
    request: Request,
    playing: bool,
    last_time: Option<f64>,
    seconds: Rc<Cell<f32>>,
    positions: Vec<[f32; 3]>,
    redraw: Option<gpu::Redraw>,
    engine: Engine,
    native: Option<Native>,
    error: Option<String>,
    refresh: Refresher,
}
struct Drawing(Rc<RefCell<State>>);
impl gpu::GpuDrawing for Drawing {
    fn render(&mut self, t: &gpu::Frame) -> u32 {
        let mut state = self.0.borrow_mut();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.draw(t)))
            .unwrap_or_else(|_| Err("Native drawing failed".into()));
        match result {
            Ok(flags) => flags,
            Err(e) => {
                eprintln!("Lyoka viewport: {e}");
                state.error = Some(e);
                state.refresh.refresh();
                0
            }
        }
    }
}
impl State {
    fn draw(&mut self, t: &gpu::Frame) -> Result<u32, String> {
        self.redraw = Some(gpu::Redraw(t.view));
        if self.native.as_ref().is_none_or(|n| !n.matches(t)) {
            self.native = Some(Native::new(t)?);
        }
        let mut time = self.seconds.get();
        if self.playing {
            if let Some(last) = self.last_time.replace(t.time) {
                time = (time + (t.time - last).max(0.) as f32) % 60.;
            }
            self.seconds.set(time);
        }
        let (frame, scene) = self.engine.sample(&self.request, time)?;
        self.native.as_mut().unwrap().draw(t, &frame)?;
        self.positions = scene
            .nodes
            .iter()
            .map(|n| n.world.w_axis.truncate().to_array())
            .collect();
        Ok(gpu::DREW | if self.playing { gpu::AGAIN } else { 0 })
    }
}
pub struct Viewport {
    pub element: Element,
    pub seconds: Rc<Cell<f32>>,
    pub positions: Vec<[f32; 3]>,
}
pub fn view(
    call: &mut ViewCall,
    id: i64,
    request: &Request,
    playing: bool,
    refresh: &Refresher,
) -> Result<Viewport, String> {
    let state = VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        views.retain(|_, s| s.strong_count() > 0);
        if let Some(state) = views.get(&id).and_then(Weak::upgrade) {
            return state;
        }
        let state = Rc::new(RefCell::new(State {
            request: request.clone(),
            playing,
            seconds: Rc::new(Cell::new(request.tick as f32 * 0.1)),
            last_time: None,
            positions: Vec::new(),
            redraw: None,
            engine: Engine::default(),
            native: None,
            error: None,
            refresh: refresh.clone(),
        }));
        views.insert(id, Rc::downgrade(&state));
        state
    });
    let element = call
        .gpu_view("lyoka", Drawing(state.clone()))
        .ok_or("GPU views unavailable")?;
    let mut s = state.borrow_mut();
    if s.request != *request || s.playing != playing {
        if s.request.tick != request.tick || !playing {
            s.seconds.set(request.tick as f32 * 0.1);
        }
        s.last_time = None;
        s.playing = playing;
        s.request = request.clone();
        s.positions.clear();
        s.error = None;
        if let Some(redraw) = &s.redraw {
            redraw.request();
        }
    }
    if let Some(e) = &s.error {
        return Err(e.clone());
    }
    Ok(Viewport {
        element,
        seconds: s.seconds.clone(),
        positions: s.positions.clone(),
    })
}
