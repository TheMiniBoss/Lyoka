//! Exercise the shipped binary, including JSON-RPC framing over pipes.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const APP: &str = include_str!("../../../examples/Showroom/Sources/App.vk");
const BIN: &str = env!("CARGO_BIN_EXE_lyoka");

fn rpc(root: &Path, inputs: &[Value]) -> Vec<Value> {
    let mut child = Command::new(BIN)
        .args(["mcp", "--root"])
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for req in inputs {
        writeln!(stdin, "{req}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn tool(id: i32, name: &str, args: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
}

fn data(reply: &Value) -> Value {
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn raycast_animated_scene() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let ray =
        |time| json!({"path":"Orbit.vk","time":time,"origin":[2.4,-0.5,5],"direction":[0,0,-1]});
    let replies = rpc(
        &root,
        &[
            tool(1, "raycast_scene", ray(0.)),
            tool(2, "raycast_scene", ray(1.5)),
            tool(
                3,
                "raycast_scene",
                json!({"path":"Orbit.vk","origin":[0,0,0],"direction":[0,0,0]}),
            ),
        ],
    );
    assert_eq!(data(&replies[0])["hits"][0]["name"], "Planet");
    assert_eq!(data(&replies[1])["hits"], json!([]));
    assert_eq!(replies[2]["result"]["isError"], true);
}

#[test]
fn mcp_drag_preserves_the_original_owner_and_validates_limits() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut args = json!({"path":"Targets.vk","x":0.5,"y":0.5,"aspect":1,"endX":0.81,"endY":0.8,"min":[-2,0,0],"max":[2,0,0],"grid":0.5});
    let valid = tool(1, "drag_scene", args.clone());
    args.as_object_mut().unwrap().remove("min");
    let replies = rpc(&dir, &[valid, tool(2, "drag_scene", args)]);
    let drag = &data(&replies[0])["drag"];
    assert_eq!(drag["owner"], "Panel");
    assert_eq!(drag["translation"], json!([1.0, 0.0, 0.0]));
    assert_eq!(replies[1]["result"]["isError"], true);
}

#[test]
fn mcp_picks_only_eligible_surfaces() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let pick = |id, x| {
        tool(
            id,
            "pick_scene",
            json!({"path":"Targets.vk","x":x,"y":0.5,"aspect":1}),
        )
    };
    let replies = rpc(&dir, &[pick(1, 0.5), pick(2, 0.01), pick(3, 1.1)]);
    let hit = &data(&replies[0])["hit"];
    assert_eq!(hit["target"], "SelectPanel");
    assert_eq!(hit["surface"], "Tile");
    assert_eq!(hit["owner"], "Panel");
    assert!(data(&replies[1])["hit"].is_null());
    assert_eq!(replies[2]["result"]["isError"], true);
}

#[test]
fn cli_walks_views_and_containers() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Two.vk");
    fs::write(
        &file,
        format!("{APP}\nview Next {{ VStack {{ lyoka.Scene {{ lyoka.Entity(\"Tree\") }} }} }}"),
    )
    .unwrap();
    let output = Command::new(BIN)
        .arg("inspect")
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["sceneCount"], 2);
    assert_eq!(report["nodeCount"], 7);
    assert_eq!(
        report["scenes"][0]["nodes"][1]["worldPosition"],
        json!([2.0, 1.0, 5.0])
    );
}

#[test]
fn check_fails_on_invalid_or_unsupported_input() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Bad.vk");
    for (input, message) in [
        ("view App { lyoka.Scene(preview: 2) {} }", "boolean preview"),
        ("view App { Text(\"lyoka.Scene\") }", "no lyoka.Scene"),
        (
            "view App { lyoka.Scene { lyoka.Entity(\"A\") { lyoka.Entity(\"B\", parent: \"Other\") } } }",
            "nested",
        ),
        (
            "view App { lyoka.Scene { lyoka.Entity(\"A\", position: variable) } }",
            "literal",
        ),
        (
            "view App { lyoka.Scene { lyoka.Camera(\"A\", fieldOfView: -1) } }",
            "fieldOfView",
        ),
        (
            "view App { lyoka.Scene { lyoka.Entity(\"A\", parent: \"A\") } }",
            "cycle",
        ),
        ("view App { lyoka.Scene {", "Bad.vk"),
    ] {
        fs::write(&file, input).unwrap();
        let out = Command::new(BIN).arg("check").arg(&file).output().unwrap();
        assert!(!out.status.success());
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.contains(message), "{err}");
    }
}

