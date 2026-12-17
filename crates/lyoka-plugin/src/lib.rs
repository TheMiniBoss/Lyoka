//! Veka runtime views for declarative Lyoka scenes.
use lyoka_core::Vec3;
use lyoka_vk::{build, catalog::COMPONENTS, name};
use veka_plugin::{Element, Plugin, ViewCall};
fn init(plugin: &mut Plugin) -> Result<(), String> {
    plugin.view("Scene", scene_view)?;
    for component in COMPONENTS {
        plugin.view(component.name, |_| {
            Err("expected a direct child of lyoka.Scene".into())
        })?;
    }
    Ok(())
}

veka_plugin::veka_plugin!(init);

fn scene_view(call: &mut ViewCall) -> Result<Element, String> {
    if !call.args().is_empty() {
        return Err("lyoka.Scene takes no arguments".into());
    }
    let children = call
        .child_views()
        .into_iter()
        .enumerate()
        .map(|(index, child)| {
            child.ok_or_else(|| format!("child {} must be a Lyoka declaration", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let built = build(&children)?;
    let mut rows = vec![Element::text(
        "Lyoka | Scene inspection (world positions in meters)",
    )];
    for (view, entity) in children.iter().zip(built.entities) {
        let position = built
            .scene
            .global_transform(entity)
            .map_err(|e| e.to_string())?
            .transform_point3(Vec3::ZERO);
        rows.push(Element::text(&format!(
            "{} {}  [{}, {}, {}]",
            view.name.trim_start_matches("lyoka."),
            name(view)?,
            position.x,
            position.y,
            position.z
        )));
    }
    Ok(Element::vstack(6.0, rows))
}
