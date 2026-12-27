use crate::{render, scene};
use base64::{Engine, engine::general_purpose::STANDARD};
use lyoka_render::Renderer;
use lyoka_vk::catalog::{COMMON, COMPONENTS, Kind};
use serde_json::{Value as Json, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

fn tools() -> Json {
    let path = json!({"type":"string","description":"Path to a .vk file under the server root"});
    let file = json!({"type":"object","properties":{"path":path},"required":["path"],"additionalProperties":false});
    let time = json!({"type":"number","minimum":0,"maximum":60,"default":0});
    let size = json!({"type":"integer","minimum":1,"maximum":4096});
    let xyz = json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3});
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    json!([
        {"name":"drag_scene","description":"Compute world translation of a captured InputTarget from normalized press x,y to endX,endY. Optional relative limits in meters must contain zero.","inputSchema":{"type":"object","properties":{"path":path,"time":time,"x":unit,"y":unit,"aspect":{"type":"number","exclusiveMinimum":0},"endX":{"type":"number"},"endY":{"type":"number"},"grid":{"type":"number","exclusiveMinimum":0},"min":xyz,"max":xyz},"required":["path","x","y","aspect","endX","endY"],"additionalProperties":false}},
        {"name":"pick_scene","description":"Pick the nearest InputTarget from normalized viewport coordinates, origin top left.","inputSchema":{"type":"object","properties":{"path":path,"time":time,"x":unit,"y":unit,"aspect":{"type":"number","exclusiveMinimum":0}},"required":["path","x","y","aspect"],"additionalProperties":false}},
        {"name":"inspect_clip_events","description":"Report loop, completion and named marker counts in (since, time] in scene seconds without a GPU.","inputSchema":{"type":"object","properties":{"path":path,"since":time,"time":{"type":"number","minimum":0,"maximum":60}},"required":["path","time"],"additionalProperties":false}},
        {"name":"raycast_scene","description":"Find visible geometry along a world ray at a given time, nearest first.","inputSchema":{"type":"object","properties":{"path":path,"time":time,"origin":xyz,"direction":xyz,"distance":{"type":"number","exclusiveMinimum":0,"default":1000}},"required":["path","origin","direction"],"additionalProperties":false}},
        {"name":"inspect_model","description":"Inspect a glTF or GLB under the project root.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}},
        {"name":"simulate_scene","description":"Sample simulation at time in seconds and return world transforms.","inputSchema":{"type":"object","properties":{"path":path,"time":time},"required":["path"],"additionalProperties":false}},
        {"name":"profile_scene","description":"Measure wall time including GPU readback, excluding PNG encoding.","inputSchema":{"type":"object","properties":{"path":path,"width":size,"height":size,"time":time,"iterations":{"type":"integer","minimum":1,"maximum":60,"default":5}},"required":["path"],"additionalProperties":false}},
        {"name":"get_gpu_info","description":"Identify the device and backend used by this server for previews.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"get_scene_stats","description":"Count declarations, submitted primitive vertices and triangles, and estimated draw calls without using a GPU.","inputSchema":file},
        {"name":"render_scene","description":"Render a single Lyoka scene as an inline PNG. Maximum 8388608 pixels. No files are written.","inputSchema":{
            "type":"object","additionalProperties":false,"required":["path"],
            "properties":{"path":path,
                "selection":{"type":"string"},"hoveredTarget":{"type":"string"},
                "time":time,"width":{"type":"integer","minimum":1,"maximum":4096,"default":1280},
                "height":{"type":"integer","minimum":1,"maximum":4096,"default":720}}
        }},
        {"name":"list_components","description":"List Lyoka scene declarations.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"describe_component","description":"Describe the arguments of a Lyoka component.","inputSchema":{"type":"object","properties":{"name":{"type":"string"}},"required":["name"],"additionalProperties":false}},
        {"name":"check_scene","description":"Validate literal Lyoka declarations without executing the app.","inputSchema":file},
        {"name":"inspect_scene","description":"Inspect nodes, parent links, properties and world transforms.","inputSchema":file},
        {"name":"edit_scene","description":"Replace one exact text match in a .vk file. Validate before saving. Preview by default.","inputSchema":{
            "type":"object","additionalProperties":false,"required":["path","old","new"],
            "properties":{"path":path,"old":{"type":"string","minLength":1},"new":{"type":"string"},"apply":{"type":"boolean","default":false}}
        }}
    ])
}

fn describe(name: &str) -> Result<Json, String> {
    let name = name.strip_prefix("lyoka.").unwrap_or(name);
    if name == "Scene" {
        return Ok(
            json!({"name":"lyoka.Scene","arguments":[{"name":"autoplay","type":"Boolean","required":false},{"name":"speed","type":"Number","minimum":0,"maximum":4,"required":false}],"children":"Nest nodes to inherit their parent, or use explicit parent links. Add use lyoka at file scope for short names."}),
        );
    }
    let component = COMPONENTS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("unknown component: {name}"))?;
    let fields = COMMON.iter().chain(component.properties).map(|(key,kind)| {
        let description = match kind {
            Kind::Text => "Nonempty text",
            Kind::Flag => "Boolean",
            Kind::Vector if *key=="spin" => "[x,y,z] degrees per second",
            Kind::Vector if *key=="rotateTo" => "Target rotation in degrees",
            Kind::Vector if *key=="moveTo" => "Target position in parent space",
            Kind::Vector if *key=="scaleTo" => "Target scale factors",
            Kind::Vector if *key=="position" => "[x,y,z] in meters",
            Kind::Vector if *key=="rotation" => "[x,y,z] in degrees, fixed axes in XYZ order",
            Kind::Vector => "Three scale factors",
            Kind::Size => "Two positive numbers",
            Kind::Fov => "Degrees strictly between 0 and 180",
            Kind::Positive => "Positive number",
            Kind::Count => "Integer from 0 to 4096",
            Kind::Resolution => "Integer from 2 to 256",
            Kind::Intensity => "Nonnegative number",
            Kind::Fraction => "Number in [0,1]",
            Kind::MorphWeight => "Finite morph target weight",
            Kind::Weights => "One finite number per glTF morph target, in target order",
            Kind::Color => "#RRGGBB",
        };
        json!({"name":key,"required":component.required.contains(key),"inferredWhenNested":*key=="parent","description":description})
    }).collect::<Vec<_>>();
    Ok(
        json!({"name":format!("lyoka.{name}"),"shortName":name,"import":"use lyoka","positional":"Unique nonempty node name","properties":fields}),
    )
}

fn text<'a>(args: &'a Json, field: &str) -> Result<&'a str, String> {
    args[field]
        .as_str()
        .ok_or_else(|| format!("expected string argument: {field}"))
}

