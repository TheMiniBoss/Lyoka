//! Headless smoke test for the actual Veka plugin loader and .vk evaluator.
use std::path::{Path, PathBuf};
use veka_app::{App, WindowDesc, plugins};
use veka_project::{library::Source, packages};
use veka_ui::prelude::*;

fn stage_debug(root: &Path, project: &Path) -> PathBuf {
    let plugin = project.join("Plugins/theminiboss/lyoka");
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
    assert_eq!(preview.id, "theminiboss/lyoka");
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
        let plugin = project.join("Plugins/theminiboss/lyoka/0.1.1");
        assert!(plugin.is_dir(), "Install Lyoka 0.1.1 into Showroom first");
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
        for file in ["Showroom.veka", "Sources/App.vk"] {
            std::fs::copy(
                root.join("examples/Showroom").join(file),
                project.join(file),
            )
            .unwrap();
        }
    }
    let path = project.join("Sources/App.vk");
    veka::install_plugin_views();
    let program = App::new().window_vk_program(WindowDesc::new("App"), path, "App");
    assert!(program.errors().is_empty(), "{:?}", program.errors());
    assert!(
        plugins::loaded()
            .iter()
            .any(|loaded| loaded.prefix == "lyoka"
                && loaded.dir.canonicalize().unwrap() == plugin.canonicalize().unwrap())
    );
    let mut surface = Surface::new(program.view("App"));
    surface.resize(Size::new(800.0, 600.0), 1.0);
    surface.frame();
    let texts = surface.texts();
    println!("{texts:?}");
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Camera Main") && text.contains("[2.0, 1.0, 5.0]"))
    );
    if std::env::var_os("LYOKA_TEST_GPU").is_some() {
        let first = preview(&mut surface);
        click(&mut surface, 0);
        let rotated = preview(&mut surface);
        assert!(first != rotated, "Orbit did not change the image");
        click(&mut surface, 4);
        assert!(
            first == preview(&mut surface),
            "Reset did not restore the camera"
        );
        click(&mut surface, 3);
        assert!(
            first != preview(&mut surface),
            "Zoom did not change the image"
        );
        click(&mut surface, 4);
        click(&mut surface, 6);
        assert!(
            first != preview(&mut surface),
            "Time did not change the image"
        );
        click(&mut surface, 10);
        assert!(
            surface
                .texts()
                .iter()
                .any(|s| s.contains("DirectionalLight Sun"))
        );
        println!("Verified RGBA preview, orbit, zoom, reset, time and selection.");
    }
}

fn click(surface: &mut Surface, index: usize) {
    use veka_ui::{InputEvent, PointerButton};
    let position = surface.rects_of("Button")[index].center();
    let button = PointerButton::Primary;
    surface.handle(InputEvent::PointerDown { position, button });
    surface.handle(InputEvent::PointerUp { position, button });
    surface.frame();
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
