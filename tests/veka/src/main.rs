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
    let (project, plugin) = if let Some(archive) = std::env::args_os().nth(1) {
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
    std::fs::create_dir_all(project.join("Sources")).unwrap();
    for file in ["Showroom.veka", "Sources/App.vk"] {
        std::fs::copy(
            root.join("examples/Showroom").join(file),
            project.join(file),
        )
        .unwrap();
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
            .any(|text| text.contains("Camera Main") && text.contains("[2, 1, 5]"))
    );
}