#[test]
fn mcp_lifecycle_catalog_and_inspection() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("App.vk"), APP).unwrap();
    let replies = rpc(
        dir.path(),
        &[
            json!({"jsonrpc":"2.0","id":"start","method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            tool(2, "list_components", json!({})),
            tool(3, "describe_component", json!({"name":"lyoka.Camera"})),
            tool(4, "check_scene", json!({"path":"App.vk"})),
            tool(5, "inspect_scene", json!({"path":"App.vk"})),
            tool(6, "unknown", json!({})),
        ],
    );
    assert_eq!(replies.len(), 7);
    assert_eq!(replies[0]["id"], "start");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "lyoka-mcp");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 15);
    assert!(
        data(&replies[2])
            .as_array()
            .unwrap()
            .contains(&json!("lyoka.Landscape"))
    );
    assert!(data(&replies[3]).to_string().contains("fieldOfView"));
    assert_eq!(data(&replies[4])["nodeCount"], 6);
    assert_eq!(data(&replies[5])["scenes"][0]["nodes"][1]["parent"], "Rig");
    assert_eq!(replies[6]["error"]["code"], -32602);
}

#[test]
fn edits_are_confined_previewed_and_validated() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    let file = root.join("App.vk");
    fs::write(&file, APP).unwrap();
    fs::write(dir.path().join("Outside.vk"), APP).unwrap();
    let edit = |id, path: &str, old: &str, new: &str| {
        tool(
            id,
            "edit_scene",
            json!({"path":path,"old":old,"new":new,"apply":true}),
        )
    };
    let replies = rpc(
        &root,
        &[
            tool(
                1,
                "edit_scene",
                json!({"path":"App.vk","old":"[2, 0, 0]","new":"[8, 0, 0]"}),
            ),
            edit(2, "App.vk", "fieldOfView: 60", "fieldOfView: 200"),
            edit(3, "../Outside.vk", "Main", "Changed"),
            edit(4, "App.vk", "Rig", "Sun"),
            tool(5, "inspect_scene", json!({"path":"../Outside.vk"})),
        ],
    );
    assert_eq!(data(&replies[0])["applied"], false);
    assert_eq!(
        data(&replies[0])["inspection"]["scenes"][0]["nodes"][1]["worldPosition"],
        json!([8.0, 1.0, 5.0])
    );
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), APP);
    assert_eq!(
        fs::read_to_string(dir.path().join("Outside.vk")).unwrap(),
        APP
    );
    let saved = rpc(&root, &[edit(6, "App.vk", "Main", "MainCamera")]);
    assert_eq!(data(&saved[0])["applied"], true);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        APP.replace("Main", "MainCamera")
    );
}

const PRIMITIVES: &str = include_str!("../../../examples/Primitives.vk");

#[test]
fn stats_count_mesh_instances_without_a_gpu() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Demo.vk"), PRIMITIVES).unwrap();
    fs::write(dir.path().join("App.vk"), APP).unwrap();
    let replies = rpc(
        dir.path(),
        &[
            tool(1, "get_scene_stats", json!({"path":"Demo.vk"})),
            tool(2, "get_scene_stats", json!({"path":"App.vk"})),
        ],
    );
    let stats = data(&replies[0]);
    assert_eq!(stats["nodeCount"], 8);
    assert_eq!(stats["components"]["lyoka.Sphere"], 2);
    assert_eq!(stats["geometry"]["vertices"], 55374);
    assert_eq!(stats["geometry"]["triangles"], 18458);
    assert_eq!(stats["render"]["estimatedDrawCalls"], 3);
    assert_eq!(stats["render"]["samplesPerPixel"], 4);
    assert_eq!(
        data(&replies[1])["geometry"]["triangles"],
        json!(8192 + 90 * 14 + 60 * 12)
    );
}