fn edit(path: &Path, source: &str, args: &Json) -> Result<Json, String> {
    let old = text(args, "old")?;
    let new = text(args, "new")?;
    let apply = match args.get("apply") {
        None => false,
        Some(v) => v.as_bool().ok_or("apply must be a boolean")?,
    };
    if old.is_empty() || source.find(old).is_none() || source.find(old) != source.rfind(old) {
        return Err("old must match exactly once".into());
    }
    let updated = source.replacen(old, new, 1);
    let report = scene::inspect(&updated)?;
    if apply {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing directory")?)
            .map_err(|e| e.to_string())?;
        let permissions = path.metadata().map_err(|e| e.to_string())?.permissions();
        if permissions.readonly() {
            return Err("file is read-only".into());
        }
        file.write_all(updated.as_bytes())
            .map_err(|e| e.to_string())?;
        file.as_file()
            .set_permissions(permissions)
            .map_err(|e| e.to_string())?;
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        if scene::read(path)? != source {
            return Err("file changed while editing".into());
        }
        file.persist(path).map_err(|e| e.to_string())?;
    }
    Ok(json!({"applied":apply,"old":old,"new":new,"inspection":report}))
}

fn scene_path(root: &Path, args: &Json) -> Result<std::path::PathBuf, String> {
    let input = Path::new(text(args, "path")?);
    if input.extension().is_none_or(|s| s != "vk") {
        return Err("expected a .vk file".into());
    }
    if input.components().any(|c| {
        !matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    }) {
        return Err("expected a relative path under the server root".into());
    }
    let path = root.join(input).canonicalize().map_err(|e| e.to_string())?;
    if !path.starts_with(root) {
        return Err("path outside server root".into());
    }
    Ok(path)
}

