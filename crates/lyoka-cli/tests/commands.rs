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
fn mcp_reports_trigger_and_impact_names_and_filters_past_steps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let replies = rpc(
        &root,
        &[
            tool(
                1,
                "simulate_scene",
                json!({"path":"Checkpoint.vk","time":1}),
            ),
            tool(
                2,
                "simulate_scene",
                json!({"path":"Checkpoint.vk","time":1,"since":0.75}),
            ),
        ],
    );
    let all = data(&replies[0]);
    assert_eq!(all["contacts"][0]["first"], "Checkpoint");
    assert_eq!(all["contacts"][0]["second"], "Ball");
    assert_eq!(all["contacts"][0]["kind"], "began");
    assert_eq!(all["contacts"][1]["kind"], "ended");
    assert_eq!(all["droppedContacts"], 0);
    let recent = data(&replies[1]);
    assert_eq!(recent["contacts"][0]["first"], "Floor");
    assert_eq!(recent["contacts"][0]["sensor"], false);
}

#[test]
fn animation_events_exclude_old_boundaries_and_group_loops() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let sample = |since, time| {
        tool(
            1,
            "simulate_scene",
            json!({"path":"Orbit.vk","time":time,"since":since}),
        )
    };
    let replies = rpc(
        &root,
        &[
            tool(1, "simulate_scene", json!({"path":"Orbit.vk","time":0})),
            sample(0, 6),
            sample(6, 7),
            sample(7, 3),
            sample(3, 6),
            sample(-1, 1),
        ],
    );
    assert_eq!(
        data(&replies[0])["animationEvents"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        data(&replies[1])["animationEvents"],
        json!([{"name":"Lift","kind":"looped","count":2,"time":6.0}])
    );
    assert_eq!(data(&replies[2])["animationEvents"], json!([]));
    assert_eq!(data(&replies[3])["animationEvents"], json!([]));
    assert_eq!(data(&replies[4])["animationEvents"][0]["count"], 1);
    assert_eq!(replies[5]["result"]["isError"], true);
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
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 12);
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
#[ignore = "requires DirectX 12 or Metal"]
fn mcp_renders_fresh_pixels_after_an_edit() {
    use base64::{Engine, engine::general_purpose::STANDARD};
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
    let decode = |reply: &Value| {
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
    };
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
#[ignore = "requires DirectX 12 or Metal"]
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
