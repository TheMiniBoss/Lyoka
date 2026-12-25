//! Native Veka scene views with a readback fallback.
mod bridge;
mod editor;
#[cfg(any(windows, target_os = "macos"))]
mod native;
mod preview;
mod ui;
#[cfg(any(windows, target_os = "macos"))]
mod viewport;

use lyoka_vk::{catalog::COMPONENTS, playback_rate};
use preview::{Request, Worker};
use std::cell::OnceCell;
use veka_plugin::{Element, Plugin, ViewCall};

fn init(plugin: &mut Plugin) -> Result<(), String> {
    let refresh = plugin.refresher();
    let worker = OnceCell::new();
    plugin.view("Scene", move |call| scene_view(call, &worker, &refresh))?;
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

fn scene_view(
    call: &mut ViewCall,
    worker: &OnceCell<Result<Worker, String>>,
    refresh: &veka_plugin::Refresher,
) -> Result<Element, String> {
    use std::sync::atomic::{AtomicI64, Ordering};
    static NEXT: AtomicI64 = AtomicI64::new(1);
    #[cfg(any(windows, target_os = "macos"))]
    let id = bridge::view_id(NEXT.fetch_add(1, Ordering::Relaxed))?;
    let rate = playback_rate(call.args())?;
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = rate;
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
    let request = Request {
        base,
        root,
        children,
    };
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::var_os("LYOKA_CPU_PREVIEW").is_none() {
        if let Ok(element) = viewport::view(call, id, &request, rate, refresh) {
            return Ok(element);
        }
    }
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
