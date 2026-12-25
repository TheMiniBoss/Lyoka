//! A persistent drawing per Veka component, on the thread of the interface: it shows the last picture of
//! the scene and asks for the next one (see [`crate::stage`]).
use crate::{
    native::Host,
    preview::Request,
    stage::{Job, Screen, Stage},
    ui::{Arg, modify, verbatim, view as element},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
    sync::{Arc, PoisonError},
};
use veka_plugin::{Element, ViewCall, gpu};

thread_local! {
    static VIEWS: RefCell<HashMap<i64, Weak<RefCell<State>>>> = RefCell::default();
}

struct State {
    id: i64,
    stage: Rc<Stage>,
    screen: Arc<Screen>,
    request: Arc<Request>,
    revision: u64,
    rate: f32,
    last_time: Option<f64>,
    seconds: f32,
    redraw: Option<gpu::Redraw>,
    /// The scene and the size asked last.
    asked: Option<(u64, (u32, u32))>,
}
impl Drop for State {
    fn drop(&mut self) {
        self.stage.close(self.id);
    }
}

struct Drawing(Rc<RefCell<State>>);
impl gpu::GpuDrawing for Drawing {
    fn render(&mut self, t: &gpu::Frame) -> u32 {
        self.0.borrow_mut().draw(t).unwrap_or_else(|e| {
            eprintln!("Lyoka viewport: {e}");
            0
        })
    }
}

impl State {
    /// Shows the last picture. Another one is asked for when the scene or the size changed, or when the
    /// scene plays and its last picture was just shown: a view that is hidden asks for nothing.
    fn draw(&mut self, t: &gpu::Frame) -> Result<u32, String> {
        let redraw = gpu::Redraw(t.view);
        self.redraw = Some(redraw);
        let mut flags = 0;
        let mut next = false;
        match self.screen.take() {
            Some((picture, compositor, fresh)) => {
                let mut compositor = compositor.lock().unwrap_or_else(PoisonError::into_inner);
                if compositor.matches(t) {
                    compositor.present(t, &picture)?;
                    flags = gpu::DREW;
                    next = fresh && self.rate > 0.;
                } else {
                    // The view is now in another window.
                    self.asked = None;
                }
            }
            None => self.last_time = None,
        }
        if next && let Some(last) = self.last_time.replace(t.time) {
            self.seconds = (self.seconds + (t.time - last).max(0.) as f32 * self.rate) % 60.;
        }
        let wanted = (self.revision, (t.width, t.height));
        if next || self.asked != Some(wanted) {
            self.stage.post(Job {
                view: self.id,
                host: Host::of(t)?,
                request: self.request.clone(),
                revision: self.revision,
                seconds: self.seconds,
                size: wanted.1,
                screen: self.screen.clone(),
                redraw,
            });
            self.asked = Some(wanted);
        }
        Ok(flags)
    }

    fn update(&mut self, request: Request, rate: f32) {
        let changed = *self.request != request;
        if !changed && self.rate == rate {
            return;
        }
        if changed {
            self.seconds = 0.;
            self.request = Arc::new(request);
        }
        self.last_time = None;
        self.rate = rate;
        self.revision += 1;
        self.screen.change(self.revision);
        if let Some(redraw) = &self.redraw {
            redraw.request();
        }
    }
}

/// The scene, with what it waits for or what is wrong over its last picture.
fn layers(scene: Element, over: Option<Element>) -> Result<Element, String> {
    let layers = std::iter::once(scene).chain(over).collect();
    element(c"ZStack", vec![], layers)
}

fn message(error: &str) -> Result<Element, String> {
    let text = modify(
        verbatim(&format!("Lyoka | {error}")),
        c"font",
        vec![("style", Arg::Name("footnote"))],
    )?;
    let text = text.design_token("padding", "all", "small")?;
    let text = modify(
        text,
        c"background",
        vec![("paint", Arg::Token("WindowBackground"))],
    )?;
    // At the top leading corner of the scene.
    let place = vec![
        ("maxWidth", Arg::Number(f64::INFINITY)),
        ("maxHeight", Arg::Number(f64::INFINITY)),
        ("alignment", Arg::Name("topLeading")),
    ];
    modify(text, c"frame", place)
}

/// The view of a scene. While its code is not right (`request` has the reason), the last picture stays.
/// `None`: this Veka has no native views.
pub fn view(
    call: &mut ViewCall,
    id: i64,
    request: Result<Request, String>,
    rate: f32,
    stage: &Rc<Stage>,
) -> Option<Result<Element, String>> {
    let known = VIEWS.with_borrow_mut(|views| {
        views.retain(|_, s| s.strong_count() > 0);
        views.get(&id).and_then(Weak::upgrade)
    });
    let (state, wrong) = match (known, request) {
        (Some(state), Ok(request)) => {
            state.borrow_mut().update(request, rate);
            (state, None)
        }
        (Some(state), Err(e)) => (state, Some(e)),
        (None, Err(e)) => return Some(Err(e)),
        (None, Ok(request)) => {
            let state = Rc::new(RefCell::new(State {
                id,
                stage: stage.clone(),
                screen: Arc::default(),
                request: Arc::new(request),
                revision: 0,
                rate,
                seconds: 0.,
                last_time: None,
                redraw: None,
                asked: None,
            }));
            VIEWS.with_borrow_mut(|views| views.insert(id, Rc::downgrade(&state)));
            (state, None)
        }
    };
    let scene = call.gpu_view("lyoka", Drawing(state.clone()))?;
    let screen = state.borrow().screen.clone();
    let wrong = wrong.or_else(|| screen.error());
    Some(match (wrong, screen.has_picture()) {
        (None, true) => layers(scene, None),
        (None, false) => {
            element(c"ProgressView", vec![], vec![]).and_then(|wait| layers(scene, Some(wait)))
        }
        (Some(e), true) => message(&e).and_then(|text| layers(scene, Some(text))),
        (Some(e), false) => Err(e),
    })
}