fn call(root: &Path, tool: &str, args: &Json) -> Result<Json, String> {
    match tool {
        "list_components" => {
            return Ok(json!(
                std::iter::once("lyoka.Scene".to_owned())
                    .chain(COMPONENTS.iter().map(|c| format!("lyoka.{}", c.name)))
                    .collect::<Vec<_>>()
            ));
        }
        "describe_component" => return describe(text(args, "name")?),
        _ => {}
    }
    let path = scene_path(root, args)?;
    let source = scene::read(&path)?;
    if tool == "edit_scene" {
        return edit(&path, &source, args);
    }
    let report = scene::inspect(&source)?;
    if tool == "check_scene" {
        Ok(json!({"valid":true,"sceneCount":report["sceneCount"],"nodeCount":report["nodeCount"]}))
    } else {
        Ok(report)
    }
}

// A session owns one renderer. Parsing and inspection work even on machines
// without a graphics adapter. Failed initialization can be retried.
#[derive(Default)]
struct Preview {
    renderer: Option<Renderer>,
    assets: Option<lyoka_assets::Assets>,
}

impl Preview {
    fn assets(&mut self, root: &Path) -> Result<&mut lyoka_assets::Assets, String> {
        if self.assets.is_none() {
            self.assets = Some(lyoka_assets::Assets::new(root)?);
        }
        Ok(self.assets.as_mut().unwrap())
    }
    fn device(&mut self) -> Result<&Renderer, String> {
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        Ok(self.renderer.as_ref().unwrap())
    }

