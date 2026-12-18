//! Runtime views and optional inline controls inside Veka's project preview.
mod bridge;
mod native;
mod preview;
mod viewport;

use bridge::Control;
use lyoka_vk::{Value, catalog::COMPONENTS, name, preview_enabled};
use preview::{Request, Worker};
use std::cell::OnceCell;
use veka_plugin::{Element, Plugin, ViewCall};

fn init(plugin: &mut Plugin) -> Result<(), String> {
    let refresh = plugin.refresher();
    let worker = OnceCell::new();
    plugin.view("Scene", move |call| {
        let worker = worker
            .get_or_init(|| Worker::start(refresh.clone()))
            .as_ref()
            .map_err(Clone::clone)?;
        scene_view(call, worker, &refresh)
    })?;
    for component in COMPONENTS {
        plugin.view(component.name, |_| {
            Err("expected a child of lyoka.Scene".into())
        })?;
    }
    Ok(())
}
veka_plugin::veka_plugin!(init);

fn scene_view(
    call: &mut ViewCall,
    worker: &Worker,
    refresh: &veka_plugin::Refresher,
) -> Result<Element, String> {
    let controls = preview_enabled(call.args())?;
    let children = call
        .child_views()
        .into_iter()
        .enumerate()
        .map(|(index, child)| {
            child.ok_or_else(|| format!("child {} must be a Lyoka declaration", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let scene = lyoka::scene::from_views(&children)?;
    let camera = scene
        .nodes
        .iter()
        .position(|v| v.declaration.name == "lyoka.Camera")
        .unwrap_or(0);
    use std::sync::atomic::{AtomicI64, Ordering};
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let id = Control::new(NEXT.fetch_add(1, Ordering::Relaxed))?.get();
    let play = Control::new(0)?;
    let angle = Control::new(0)?;
    let zoom = Control::new(0)?;
    let tick = Control::new(0)?;
    let select = Control::new(camera as i64)?;
    let revision = Control::new(0)?;
    let read = |state: Control| if controls { state.get() } else { 0 };
    let mut rows = Vec::new();
    if controls {
        let a = angle.get();
        let z = zoom.get();
        let t = tick.get();
        rows.push(Element::hstack(
            6.,
            vec![
                Element::text("Lyoka  /  3D"),
                angle.button("Orbit left", (a - 15).rem_euclid(360)),
                angle.button("Orbit right", (a + 15) % 360),
                zoom.button("Zoom -", (z - 1).max(-8)),
                zoom.button("Zoom +", (z + 1).min(12)),
                Element::button("Reset", move || {
                    angle.set(0);
                    zoom.set(0);
                    tick.set(0);
                    play.set(0);
                }),
            ],
        ));
        rows.push(Element::hstack(
            6.,
            vec![
                Element::text(&format!("Time  {:.1} s", t as f32 * 0.1)),
                tick.button("-0.1 s", (t - 1).max(0)),
                tick.button("+0.1 s", (t + 1).min(600)),
                tick.button("+1 s", (t + 10).min(600)),
                revision.button("Reload assets", revision.get().wrapping_add(1)),
            ],
        ));
    }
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
        angle: read(angle),
        zoom: read(zoom),
        tick: read(tick),
        revision: read(revision),
    };
    let playing = read(play) != 0;
    let native = if std::env::var_os("LYOKA_CPU_PREVIEW").is_none() {
        Some(viewport::view(call, id, &request, playing, refresh))
    } else {
        None
    };
    let output = if matches!(native, Some(Ok(_))) {
        None
    } else {
        worker.request(request)
    };
    let viewport = native.as_ref().and_then(|v| v.as_ref().ok());
    if controls && !scene.nodes.is_empty() {
        let i = (select.get() as usize).min(scene.nodes.len() - 1);
        let node = &scene.nodes[i];
        let d = &node.declaration;
        let count = scene.nodes.len();
        let parent = d.arg("parent").and_then(Value::as_str).unwrap_or("Scene");
        let p = match &output {
            Some(Ok(frame)) => frame.positions[i],
            _ => viewport
                .and_then(|v| v.positions.get(i))
                .copied()
                .unwrap_or_else(|| node.world.w_axis.truncate().to_array()),
        };
        rows.push(Element::hstack(
            6.,
            vec![
                select.button("Previous", ((i + count - 1) % count) as i64),
                select.button("Next", ((i + 1) % count) as i64),
                Element::text(&format!(
                    "{}/{}  {} / {} {}  {:?}",
                    i + 1,
                    count,
                    parent,
                    d.name.trim_start_matches("lyoka."),
                    name(d)?,
                    p.map(|n| (n * 100.).round() / 100.)
                )),
            ],
        ));
    }
    if let Some(Ok(view)) = native {
        if !controls {
            return Ok(view.element);
        }
        let clock = view.seconds;
        rows.push(Element::hstack(
            6.,
            vec![
                Element::text("GPU"),
                Element::button(if playing { "Pause" } else { "Play" }, move || {
                    if playing {
                        tick.set((clock.get() * 10.).round() as i64);
                    }
                    play.set(i64::from(!playing));
                }),
                Element::button("Stop", move || {
                    play.set(0);
                    tick.set(0);
                }),
            ],
        ));
        rows.push(view.element);
        return Ok(Element::vstack(6., rows));
    }
    if controls && let Some(Err(e)) = native {
        rows.push(Element::text(&format!("CPU preview | {e}")));
    }
    let content = match output {
        Some(Ok(frame)) => bridge::image(&frame.pixels)?,
        Some(Err(error)) => Element::text(&format!("Lyoka | {error}")),
        None => bridge::placeholder("Lyoka | Rendering preview...")?,
    };
    if !controls {
        return Ok(content);
    }
    rows.push(content);
    Ok(Element::vstack(6., rows))
}
