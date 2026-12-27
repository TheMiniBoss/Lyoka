use crate::scene;
use lyoka_assets::{Assets, Material};
use lyoka_core::Vec3;
use lyoka_render::{Frame, Object, Primitive, Renderer};
use lyoka_vk::{ChildView, Value};
use std::path::Path;

pub(crate) fn color(node: &ChildView) -> Vec3 {
    let Some(hex) = node.arg("color").and_then(Value::as_str) else {
        return Vec3::ONE;
    };
    linear(hex)
}
pub(crate) fn linear(hex: &str) -> Vec3 {
    // The shared declaration validator requires #RRGGBB.
    let channel = |start: usize| {
        let v = u8::from_str_radix(&hex[start..start + 2], 16).unwrap() as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(channel(1), channel(3), channel(5))
}
fn light_color(node: &ChildView) -> Vec3 {
    color(node) * lyoka_render::luma::temperature(number(node, "temperature", 6500.))
}

fn primitive(name: &str) -> Option<Primitive> {
    match name {
        "lyoka.Cube" => Some(Primitive::Cube),
        "lyoka.Plane" => Some(Primitive::Plane),
        "lyoka.Sphere" => Some(Primitive::Sphere),
        "lyoka.Cylinder" => Some(Primitive::Cylinder),
        "lyoka.Cone" => Some(Primitive::Cone),
        "lyoka.Capsule3D" => Some(Primitive::Capsule),
        _ => None,
    }
}

/// Summarize geometry before culling and report asset errors for each scene.
pub fn stats(source: &str, base: &Path, assets: &mut Assets) -> Result<serde_json::Value, String> {
    let scenes = scene::parse(source)?;
    let mut components = std::collections::BTreeMap::new();
    let mut vertices = 0;
    let mut draws = 0;
    let mut instances = 0;
    let mut load_errors = Vec::new();
    for scene in &scenes {
        for node in &scene.nodes {
            *components
                .entry(node.declaration.name.clone())
                .or_insert(0_usize) += 1;
        }
    }
    let count = scenes.len();
    for scene in scenes {
        match prepare_scene(scene, base, assets, 0.) {
            Ok((frame, _)) => {
                vertices += frame.vertex_count();
                draws += frame.draw_count();
                instances += frame.objects.len() + frame.meshes.len();
            }
            Err(e) => load_errors.push(e),
        }
    }
    Ok(
        serde_json::json!({"sceneCount":count,"nodeCount":components.values().sum::<usize>(),
        "components":components,"loadErrors":load_errors,
        "geometry":{"vertices":vertices,"triangles":vertices/3,"instances":instances},
        "render":{"estimatedDrawCalls":draws,"samplesPerPixel":lyoka_render::SAMPLES}}),
    )
}

pub(crate) fn number(node: &ChildView, key: &str, default: f32) -> f32 {
    node.arg(key)
        .and_then(Value::as_number)
        .map_or(default, |x| x as f32)
}

fn surface(
    node: &ChildView,
    mat: &mut Material,
    assets: &mut Assets,
    base: &Path,
) -> Result<(), String> {
    if node.arg("color").is_some() {
        mat.color = color(node);
    }
    mat.metallic = number(node, "metallic", mat.metallic);
    mat.roughness = number(node, "roughness", mat.roughness);
    if let Some(Value::Bool(unlit)) = node.arg("unlit") {
        mat.unlit = *unlit;
    }
    if let Some(hex) = node.arg("emissiveColor").and_then(Value::as_str) {
        mat.emissive = linear(hex);
    } else if node.arg("emissiveTexture").is_some() && mat.emissive == Vec3::ZERO {
        mat.emissive = Vec3::ONE;
    }
    mat.emissive_intensity = number(node, "emissiveIntensity", mat.emissive_intensity);
    if let Some(Value::Bool(value)) = node.arg("transparent") {
        mat.transparent = *value;
    }
    mat.opacity = number(node, "opacity", mat.opacity);
    mat.opacity_threshold = number(node, "opacityThreshold", mat.opacity_threshold);
    mat.normal_scale = number(node, "normalScale", mat.normal_scale);
    mat.occlusion_strength = number(node, "occlusionStrength", mat.occlusion_strength);
    if let Some(path) = node.arg("emissiveTexture").and_then(Value::as_str) {
        mat.emissive_map = Some(assets.texture(base, path)?);
    }
    if let Some(path) = node.arg("occlusionTexture").and_then(Value::as_str) {
        mat.occlusion = Some(assets.texture(base, path)?);
    }
    if let Some(path) = node.arg("texture").and_then(Value::as_str) {
        mat.albedo = Some(assets.texture(base, path)?);
    }
    if let Some(path) = node.arg("metallicRoughnessTexture").and_then(Value::as_str) {
        mat.orm = Some(assets.texture(base, path)?);
    }
    if let Some(path) = node.arg("normalTexture").and_then(Value::as_str) {
        mat.normal = Some(assets.texture(base, path)?);
    }
    Ok(())
}

#[cfg(test)]
fn frame(source: &str) -> Result<Frame, String> {
    load(
        source,
        Path::new("."),
        &mut Assets::new(Path::new("."))?,
        0.,
    )
}

/// Build one renderable frame at a time in seconds relative to the authored pose.
pub fn load(source: &str, base: &Path, assets: &mut Assets, time: f32) -> Result<Frame, String> {
    prepare(source, base, assets, time).map(|p| p.0)
}

/// Like [load], also returning the simulated scene for inspection.
pub fn prepare(
    source: &str,
    base: &Path,
    assets: &mut Assets,
    time: f32,
) -> Result<(Frame, scene::Scene), String> {
    let mut scenes = scene::parse(source)?;
    if scenes.len() != 1 {
        return Err("render expects a file with exactly one lyoka.Scene".into());
    }
    prepare_scene(scenes.remove(0), base, assets, time)
}

/// Sample an evaluated scene, including simulation, for a native plugin view.
pub fn prepare_scene(
    scene: scene::Scene,
    base: &Path,
    assets: &mut Assets,
    time: f32,
) -> Result<(Frame, scene::Scene), String> {
    Playback::default().sample(scene, base, assets, time)
}

/// One named clip cue reached since the preceding sample.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerEvent {
    /// Name of the Model or ClipTrack.
    pub owner: String,
    /// Name of the ClipMarker.
    pub marker: String,
    /// Counts in each playback direction.
    pub crossings: lyoka_assets::MarkerCrossings,
}