    fn content(&mut self, root: &Path, tool: &str, args: &Json) -> Result<Json, String> {
        let data = match tool {
            "inspect_clip_events" => {
                let path = scene_path(root, args)?;
                let since = args
                    .get("since")
                    .map_or(Some(0.), Json::as_f64)
                    .ok_or("invalid since")?;
                let end = args
                    .get("time")
                    .and_then(Json::as_f64)
                    .ok_or("invalid time")?;
                if !(0. ..=60.).contains(&end) || !(0. ..=end).contains(&since) {
                    return Err("expected 0 <= since <= time <= 60".into());
                }
                let base = path.parent().ok_or("invalid path")?;
                let mut scenes = scene::parse(&scene::read(&path)?)?;
                if scenes.len() != 1 {
                    return Err("inspect_clip_events expects exactly one lyoka.Scene".into());
                }
                let scene = scenes.remove(0);
                let mut player = render::Playback::default();
                let assets = self.assets(root)?;
                player.sample(scene.clone(), base, assets, since as f32)?;
                player.sample(scene, base, assets, end as f32)?;
                use lyoka_assets::ClipEvent;
                let clips = player
                    .clip_events()
                    .iter()
                    .map(|(owner, event)| match event {
                        ClipEvent::Looped(count) => {
                            json!({"owner":owner,"kind":"looped","count":count})
                        }
                        ClipEvent::Completed => json!({"owner":owner,"kind":"completed"}),
                    })
                    .collect::<Vec<_>>();
                let markers = player
                    .marker_events()
                    .iter()
                    .map(|hit| {
                        json!({
                            "owner":hit.owner,"marker":hit.marker,
                            "forward":hit.crossings.forward,"reverse":hit.crossings.reverse
                        })
                    })
                    .collect::<Vec<_>>();
                json!({"since":since,"time":end,"clipEvents":clips,"markerEvents":markers})
            }
            "inspect_model" => {
                let model = self.assets(root)?.model(root, text(args, "path")?)?;
                let sets = model
                    .blend_shape_sets()
                    .iter()
                    .map(|set| {
                        json!({
                            "index":set.node,"name":set.name,"targets":set.targets.as_ref()
                        })
                    })
                    .collect::<Vec<_>>();
                let meshes = model.meshes(lyoka_core::Mat4::IDENTITY);
                let triangles: usize = meshes.iter().map(|m| m.vertices.len() / 3).sum();
                json!({"parts":meshes.len(),"triangles":triangles,"animations":model.clip_names(),"animationDurations":model.clip_durations()?,"maskRoots":model.mask_roots(),"blendShapeSets":sets,
                    "texturedParts":meshes.iter().filter(|m|m.material.albedo.is_some()).count()})
            }
            "get_scene_stats" => {
                let path = scene_path(root, args)?;
                render::stats(
                    &scene::read(&path)?,
                    path.parent().ok_or("invalid path")?,
                    self.assets(root)?,
                )?
            }
            "render_scene" | "profile_scene" | "simulate_scene" | "raycast_scene"
            | "drag_scene" | "pick_scene" => {
                let dimension = |key: &str, default: u32| match args.get(key) {
                    None => Ok(default),
                    Some(v) => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| format!("{key} must be a positive integer")),
                };
                let width = dimension("width", 1280)?;
                let height = dimension("height", 720)?;
                lyoka_render::validate_size(width, height)?;
                let path = scene_path(root, args)?;
                let time = match args.get("time") {
                    None => 0.,
                    Some(t) => t.as_f64().ok_or("invalid time")? as f32,
                };
                let start = std::time::Instant::now();
                let (frame, scene) = render::prepare(
                    &scene::read(&path)?,
                    path.parent().ok_or("invalid path")?,
                    self.assets(root)?,
                    time,
                )?;
                let load_ms = start.elapsed().as_secs_f64() * 1000.;
                let vector = |key: &str| -> Result<lyoka_core::Vec3, String> {
                    let v = args[key]
                        .as_array()
                        .filter(|v| v.len() == 3)
                        .ok_or_else(|| format!("expected three numbers for {key}"))?;
                    let n = |i: usize| v[i].as_f64().map(|n| n as f32).ok_or("expected number");
                    Ok(lyoka_core::Vec3::new(n(0)?, n(1)?, n(2)?))
                };
                match tool {
                    "drag_scene" | "pick_scene" => {
                        let scalar = |key: &str| {
                            args.get(key)
                                .and_then(Json::as_f64)
                                .map(|v| v as f32)
                                .ok_or_else(|| format!("invalid {key}"))
                        };
                        let input = lyoka::input::InputMap::new(&frame, &scene)?;
                        let (x, y, aspect) = (scalar("x")?, scalar("y")?, scalar("aspect")?);
                        if tool == "drag_scene" {
                            let limits = lyoka::input::DragLimits {
                                grid: args.get("grid").map(|_| scalar("grid")).transpose()?,
                                bounds: match (args.get("min"), args.get("max")) {
                                    (None, None) => None,
                                    _ => Some((vector("min")?, vector("max")?)),
                                },
                            };
                            let (u, v) = (scalar("endX")?, scalar("endY")?);
                            if !u.is_finite() || !v.is_finite() {
                                return Err("invalid drag endpoint".into());
                            }
                            let drag = match input.begin_drag(x, y, aspect, limits)? {
                                Some(d) => {
                                    json!({"target":d.target,"owner":d.owner,"translation":d.translation(u,v)?.to_array()})
                                }
                                None => Json::Null,
                            };
                            json!({"time":time,"drag":drag})
                        } else {
                            let hit=input.pick(x,y,aspect)?.map(|(route,h)|json!({
                            "target":route.target,"owner":route.owner,"surface":route.surface,"distance":h.distance,
                            "position":h.position.to_array(),"normal":h.normal.to_array(),"uv":h.uv
                        }));
                            json!({"time":time,"hit":hit})
                        }
                    }
                    "raycast_scene" => {
                        let distance = args
                            .get("distance")
                            .map_or(Ok(1000.), |n| n.as_f64().ok_or("invalid distance"))?
                            as f32;
                        let hits =
                            frame.raycast(vector("origin")?, vector("direction")?, distance)?;
                        let results=hits.iter().map(|hit|json!({
                            "name":scene.owner(hit.geometry).and_then(|n|lyoka_vk::name(&n.declaration).ok()),
                            "position":hit.position.to_array(),"normal":hit.normal.to_array(),"distance":hit.distance,"uv":hit.uv
                        })).collect::<Vec<_>>();
                        let bounds = frame
                            .visual_bounds()
                            .map(|b| json!({"min":b.min.to_array(),"max":b.max.to_array()}));
                        json!({"time":time,"hits":results,"bounds":bounds})
                    }
                    "simulate_scene" => {
                        let nodes=scene.nodes.iter().map(|n|json!({"name":lyoka_vk::name(&n.declaration).ok(),
                            "worldPosition":n.world.w_axis.truncate().to_array(),"worldMatrix":n.world.to_cols_array()})).collect::<Vec<_>>();
                        json!({"time":time,"nodes":nodes,"instances":frame.objects.len()+frame.meshes.len()})
                    }
                    "profile_scene" => crate::profile::measure(
                        self.device()?,
                        &frame,
                        width,
                        height,
                        dimension("iterations", 5)?,
                        load_ms,
                    )?,
                    _ => {
                        let target = |key: &str| {
                            args.get(key)
                                .map_or(Some(""), Json::as_str)
                                .map(str::to_owned)
                                .ok_or_else(|| format!("invalid {key}"))
                        };
                        let mut frame = frame;
                        lyoka::input::Feedback {
                            selection: target("selection")?,
                            hovered: target("hoveredTarget")?,
                        }
                        .apply(&mut frame, &scene)?;
                        let png = self.device()?.png(&frame, width, height)?;
                        return Ok(
                            json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(png)}),
                        );
                    }
                }
            }
            "get_gpu_info" => {
                let info = self.device()?.adapter_info();
                json!({"name":info.name,"backend":format!("{:?}",info.backend),
                    "deviceType":format!("{:?}",info.device_type),"driver":info.driver,
                    "driverInfo":info.driver_info,"vendorId":info.vendor,"deviceId":info.device})
            }
            _ => call(root, tool, args)?,
        };
        Ok(json!({"type":"text","text":data.to_string()}))
    }
}

