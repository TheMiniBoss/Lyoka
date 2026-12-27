//! Headless smoke test for the actual Veka plugin loader and .vk evaluator.
use std::path::{Path, PathBuf};
use veka_app::{App, WindowDesc, plugins};
use veka_project::{library::Source, packages};
use veka_ui::prelude::*;

fn stage_debug(root: &Path, project: &Path) -> PathBuf {
    let plugin = project.join("Plugins/veka/lyoka");
    std::fs::create_dir_all(plugin.join("bin")).unwrap();
    let binary = format!(
        "{}veka_plugin_lyoka{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    std::fs::copy(root.join("plugin.vk"), plugin.join("plugin.vk")).unwrap();
    std::fs::copy(
        root.join("target/debug").join(&binary),
        plugin.join("bin").join(binary),
    )
    .unwrap();
    plugin
}

fn install_archive(archive: &Path, library: &Path) -> PathBuf {
    let (preview, hash) = packages::inspect(archive).unwrap();
    assert_eq!(preview.id, "veka/lyoka");
    assert_eq!(preview.kind, packages::PackageKind::Plugin);
    let installed = packages::install(archive, library, Source::User).unwrap();
    assert_eq!(installed.sha256(), hash);
    assert!(installed.preview.is_some());
    println!(
        "Installed {} {} (Veka file hash {})",
        installed.id, installed.version, hash
    );
    installed.dir
}

fn main() {
    let root = std::env::current_dir().unwrap();
    let sandbox = root.join("target/veka-test");
    let arg = std::env::args_os().nth(1);
    let local = arg.as_deref() == Some(std::ffi::OsStr::new("--showroom"));
    let (project, plugin) = if local {
        let project = root.join("examples/Showroom");
        let plugin = project.join("Plugins/veka/lyoka/0.2.3");
        assert!(plugin.is_dir(), "Install Lyoka 0.2.3 into Showroom first");
        (project, plugin)
    } else if let Some(archive) = arg {
        // Never install into a real library, even when invoked by hand.
        let library =
            PathBuf::from(std::env::var_os("VEKA_LIBRARY").expect("isolated VEKA_LIBRARY"));
        let test_root = library.parent().unwrap();
        assert_eq!(test_root.parent(), Some(sandbox.as_path()));
        assert_eq!(library.file_name().unwrap(), "Library");
        std::fs::create_dir(&library).expect("a new, empty test library");
        (
            test_root.join("Showroom"),
            install_archive(Path::new(&archive), &library),
        )
    } else {
        let project = sandbox.join("Showroom");
        let plugin = stage_debug(&root, &project);
        (project, plugin)
    };
    if !local {
        std::fs::create_dir_all(project.join("Sources")).unwrap();
        std::fs::create_dir_all(project.join("Sources/Models")).unwrap();
        for file in [
            "Showroom.veka",
            "Sources/App.vk",
            "Sources/Gallery.vk",
            "Sources/Models/Vase.gltf",
            "Sources/Models/Vase.bin",
            "Sources/Models/Vase.png",
            "Sources/Models/Vase.glb",
        ] {
            std::fs::copy(
                root.join("examples/Showroom").join(file),
                project.join(file),
            )
            .unwrap();
        }
    }
    let path = project.join("Sources/App.vk");
    veka::install_plugin_views();
    // Exercise editor registration in the staged debug host only. Packaged
    // and local runs still test the plugin as an ordinary application.
    let editor = std::env::args_os().nth(1).is_none();
    plugins::set_editor(editor);
    let program = App::new().window_vk_program(WindowDesc::new("App"), path, "App");
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    assert!(
        plugins::loaded()
            .iter()
            .any(|loaded| loaded.prefix == "lyoka"
                && loaded.dir.canonicalize().unwrap() == plugin.canonicalize().unwrap())
    );
    if editor {
        test_panels(&project);
    }
    let mut surface = Surface::new(program.view("App"));
    surface.resize(Size::new(800.0, 600.0), 1.0);
    surface.frame();
    assert!(surface.rects_of("Button").is_empty());
    assert!(
        surface
            .texts()
            .iter()
            .all(|s| s.contains("Rendering preview")),
        "{:?}",
        surface.texts()
    );
    if std::env::var_os("LYOKA_TEST_GPU").is_some() {
        if std::env::var_os("LYOKA_CPU_PREVIEW").is_none() {
            test_typing(&project);
            test_native(&mut surface, &project);
            return;
        }
        preview(&mut surface);
        assert!(surface.rects_of("Button").is_empty());
    }
}

fn preview(surface: &mut Surface) -> std::sync::Arc<[u8]> {
    for _ in 0..500 {
        surface.refresh();
        for cmd in &surface.frame().commands {
            if let veka_graphics::DrawCommand::Image { image, .. } = cmd
                && (image.width, image.height) == (576, 324)
            {
                assert_eq!(image.pixels.len(), 576 * 324 * 4);
                assert!(
                    image
                        .pixels
                        .chunks_exact(4)
                        .any(|p| p != &image.pixels[..4])
                );
                return image.pixels.clone();
            }
        }
        if !surface
            .texts()
            .iter()
            .any(|t| t.contains("Rendering preview"))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("No preview image: {:?}", surface.texts());
}

/// Types a node in a scene, one character at a time, and measures how long each one keeps the
/// thread of the interface busy: most of them leave a code or a scene that is not complete yet.
fn test_typing(project: &Path) {
    use std::time::{Duration, Instant};
    use veka_render_wgpu::{Gpu, Painter, gpu_views};
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = pollster::block_on(Gpu::new(instance, None)).unwrap();
    let mut painter = Painter::new(&gpu.device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let path = project.join("Sources/Typing.vk");
    let source = |node: &str| {
        format!(
            "use lyoka\n\nview Typing {{\n    Scene {{\n        Camera(\"Eye\", position: [0, 0, 5])\n        \
             Cube(\"Box\")\n        {node}\n    }}\n}}\n"
        )
    };
    std::fs::write(&path, source("")).unwrap();
    let program = App::new().window_vk_program(WindowDesc::new("Typing"), path, "Typing");
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    let mut surface = Surface::new(program.view("Typing"));
    surface.resize(Size::new(640., 360.), 1.);
    let mut time = 0.;
    let mut step = |surface: &mut Surface| {
        time += 1. / 60.;
        let start = Instant::now();
        surface.refresh();
        let list = surface.frame();
        let shown = list.commands.iter().any(
            |cmd| matches!(cmd, veka_graphics::DrawCommand::Image { image, .. } if image.external),
        );
        gpu_views::prepare(&gpu, &mut painter, 2, list, 1., time);
        (start.elapsed(), shown)
    };
    let (opening, _) = step(&mut surface);
    // Time to load, as a person who reads the code before typing.
    for _ in 0..200 {
        step(&mut surface);
        std::thread::sleep(Duration::from_millis(16));
    }
    let node = "Sphere(\"Ball\", position: [1, 0, 0], color: \"#FF8000\")";
    let mut spent = Vec::new();
    let mut hidden = Vec::new();
    for end in 1..=node.len() {
        let start = Instant::now();
        // A code with errors keeps the last one, as the preview of the editor does.
        let _ = program.reload(&source(&node[..end]));
        let reload = start.elapsed();
        let (frame, shown) = step(&mut surface);
        spent.push((reload + frame, end));
        if !shown {
            hidden.push(&node[..end]);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    spent.sort();
    let (worst, at) = spent[spent.len() - 1];
    println!(
        "Typing: opening {opening:?}, median {:?}, worst {worst:?} after `{}`. Without a scene: {hidden:?}",
        spent[spent.len() / 2].0,
        &node[..at],
    );
    let limit = Duration::from_millis(100);
    assert!(opening < limit, "opening a scene blocks the interface");
    assert!(worst < limit, "typing blocks the interface");
    assert!(hidden.is_empty(), "the scene goes away while typing");
}

fn test_native(surface: &mut Surface, project: &Path) {
    use veka_render_wgpu::{FrameInfo, Gpu, Painter, gpu_views, read_back};
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = pollster::block_on(Gpu::new(instance, None)).unwrap();
    println!("{gpu:?}");
    let fmt = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut painter = Painter::new(&gpu.device, fmt);
    let mut draw = |surface: &mut Surface, time: f64, width: u32, height: u32, scale: f32| {
        let list = surface.frame();
        let image = list
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                veka_graphics::DrawCommand::Image { image, rect, .. } if image.external => {
                    assert!(rect.size.width > 1. && rect.size.height > 1.);
                    Some(image)
                }
                _ => None,
            })
            .expect("missing external GPU image");
        let mut scene = veka_graphics::DrawList::default();
        scene.image(
            image,
            Rect::new(0., 0., width as f32 / scale, height as f32 / scale),
            Rect::new(0., 0., 1., 1.),
            1.,
        );
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let info = FrameInfo {
            width,
            height,
            scale,
        };
        // The scene is drawn on another thread, which first compiles its shaders: wait for a picture, then
        // for the one of this size and this time.
        let mut pixels = Vec::new();
        let mut left = 400;
        while left > 0 {
            gpu_views::prepare(&gpu, &mut painter, 1, &scene, scale, time);
            painter.draw(&gpu.device, &gpu.queue, &scene, info, &view);
            pixels = read_back(&gpu, &target, width, height);
            if left > 10 && pixels.chunks_exact(4).any(|p| p != &pixels[..4]) {
                left = 10;
            }
            left -= 1;
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            pixels.chunks_exact(4).any(|p| p != &pixels[..4]),
            "flat image at {time}"
        );
        pixels
    };
    let first = draw(surface, 0., 640, 360, 1.);
    let mut encoder = png::Encoder::new(
        std::fs::File::create("target/veka-test/viewport.png").unwrap(),
        640,
        360,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&first)
        .unwrap();
    assert!(draw(surface, 1.3, 640, 360, 1.) != first, "animation");
    surface.resize(Size::new(940., 670.), 2.);
    draw(surface, 2.1, 1280, 720, 2.);
    draw(surface, 2.2, 700, 400, 1.);
    let gallery = App::new().window_vk_program(
        WindowDesc::new("Gallery"),
        project.join("Sources/Gallery.vk"),
        "Gallery",
    );
    assert!(gallery.errors().is_empty(), "{:?}", gallery.errors());
    let mut second = Surface::new(gallery.view("Gallery"));
    second.resize(Size::new(900., 630.), 1.);
    let gallery_pixels = draw(&mut second, 3., 640, 360, 1.);
    assert!(
        first != gallery_pixels,
        "second scene must have its own drawing"
    );
    assert!(second.rects_of("Button").is_empty());
    draw(&mut second, 3.2, 640, 360, 1.);
    let animated = draw(&mut second, 3.8, 640, 360, 1.);
    assert!(animated != gallery_pixels, "model animation");
    let mut encoder = png::Encoder::new(
        std::fs::File::create("target/veka-test/gallery.png").unwrap(),
        640,
        360,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&animated)
        .unwrap();
    if std::env::args_os().nth(1).is_none() {
        test_selection(project, |surface, width, height| {
            draw(surface, 4., width, height, 2.);
        });
    }
    println!("Verified source-relative glTF, GLB and animation in Gallery.");
    println!("Verified native GPU composition, autoplay, resize and scale.");
}

/// Send real UI events to the frame that was just presented, at double density.
fn test_selection(project: &Path, present: impl FnOnce(&mut Surface, u32, u32)) {
    use veka_ui::{InputEvent, PointerButton};
    let path = project.join("Sources/Selection.vk");
    std::fs::write(&path, include_str!("../../../examples/Selection.vk")).unwrap();
    let program = App::new().window_vk_program(WindowDesc::new("Selection"), path, "Selection");
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    let mut surface = Surface::new(program.view("Selection"));
    surface.resize(Size::new(640., 440.), 2.);
    let rect = surface
        .frame()
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            veka_graphics::DrawCommand::Image { image, rect, .. } if image.external => Some(*rect),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing interactive scene: {:?}", surface.texts()));
    present(
        &mut surface,
        (rect.size.width * 2.).round() as u32,
        (rect.size.height * 2.).round() as u32,
    );
    let count = |s: &Surface| s.texts().iter().filter(|v| v.trim() == "Mint").count();
    let position = rect.center();
    let button = PointerButton::Primary;
    surface.handle(InputEvent::PointerMoved { position });
    surface.frame();
    surface.frame();
    assert_eq!(count(&surface), 1, "hover: {:?}", surface.texts());
    surface.handle(InputEvent::PointerDown { position, button });
    surface.frame();
    surface.handle(InputEvent::PointerUp { position, button });
    surface.frame();
    surface.frame();
    assert_eq!(count(&surface), 2, "selection: {:?}", surface.texts());
    let mut empty = position;
    empty.x += rect.size.width * 0.4;
    surface.handle(InputEvent::PointerMoved { position: empty });
    surface.frame();
    surface.frame();
    assert_eq!(count(&surface), 1, "hover cleared: {:?}", surface.texts());
    surface.handle(InputEvent::PointerDown {
        position: empty,
        button,
    });
    surface.frame();
    surface.handle(InputEvent::PointerUp {
        position: empty,
        button,
    });
    surface.frame();
    surface.frame();
    assert_eq!(
        count(&surface),
        0,
        "selection cleared: {:?}",
        surface.texts()
    );
}

fn test_panels(project: &Path) {
    use veka_ui::{InputEvent, PointerButton};

    assert!(plugins::panels_for("view Doc { Text(\"Hello\") }").is_empty());
    assert_eq!(
        plugins::panels_for("use lyoka\nview Doc { Scene {} }").len(),
        2
    );
    let path = project.join("Sources/PanelTest.vk");
    std::fs::write(
        &path,
        r#"view PanelTest {
    @State var code = "view Doc {\n    lyoka.Scene {\n        lyoka.Cube(\"Box\")\n    }\n}\n"
    @State var selection = [15, 15]
    VStack {
        TextEditor(text: $code)
            .windowUndo()
            .editorDocument(text: $code, selection: $selection, path: "Doc.vk", project: "")
            .frame(height: 80)
        Text(code)
        HStack {
            PluginView(name: "lyoka.Hierarchy").frame(width: 260, height: 480)
            PluginView(name: "lyoka.Inspector").frame(width: 300, height: 480)
        }
    }
}
"#.replace(
    r#"lyoka.Cube("#,
    r#"lyoka.Model(\"Gem\", source: \"Gem.gltf\", animation: \"Pulse\") {\n            lyoka.ClipTrack(\"Accent\", animation: \"Linear\")\n            lyoka.BlendShape(\"HeightLock\", node: \"Crystal\", target: \"Height\", weight: 0.5)\n        }\n        lyoka.Cube("#,
),
    )
    .unwrap();
    let program = App::new().window_vk_program(WindowDesc::new("PanelTest"), path, "PanelTest");
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    let mut surface = Surface::new(program.view("PanelTest"));
    surface.resize(Size::new(700., 750.), 1.);
    surface.frame();
    let click = |surface: &mut Surface, position| {
        let button = PointerButton::Primary;
        for event in [
            InputEvent::PointerMoved { position },
            InputEvent::PointerDown { position, button },
            InputEvent::PointerUp { position, button },
        ] {
            surface.handle(event);
            surface.frame();
        }
        surface.frame();
    };
    let shows = |surface: &Surface, value: &str| surface.texts().iter().any(|s| s.contains(value));
    // The switch and the picker edit the source.
    let switch = surface.rects_of("Toggle")[0].center();
    click(&mut surface, switch);
    assert!(
        shows(&surface, "Scene(autoplay: true)"),
        "{:?}",
        surface.texts()
    );
    surface.handle(InputEvent::Key {
        key: KeyEquivalent::Character('z'),
        modifiers: if cfg!(target_os = "macos") {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        },
        pressed: true,
        repeat: false,
    });
    surface.frame();
    surface.frame();
    let gem = surface
        .rects_of("Text")
        .into_iter()
        .zip(surface.texts())
        .find(|(_, text)| text.trim() == "Gem")
        .expect("animated model")
        .0
        .center();
    click(&mut surface, gem);
    for (index, expected) in ["looping: false", "autoreverses: true"]
        .into_iter()
        .enumerate()
    {
        let toggles = surface.rects_of("Toggle");
        assert_eq!(toggles.len(), 2, "{:?}", surface.texts());
        click(&mut surface, toggles[index].center());
        assert!(shows(&surface, expected), "{:?}", surface.texts());
    }
    let track = surface
        .rects_of("Text")
        .into_iter()
        .zip(surface.texts())
        .find(|(_, text)| text.trim() == "Accent")
        .expect("clip track")
        .0
        .center();
    click(&mut surface, track);
    let toggles = surface.rects_of("Toggle");
    assert_eq!(toggles.len(), 3, "{:?}", surface.texts());
    click(&mut surface, toggles[2].center());
    assert!(shows(&surface, "additive: true"), "{:?}", surface.texts());
    let shape = surface
        .rects_of("Text")
        .into_iter()
        .zip(surface.texts())
        .find(|(_, text)| text.trim() == "HeightLock")
        .expect("blend shape")
        .0
        .center();
    click(&mut surface, shape);
    let step = surface
        .accessibility_elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Increase morph weight"))
        .expect("morph weight stepper")
        .rect
        .center();
    click(&mut surface, step);
    assert!(shows(&surface, "weight: 0.55"), "{:?}", surface.texts());
    // One step undoes it, and the switch follows the source without editing it again.
    assert!(!shows(&surface, "autoplay: true"), "{:?}", surface.texts());
    let row = surface
        .rects_of("Text")
        .into_iter()
        .zip(surface.texts())
        .find(|(_, text)| text.trim() == "Box")
        .unwrap_or_else(|| panic!("Missing Box: {:?}", surface.texts()))
        .0
        .center();
    click(&mut surface, row);
    assert!(shows(&surface, "Position"), "{:?}", surface.texts());
    let step = surface
        .accessibility_elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Increase position X"))
        .expect("a named button for each step")
        .rect
        .center();
    click(&mut surface, step);
    assert!(
        shows(&surface, "position: [0.25, 0, 0]"),
        "{:?}",
        surface.texts()
    );
}
