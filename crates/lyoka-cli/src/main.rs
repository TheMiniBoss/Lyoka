//! Lyoka command line and MCP server.
mod mcp;
use lyoka::{profile, runtime as render, scene};

use std::{env, path::Path, process::ExitCode};

const HELP: &str = "Lyoka
  lyoka check <file.vk>     Validate literal scene declarations
  lyoka inspect <file.vk>   Print the scene hierarchy and transforms as JSON
  lyoka render <file.vk> <output.png> [width height] [--time seconds]
  lyoka profile <file.vk> [iterations]
  lyoka mcp [--root DIR]    Serve MCP over standard input and output
  lyoka --version";

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => println!("{HELP}"),
        [flag] if matches!(flag.as_str(), "-h" | "--help") => println!("{HELP}"),
        [flag] if matches!(flag.as_str(), "-V" | "--version") => {
            println!("lyoka {}", env!("CARGO_PKG_VERSION"))
        }
        [cmd, input, output, dimensions @ ..] if cmd == "render" => {
            let (dimensions, time) = match dimensions {
                [rest @ .., flag, t] if flag == "--time" => {
                    (rest, t.parse::<f32>().map_err(|_| "invalid time")?)
                }
                _ => (dimensions, 0.),
            };
            let (width, height) = match dimensions {
                [] => (1280, 720),
                [w, h] => (
                    w.parse().map_err(|_| "invalid width")?,
                    h.parse().map_err(|_| "invalid height")?,
                ),
                _ => return Err(HELP.into()),
            };
            render::export(Path::new(input), Path::new(output), width, height, time)?;
        }
        [cmd, input, rest @ ..] if cmd == "profile" && rest.len() <= 1 => {
            let iterations = rest.first().map_or(Ok(5), |s| {
                s.parse::<u32>().map_err(|_| "invalid iterations")
            })?;
            let input = Path::new(input).canonicalize().map_err(|e| e.to_string())?;
            let base = input.parent().ok_or("invalid path")?;
            let mut assets = lyoka_assets::Assets::new(base)?;
            let source = scene::read(&input)?;
            let start = std::time::Instant::now();
            let frame = render::load(&source, base, &mut assets, 0.)?;
            let load_ms = start.elapsed().as_secs_f64() * 1000.;
            let report = profile::measure(
                &lyoka_render::Renderer::new()?,
                &frame,
                1280,
                720,
                iterations,
                load_ms,
            )?;
            println!("{report:#}");
        }
        [cmd] if cmd == "mcp" => mcp::serve(Path::new("."))?,
        [cmd, opt, dir] if cmd == "mcp" && opt == "--root" => mcp::serve(Path::new(dir))?,
        [cmd, path] if matches!(cmd.as_str(), "inspect" | "check") => {
            let source = scene::read(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
            let report = scene::inspect(&source).map_err(|e| format!("{path}:{e}"))?;
            if cmd == "check" {
                println!(
                    "{path}: OK ({} scenes, {} nodes)",
                    report["sceneCount"], report["nodeCount"]
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            }
        }
        _ => return Err(HELP.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