#[test]
fn preview_errors_do_not_end_the_session() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Demo.vk"), PRIMITIVES).unwrap();
    fs::write(dir.path().join("App.vk"), APP).unwrap();
    let replies = rpc(
        dir.path(),
        &[
            tool(1, "render_scene", json!({"path":"Demo.vk","width":0})),
            tool(
                2,
                "render_scene",
                json!({"path":"Demo.vk","width":4096,"height":4096}),
            ),
            tool(3, "render_scene", json!({"path":"Demo.vk","height":2.5})),
            tool(4, "render_scene", json!({"path":"../Demo.vk"})),
            tool(5, "get_scene_stats", json!({"path":"../Demo.vk"})),
            tool(6, "render_scene", json!({"path":"App.vk","time":-1})),
            tool(7, "check_scene", json!({"path":"Demo.vk"})),
        ],
    );
    assert_eq!(replies.len(), 7);
    for reply in &replies[..6] {
        assert_eq!(reply["result"]["isError"], true);
        assert_eq!(reply["result"]["content"][0]["type"], "text");
    }
    assert_eq!(data(&replies[6])["valid"], true);
}

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn mcp_renders_fresh_pixels_after_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Demo.vk"), PRIMITIVES).unwrap();
    let args = json!({"path":"Demo.vk","width":257,"height":145});
    let replies = rpc(
        dir.path(),
        &[
            tool(1, "get_gpu_info", json!({})),
            tool(2, "render_scene", args.clone()),
            tool(
                3,
                "edit_scene",
                json!({"path":"Demo.vk","old":"#FF7945","new":"#1133FF","apply":true}),
            ),
            tool(4, "render_scene", args),
        ],
    );
    let gpu = data(&replies[0]);
    assert!(matches!(gpu["backend"].as_str(), Some("Dx12" | "Metal")));
    assert!(!gpu["name"].as_str().unwrap().is_empty());
    assert_eq!(data(&replies[2])["applied"], true);
    let before = decode(&replies[1]);
    let after = decode(&replies[3]);
    let changed = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0)
        .filter(|(a, b)| a[0] > a[2] && b[2] > b[0])
        .count();
    assert!(changed > 500, "the orange sphere should turn blue");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn decode(reply: &Value) -> Vec<u8> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let item = &reply["result"]["content"][0];
    assert_eq!(item["type"], "image");
    assert_eq!(item["mimeType"], "image/png");
    let bytes = STANDARD.decode(item["data"].as_str().unwrap()).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (257, 145));
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    pixels
}

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn native_render_tracks_and_corner_radius() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let render = |id, path: &str, time: f32| {
        tool(
            id,
            "render_scene",
            json!({"path":path,"width":257,"height":145,"time":time}),
        )
    };
    for path in ["Additive.vk", "Trim.vk", "Markers.vk"] {
        let replies = rpc(
            &root,
            &[
                render(1, path, 0.),
                render(2, path, 1.),
                render(3, path, 0.),
            ],
        );
        let start = decode(&replies[0]);
        let moved = decode(&replies[1]);
        assert!(start != moved, "expected motion in {path}");
        assert!(
            start == decode(&replies[2]),
            "seek changed the first frame of {path}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let state = |id, hover: &str, selection: &str| {
        tool(
            id,
            "render_scene",
            json!({
                "path":"Selection.vk","width":257,"height":145,"hoveredTarget":hover,"selection":selection
            }),
        )
    };
    let feedback = rpc(
        &root,
        &[
            state(1, "", ""),
            state(2, "Mint", ""),
            state(3, "Mint", "Mint"),
            state(4, "", "Mint"),
        ],
    );
    let normal = decode(&feedback[0]);
    let hovered = decode(&feedback[1]);
    let selected = decode(&feedback[2]);
    assert!(normal != hovered && hovered != selected && normal != selected);
    assert!(selected == decode(&feedback[3]));
    let scene = include_str!("../../../examples/Rounded.vk");
    fs::write(dir.path().join("Rounded.vk"), scene).unwrap();
    fs::write(
        dir.path().join("Sharp.vk"),
        scene.replace("cornerRadius: 0.2", "cornerRadius: 0"),
    )
    .unwrap();
    let replies = rpc(
        dir.path(),
        &[render(1, "Rounded.vk", 0.), render(2, "Sharp.vk", 0.)],
    );
    let rounded = decode(&replies[0]);
    let sharp = decode(&replies[1]);
    let changed = rounded
        .as_chunks::<4>()
        .0
        .iter()
        .zip(sharp.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 12))
        .count();
    assert!(
        changed > 50,
        "rounding the two cubes should change the silhouettes and highlights ({changed} pixels)"
    );
}