fn reply(root: &Path, preview: &mut Preview, line: &str) -> Option<Json> {
    let error = |id: Json, code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let Ok(req) = serde_json::from_str::<Json>(line) else {
        return Some(error(Json::Null, -32700, "Invalid JSON"));
    };
    if req["jsonrpc"] != "2.0" || !req["method"].is_string() {
        return Some(error(Json::Null, -32600, "Invalid request"));
    }
    let id = req.get("id")?.clone();
    let params = &req["params"];
    let result = match req["method"].as_str()? {
        "initialize" => {
            const SUPPORTED: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| SUPPORTED.contains(v))
                .unwrap_or("2025-06-18");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"lyoka-mcp","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => {
            let name = &params["name"];
            let definitions = tools();
            let Some(tool) = definitions
                .as_array()?
                .iter()
                .find(|tool| tool["name"] == *name)
            else {
                return Some(error(id, -32602, "Unknown tool"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let props = &tool["inputSchema"]["properties"];
            if !args
                .as_object()
                .is_some_and(|obj| obj.keys().all(|k| props.get(k).is_some()))
            {
                return Some(error(id, -32602, "Invalid tool arguments"));
            }
            match preview.content(root, name.as_str()?, &args) {
                Ok(content) => json!({"isError":false,"content":[content]}),
                Err(e) => json!({"isError":true,"content":[{"type":"text","text":e}]}),
            }
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn serve(root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if !root.is_dir() {
        return Err("expected a root directory".into());
    }
    let mut out = io::stdout().lock();
    let mut preview = Preview::default();
    for line in io::stdin().lock().lines() {
        if let Some(response) = reply(&root, &mut preview, &line.map_err(|e| e.to_string())?) {
            writeln!(out, "{response}")
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