/// Keep terrain and simulation state across successive samples of a native view.
/// Reset the player after external asset edits.
#[derive(Default)]
pub struct Playback {
    key: Option<(std::path::PathBuf, Vec<ChildView>)>,
    terrain: Vec<lyoka_assets::Mesh>,
    terrain_count: usize,
    rounded: std::collections::HashMap<u32, std::sync::Arc<[lyoka_assets::Vertex]>>,
    simulation: Option<crate::physics::Simulation>,
    previous_time: Option<f32>,
    marker_events: Vec<MarkerEvent>,
    clip_events: Vec<(String, lyoka_assets::ClipEvent)>,
}
impl Playback {
    /// Named cues reached during this sample, grouped by track in declaration order.
    pub fn marker_events(&self) -> &[MarkerEvent] {
        &self.marker_events
    }

    /// Model names and transitions since the preceding sample. The first
    /// sample, a scene change and a backward seek establish a new baseline.
    pub fn clip_events(&self) -> &[(String, lyoka_assets::ClipEvent)] {
        &self.clip_events
    }

    /// Advance to an absolute time. Backward seeks rebuild the physics world.
    pub fn sample(
        &mut self,
        mut scene: scene::Scene,
        base: &Path,
        assets: &mut Assets,
        time: f32,
    ) -> Result<(Frame, scene::Scene), String> {
        self.clip_events.clear();
        self.marker_events.clear();
        let mut marker_events = Vec::new();
        let mut markers = std::collections::HashMap::<String, Vec<(String, f64)>>::new();
        let mut events = Vec::new();
        crate::timeline::filter_enabled(&mut scene)?;
        let mut frame = Frame::default();
        let paths = scene
            .nodes
            .iter()
            .filter_map(|n| n.declaration.arg("source").and_then(Value::as_str))
            .collect::<Vec<_>>();
        if paths.len() > 1 {
            assets.preload(base, &paths)?;
        }
        let changed = self.key.as_ref().is_none_or(|(folder, nodes)| {
            folder != base || nodes.iter().ne(scene.nodes.iter().map(|n| &n.declaration))
        });
        if changed {
            self.previous_time = None;
            self.rounded.clear();
            self.terrain_count = crate::terra::build(&scene, base, assets, &mut frame)?;
            self.key = Some((
                base.into(),
                scene.nodes.iter().map(|n| n.declaration.clone()).collect(),
            ));
            self.terrain = frame.meshes.clone();
            self.simulation = None;
        } else {
            frame.meshes.clone_from(&self.terrain);
        }
        crate::physics::simulate(
            &mut self.simulation,
            &mut scene,
            time,
            &frame.meshes[..self.terrain_count],
        )?;
        crate::timeline::sample(&mut scene, time)?;
        let mut camera = false;
        let mut light = false;
        let mut environment = false;
        let mut controls =
            std::collections::HashMap::<String, Vec<lyoka_assets::BlendShapeOverride>>::new();
        let mut tracks = std::collections::HashMap::<String, Vec<ChildView>>::new();
        let mut overrides = std::collections::HashMap::new();
        for n in &scene.nodes {
            if n.declaration.name == "lyoka.BlendShape" {
                let d = &n.declaration;
                let label = |key| {
                    d.arg(key)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| format!("missing BlendShape {key}"))
                };
                controls.entry(label("parent")?).or_default().push(
                    lyoka_assets::BlendShapeOverride {
                        node: label("node")?,
                        target: label("target")?,
                        weight: number(d, "weight", f32::NAN),
                    },
                );
            }
            if n.declaration.name == "lyoka.ClipMarker" {
                let cue = &n.declaration;
                let parent = cue
                    .arg("parent")
                    .and_then(Value::as_str)
                    .ok_or("missing marker parent")?;
                // Match the precision of scene timestamps and glTF keys.
                let at = f64::from(number(cue, "time", f32::NAN));
                markers
                    .entry(parent.into())
                    .or_default()
                    .push((lyoka_vk::name(cue)?.into(), at));
            }
            if n.declaration.name == "lyoka.ClipTrack" {
                let parent = n
                    .declaration
                    .arg("parent")
                    .and_then(Value::as_str)
                    .ok_or("missing track parent")?;
                tracks
                    .entry(parent.into())
                    .or_default()
                    .push(n.declaration.clone());
            }
            if n.declaration.name == "lyoka.Material" {
                let target = n
                    .declaration
                    .arg("parent")
                    .and_then(Value::as_str)
                    .ok_or("missing material parent")?;
                if overrides
                    .insert(target.to_owned(), n.declaration.clone())
                    .is_some()
                {
                    return Err(format!("duplicate material on {target}"));
                }
            }
        }
        let mut terrain_index = 0;
        let mut tree_index = self.terrain_count;
        for entry in &mut scene.nodes {
            let node = &entry.declaration;
            let world = entry.world;
            let shape = match node.name.as_str() {
                "lyoka.Entity" | "lyoka.Material" | "lyoka.RigidBody" => {
                    continue;
                }
                "lyoka.InputTarget" => continue,
                "lyoka.ClipTrack" | "lyoka.ClipMarker" | "lyoka.BlendShape" => continue,
                "lyoka.Landscape" => {
                    entry.terrain = Some(terrain_index);
                    terrain_index += 1;
                    let trees = number(node, "vegetation", 0.) as usize;
                    entry.meshes = tree_index..tree_index + trees;
                    tree_index += trees;
                    continue;
                }
                "lyoka.Particles" => {
                    let first = frame.objects.len();
                    crate::particles::emit(entry, time, &mut frame)?;
                    entry.objects = first..frame.objects.len();
                    continue;
                }
                "lyoka.Environment" => {
                    if environment {
                        return Err("only one environment per scene".into());
                    }
                    environment = true;
                    frame.exposure = number(node, "exposure", 1.);
                    frame.bloom = number(node, "bloom", 0.);
                    frame.vignette = number(node, "vignette", 0.);
                    frame.fog = number(node, "fog", 0.);
                    if let Some(s) = node.arg("sky").and_then(Value::as_str) {
                        frame.sky = linear(s);
                    }
                    if let Some(path) = node.arg("hdr").and_then(Value::as_str) {
                        frame.environment = Some(assets.environment(base, path)?);
                    }
                    continue;
                }
                "lyoka.Model" => {
                    let path = node
                        .arg("source")
                        .and_then(Value::as_str)
                        .ok_or("missing model source")?;
                    let weights = match node.arg("blendShapeWeights") {
                        Some(Value::List(list)) => Some(
                            list.iter()
                                .map(|v| v.as_number().unwrap() as f32)
                                .collect::<Vec<_>>(),
                        ),
                        _ => None,
                    };
                    let model = assets.model(base, path)?;
                    let name = lyoka_vk::name(node)?;
                    let mut layers = Vec::new();
                    let extra = tracks.remove(name).unwrap_or_default();
                    for track in std::iter::once(node).chain(&extra) {
                        if let Some(layer) = clip_layer(
                            &model,
                            track,
                            time,
                            self.previous_time,
                            &mut events,
                            markers
                                .get(lyoka_vk::name(track)?)
                                .map_or(&[], Vec::as_slice),
                            &mut marker_events,
                        )? {
                            layers.push(layer);
                        }
                    }
                    let mut meshes = model.sample_with_controls(
                        world,
                        &layers,
                        weights.as_deref(),
                        controls.get(name).map_or(&[], Vec::as_slice),
                    )?;
                    if let Some(mat) = overrides.remove(lyoka_vk::name(node)?) {
                        for mesh in &mut meshes {
                            surface(&mat, &mut mesh.material, assets, base)?;
                        }
                    }
                    let first = frame.meshes.len();
                    frame.meshes.extend(meshes);
                    entry.meshes = first..frame.meshes.len();
                    continue;
                }
                "lyoka.Camera" => {
                    if camera {
                        return Err("multiple cameras are not supported in previews".into());
                    }
                    camera = true;
                    frame.camera = world;
                    frame.orthographic_height = node
                        .arg("orthographicHeight")
                        .and_then(Value::as_number)
                        .map(|v| v as f32);
                    frame.near_clip = number(node, "nearClip", frame.near_clip);
                    frame.far_clip = number(node, "farClip", frame.far_clip);
                    if let Some(angle) = node.arg("fieldOfView").and_then(Value::as_number) {
                        frame.fov = (angle as f32).to_radians();
                    }
                    continue;
                }
                "lyoka.AreaLight" => {
                    let Some(Value::List(size)) = node.arg("size") else {
                        return Err("area light needs size".into());
                    };
                    let axis = world.transform_vector3(Vec3::NEG_Z);
                    let power = light_color(node) * number(node, "intensity", 6.) / 9.;
                    for x in -1..=1 {
                        for y in -1..=1 {
                            let offset = Vec3::new(
                                x as f32 * size[0].as_number().unwrap() as f32 / 3.,
                                y as f32 * size[1].as_number().unwrap() as f32 / 3.,
                                0.,
                            );
                            frame.lights.push(lyoka_render::luma::Light {
                                position: world.transform_point3(offset),
                                range: number(node, "range", 8.),
                                intensity: power,
                                cone: Some((axis, 179_f32.to_radians())),
                            });
                        }
                    }
                    continue;
                }
                "lyoka.PointLight" | "lyoka.SpotLight" => {
                    frame.lights.push(lyoka_render::luma::Light {
                        position: world.transform_point3(Vec3::ZERO),
                        intensity: light_color(node) * number(node, "intensity", 5.),
                        range: number(node, "range", 8.),
                        cone: (node.name == "lyoka.SpotLight").then(|| {
                            (
                                world.transform_vector3(Vec3::NEG_Z),
                                number(node, "angle", 45.).to_radians(),
                            )
                        }),
                    });
                    continue;
                }
                "lyoka.DirectionalLight" => {
                    if light {
                        return Err("only one directional light is supported in previews".into());
                    }
                    light = true;
                    frame.toward_light = world.transform_vector3(Vec3::Z);
                    frame.radiance = light_color(node)
                        * (node
                            .arg("intensity")
                            .and_then(Value::as_number)
                            .unwrap_or(50000.) as f32
                            / 50000.);
                    frame.shadows = matches!(node.arg("shadows"), Some(Value::Bool(true)));
                    continue;
                }
                other => primitive(other)
                    .ok_or_else(|| format!("{other} is not supported by the primitive renderer"))?,
            };
            let radius = number(node, "cornerRadius", 0.);
            let surface_node = overrides.remove(lyoka_vk::name(node)?);
            if radius > 0. || surface_node.is_some() {
                let mut material = Material {
                    color: color(node),
                    ..Default::default()
                };
                if let Some(mat) = surface_node {
                    surface(&mat, &mut material, assets, base)?;
                }
                if radius > 0. {
                    let vertices = self
                        .rounded
                        .entry(radius.to_bits())
                        .or_insert_with(|| crate::rounded::vertices(radius));
                    entry.meshes = frame.meshes.len()..frame.meshes.len() + 1;
                    frame.meshes.push(lyoka_assets::Mesh {
                        vertices: vertices.clone(),
                        world,
                        material,
                    });
                    continue;
                }
                frame.materials.insert(frame.objects.len(), material);
            }
            entry.objects = frame.objects.len()..frame.objects.len() + 1;
            frame.objects.push(Object {
                shape,
                world,
                color: color(node),
            });
        }
        if !overrides.is_empty() {
            return Err("materials require a mesh or primitive parent".into());
        }
        if !camera {
            return Err("render requires lyoka.Camera".into());
        }
        self.previous_time = Some(time);
        self.clip_events = events;
        self.marker_events = marker_events;
        Ok((frame, scene))
    }
}

