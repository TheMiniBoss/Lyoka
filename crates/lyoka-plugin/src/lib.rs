//! Native Veka scene views with a readback fallback.
mod bridge;
mod editor;
#[cfg(any(windows, target_os = "macos"))]
mod native;
mod preview;
#[cfg(any(windows, target_os = "macos"))]
mod stage;
mod ui;
#[cfg(any(windows, target_os = "macos"))]
mod viewport;

use lyoka_vk::{catalog::COMPONENTS, playback_rate};
use preview::{Request, Worker};
use std::cell::OnceCell;
#[cfg(any(windows, target_os = "macos"))]
use std::rc::Rc;
use veka_plugin::{Element, Plugin, ViewCall};

fn init(plugin: &mut Plugin) -> Result<(), String> {
    let refresh = plugin.refresher();
    let worker = OnceCell::new();
    #[cfg(any(windows, target_os = "macos"))]
    let stage = OnceCell::new();
    plugin.view("Scene", move |call| {
        #[cfg(any(windows, target_os = "macos"))]
        if std::env::var_os("LYOKA_CPU_PREVIEW").is_none()
            && let Some(view) = native_view(call, &stage, &refresh)
        {
            return view;
        }
        scene_view(call, &worker, &refresh)
    })?;
    for component in COMPONENTS {
        plugin.view(component.name, |_| {
            Err("expected a child of lyoka.Scene".into())
        })?;
    }
    if veka_plugin::editor::is_editor() {
        plugin.view("Hierarchy", editor::hierarchy)?;
        plugin.view("Inspector", editor::inspector)?;
    }
    Ok(())
}
veka_plugin::veka_plugin!(init);

/// The scene written in the code, once checked.
fn request(call: &mut ViewCall) -> Result<Request, String> {
    let children = call
        .child_views()
        .into_iter()
        .enumerate()
        .map(|(index, child)| {
            child.ok_or_else(|| format!("child {} must be a Lyoka declaration", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    lyoka::scene::from_views(&children)?;
    let base = call
        .source_dir()
        .or_else(|| std::env::var_os("LYOKA_ASSET_ROOT").map(Into::into))
        .or_else(|| std::env::current_dir().ok())
        .ok_or("missing source directory")?;
    let root = call.project_dir().unwrap_or_else(|| base.clone());
    Ok(Request {
        base,
        root,
        children,
    })
}

/// The scene drawn by the graphics card of the window, or `None` when this Veka cannot show it.
#[cfg(any(windows, target_os = "macos"))]
fn native_view(
    call: &mut ViewCall,
    stage: &OnceCell<Result<Rc<stage::Stage>, String>>,
    refresh: &veka_plugin::Refresher,
) -> Option<Result<Element, String>> {
    use std::sync::atomic::{AtomicI64, Ordering};
    static NEXT: AtomicI64 = AtomicI64::new(1);
    // Before anything that can fail: Veka finds the states of a view by their order.
    let id = match bridge::view_id(NEXT.fetch_add(1, Ordering::Relaxed)) {
        Ok(id) => id,
        Err(e) => return Some(Err(e)),
    };
    let stage = stage
        .get_or_init(|| stage::Stage::start(refresh.clone()).map(Rc::new))
        .as_ref()
        .ok()?;
    let rate = playback_rate(call.args());
    let request = request(call).and_then(|request| rate.clone().map(|_| request));
    viewport::view(call, id, request, rate.unwrap_or(0.), stage)
}

/// The scene drawn without the window, then read back as an image.
fn scene_view(
    call: &mut ViewCall,
    worker: &OnceCell<Result<Worker, String>>,
    refresh: &veka_plugin::Refresher,
) -> Result<Element, String> {
    playback_rate(call.args())?;
    let request = request(call)?;
    let worker = worker
        .get_or_init(|| Worker::start(refresh.clone()))
        .as_ref()
        .map_err(Clone::clone)?;
    match worker.request(request) {
        Some(Ok(frame)) => bridge::image(&frame.pixels),
        Some(Err(error)) => Ok(Element::text(&format!("Lyoka | {error}"))),
        None => bridge::placeholder("Lyoka | Rendering preview..."),
    }
}
