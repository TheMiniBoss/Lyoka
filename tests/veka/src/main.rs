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
        let plugin = project.join("Plugins/theminiboss/lyoka/0.2.0");
        assert!(plugin.is_dir(), "Install Lyoka 0.2.0 into Showroom first");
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
        if std::env::var_os("LYOKA_CPU_PREVIEW").is_none() {
            test_native(&mut surface, &project);
            return;
        }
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
        gpu_views::prepare(&gpu, &mut painter, 1, &scene, scale, time);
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
        painter.draw(
            &gpu.device,
            &gpu.queue,
            &scene,
            FrameInfo {
                width,
                height,
                scale,
            },
            &target.create_view(&Default::default()),
        );
        let pixels = read_back(&gpu, &target, width, height);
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
    click(surface, 0);
    assert!(draw(surface, 0.1, 640, 360, 1.) != first, "orbit");
    click(surface, 4);
    assert!(draw(surface, 0.2, 640, 360, 1.) == first, "reset");
    click(surface, 11);
    draw(surface, 1., 640, 360, 1.);
    assert!(gpu_views::wants_frame(), "missing animation request");
    assert!(draw(surface, 1.3, 640, 360, 1.) != first, "animation");
    click(surface, 11);
    let paused = draw(surface, 1.4, 640, 360, 1.);
    assert!(paused == draw(surface, 1.8, 640, 360, 1.), "pause");
    click(surface, 12);
    assert!(draw(surface, 2., 640, 360, 1.) == first, "stop");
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
    click(&mut second, 11);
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
    println!("Verified source-relative glTF, GLB and animation in Gallery.");
    println!("Verified native GPU composition, orbit, play, pause, stop, resize and scale.");
}