#[test]
fn simulation_intervals_report_clip_cues_without_session_history() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let sample = |id, from: Value, time| {
        tool(
            id,
            "inspect_clip_events",
            json!({"path":"Markers.vk","since":from,"time":time}),
        )
    };
    let replies = rpc(
        &root,
        &[
            sample(1, json!(1), 4.),
            sample(2, json!(4), 4.),
            sample(3, json!(1), 4.),
            tool(
                4,
                "inspect_clip_events",
                json!({"path":"Markers.vk","time":4}),
            ),
            tool(
                5,
                "inspect_clip_events",
                json!({"path":"Trim.vk","since":3,"time":4}),
            ),
            sample(6, json!(5), 4.),
            sample(7, json!(-1), 4.),
            sample(8, json!("0"), 4.),
            sample(9, json!(0), 61.),
        ],
    );
    let first = data(&replies[0]);
    assert_eq!(first, data(&replies[2]));
    assert_eq!(
        first["markerEvents"],
        json!([
            {"owner":"Vase","marker":"Midpoint","forward":0,"reverse":1},
            {"owner":"Vase","marker":"Turn","forward":1,"reverse":0},
            {"owner":"Accent","marker":"Beat","forward":2,"reverse":0}
        ])
    );
    assert_eq!(
        first["clipEvents"],
        json!([
            {"owner":"Vase","kind":"looped","count":1},
            {"owner":"Accent","kind":"looped","count":2}
        ])
    );
    assert_eq!(data(&replies[1])["markerEvents"], json!([]));
    assert_eq!(data(&replies[1])["clipEvents"], json!([]));
    let full = data(&replies[3]);
    assert_eq!(full["since"], 0.);
    assert_eq!(full["markerEvents"][0]["forward"], 1);
    assert_eq!(
        data(&replies[4])["clipEvents"][1],
        json!({"owner":"Lift","kind":"completed"})
    );
    for r in &replies[5..] {
        assert_eq!(r["result"]["isError"], true);
    }
}

#[test]
fn inspect_model_reports_named_morph_targets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let replies = rpc(
        &root,
        &[tool(1, "inspect_model", json!({"path":"Models/Gem.gltf"}))],
    );
    assert_eq!(
        data(&replies[0])["blendShapeSets"],
        json!([{"index":0,"name":"Crystal","targets":["Height","Width"]}])
    );
}

#[test]
fn mcp_model_and_timed_simulation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let replies = rpc(
        &root,
        &[
            tool(1, "inspect_model", json!({"path":"Models/Vase.glb"})),
            tool(2, "get_scene_stats", json!({"path":"Gallery.vk"})),
            tool(3, "simulate_scene", json!({"path":"Valley.vk","time":0.0})),
            tool(4, "simulate_scene", json!({"path":"Valley.vk","time":0.35})),
            tool(5, "inspect_model", json!({"path":"../Cargo.toml"})),
        ],
    );
    assert_eq!(data(&replies[0])["animations"], json!(["Bend"]));
    assert_eq!(data(&replies[0])["animationDurations"], json!([2.0]));
    assert_eq!(
        data(&replies[0])["maskRoots"],
        json!(["Base", "Tip", "Vase"])
    );
    assert_eq!(data(&replies[0])["triangles"], 76);
    assert_eq!(data(&replies[1])["geometry"]["triangles"], 166);
    let height = |i: usize| {
        data(&replies[i])["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == "Ball")
            .unwrap()["worldPosition"][1]
            .as_f64()
            .unwrap()
    };
    assert!(height(3) < height(2) - 0.3);
    assert_eq!(replies[4]["result"]["isError"], true);
}

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn mcp_animated_model_and_profile() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let replies = rpc(
        &root,
        &[
            tool(
                1,
                "render_scene",
                json!({"path":"Gallery.vk","width":256,"height":144}),
            ),
            tool(
                2,
                "render_scene",
                json!({"path":"Gallery.vk","width":256,"height":144,"time":1}),
            ),
            tool(
                3,
                "profile_scene",
                json!({"path":"Gallery.vk","width":256,"height":144,"iterations":2}),
            ),
        ],
    );
    let image = |i: usize| replies[i]["result"]["content"][0]["data"].as_str().unwrap();
    assert!(image(0) != image(1));
    assert_eq!(data(&replies[2])["iterations"], 2);
    assert!(
        data(&replies[2])["renderAndReadbackMs"]["median"]
            .as_f64()
            .unwrap()
            > 0.
    );
}

#[test]
fn short_names_and_nesting_match_qualified_scenes() {
    let source = r#"use lyoka
view Demo {
    Scene {
        Entity("Rig",position:[2,0,0]) {
            Camera("Eye",position:[0,1,5])
            Cube("Box") {
                Material("Clay",roughness:0.6)
            }
        }
    }
}"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Short.vk");
    fs::write(&path, source).unwrap();
    let inspect = Command::new(BIN)
        .arg("inspect")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        inspect.status.success(),
        "{}",
        String::from_utf8_lossy(&inspect.stderr)
    );
    let report: Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(
        report["scenes"][0]["nodes"][1]["worldPosition"],
        json!([2., 1., 5.])
    );
    assert_eq!(report["scenes"][0]["nodes"][3]["parent"], "Box");
    assert_eq!(report["nodeCount"], 4);
    let replies = rpc(
        dir.path(),
        &[tool(1, "inspect_scene", json!({"path":"Short.vk"}))],
    );
    assert_eq!(data(&replies[0])["scenes"], report["scenes"]);
}