/// Render a scene and replace the PNG after successful encoding.
pub fn export(
    input: &Path,
    output: &Path,
    width: u32,
    height: u32,
    time: f32,
) -> Result<(), String> {
    if output
        .extension()
        .is_none_or(|s| !s.eq_ignore_ascii_case("png"))
    {
        return Err("expected a .png output path".into());
    }
    let input = input.canonicalize().map_err(|e| e.to_string())?;
    let base = input.parent().ok_or("invalid path")?;
    let frame = load(&scene::read(&input)?, base, &mut Assets::new(base)?, time)?;
    let renderer = Renderer::new()?;
    let bytes = renderer.png(&frame, width, height)?;
    use std::io::Write;
    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.persist(output).map_err(|e| e.to_string())?;
    println!(
        "{} | {width}x{height} | {}",
        renderer.adapter(),
        output.display()
    );
    Ok(())
}

fn clip_layer<'a>(
    model: &'a lyoka_assets::Model,
    node: &ChildView,
    time: f32,
    previous: Option<f32>,
    events: &mut Vec<(String, lyoka_assets::ClipEvent)>,
    markers: &[(String, f64)],
    marker_events: &mut Vec<MarkerEvent>,
) -> Result<Option<lyoka_assets::ClipLayer<'a>>, String> {
    use lyoka_assets::ClipMode;
    let Some(key) = node.arg("animation").and_then(Value::as_str) else {
        return Ok(None);
    };
    let flag = |name| matches!(node.arg(name), Some(Value::Bool(true)));
    let looping = !matches!(node.arg("looping"), Some(Value::Bool(false)));
    let mode = match (looping, flag("autoreverses")) {
        (true, false) => ClipMode::Loop,
        (false, false) => ClipMode::Once,
        (true, true) => ClipMode::PingPong,
        (false, true) => ClipMode::OnceAndBack,
    };
    let mut player = model.play(key, mode)?;
    if node.arg("trimStart").is_some() || node.arg("trimEnd").is_some() {
        let start = number(node, "trimStart", 0.);
        let end = number(node, "trimEnd", player.source_duration() as f32);
        player
            .set_range(start.into(), end.into())
            .map_err(|error| format!("{key}: {error}"))?;
    }
    let delay = number(node, "delay", 0.);
    let duration = number(node, "duration", f32::INFINITY);
    let offset = f64::from(number(node, "timeOffset", 0.));
    let speed = f64::from(number(node, "speed", 1.));
    let cursor = |t: f32| offset + f64::from((t - delay).clamp(0., duration)) * speed;
    let now = cursor(time);
    for (marker, at) in markers {
        let crossings = player
            .marker_between(*at, previous.map_or(now, cursor), now)
            .map_err(|e| format!("{marker}: {e}"))?;
        if crossings != Default::default() {
            marker_events.push(MarkerEvent {
                owner: lyoka_vk::name(node)?.into(),
                marker: marker.clone(),
                crossings,
            });
        }
    }
    if let Some(previous) = previous.filter(|p| *p < time)
        && let Some(event) = player.event_between(cursor(previous), now)?
    {
        events.push((lyoka_vk::name(node)?.into(), event));
    }
    let elapsed = time - delay;
    if node.name == "lyoka.ClipTrack" && (elapsed < 0. || elapsed >= duration) {
        return Ok(None);
    }
    let ramp = |name, seconds: f32| {
        let length = number(node, name, 0.);
        if length > 0. {
            (seconds / length).clamp(0., 1.)
        } else {
            1.
        }
    };
    let weight =
        number(node, "weight", 1.) * ramp("fadeIn", elapsed) * ramp("fadeOut", duration - elapsed);
    player.seek(now)?;
    let mut layer = player.layer(weight)?;
    if flag("additive") {
        layer = if let Some(seconds) = node.arg("referenceTime").and_then(Value::as_number) {
            layer.additive_from(seconds)?
        } else {
            layer.additive()
        };
    } else if flag("keyedOnly") {
        layer = layer.keyed_only();
    }
    if let Some(name) = node.arg("maskRoot").and_then(Value::as_str) {
        layer = layer.subtree(name)?;
    }
    Ok(Some(layer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_uses_world_transforms_and_srgb() {
        let frame = frame(
            r##"view App {
            lyoka.Scene {
                lyoka.Entity("Rig", position: [1,2,3])
                lyoka.Camera("Eye", parent: "Rig", position: [0,0,2], fieldOfView: 45)
                lyoka.Cube("Box", parent: "Rig", color: "#FF8000")
            }
        }"##,
        )
        .unwrap();
        assert_eq!(
            frame.camera.transform_point3(Vec3::ZERO),
            Vec3::new(1., 2., 5.)
        );
        assert_eq!(frame.fov, 45_f32.to_radians());
        assert_eq!(
            frame.objects[0].world.transform_point3(Vec3::ZERO),
            Vec3::new(1., 2., 3.)
        );
        assert!(
            frame.objects[0]
                .color
                .abs_diff_eq(Vec3::new(1., 0.21586, 0.), 0.00001)
        );
    }

    #[test]
    fn round_example_uses_rendered_profiles_for_picking() {
        let scene = frame(include_str!("../../../examples/Round.vk")).unwrap();
        assert_eq!(scene.draw_count(), 4);
        for (x, radius) in [(-1.4, 0.5), (0., 0.25), (1.4, 0.25)] {
            let hits = scene
                .raycast(Vec3::new(x, 0., 2.), Vec3::NEG_Z, 3.)
                .unwrap();
            assert!((hits[0].distance - (2. - radius)).abs() < 0.001);
        }
    }

    #[test]
    fn example_uses_all_three_meshes() {
        let frame = frame(include_str!("../../../examples/Primitives.vk")).unwrap();
        for mesh in [Primitive::Plane, Primitive::Cube, Primitive::Sphere] {
            assert!(frame.objects.iter().any(|o| o.shape == mesh));
        }
        assert!(frame.shadows);
    }

    #[test]
    fn incomplete_previews_fail_instead_of_skipping_nodes() {
        assert!(frame("view A { lyoka.Scene { lyoka.Cube(\"Box\") } }").is_err());
        assert!(
            frame("view A { lyoka.Scene { lyoka.Model(\"Missing\",source:\"missing.glb\") } }")
                .is_err()
        );
        assert_eq!(
            frame(include_str!("../../../examples/Showroom/Sources/App.vk"))
                .unwrap()
                .meshes
                .len(),
            91
        );
    }
}
