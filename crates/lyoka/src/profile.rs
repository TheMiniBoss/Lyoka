use lyoka_render::{Frame, Renderer};
use serde_json::{Value, json};
use std::time::Instant;

/// Wall time includes queue synchronization and readback, not PNG encoding.
pub fn measure(
    renderer: &Renderer,
    frame: &Frame,
    width: u32,
    height: u32,
    iterations: u32,
    load_ms: f64,
) -> Result<Value, String> {
    if !(1..=60).contains(&iterations) {
        return Err("expected 1 to 60 iterations".into());
    }
    renderer.rgba(frame, width, height)?;
    let mut samples = Vec::new();
    for _ in 0..iterations {
        let start = Instant::now();
        let _pixels = renderer.rgba(frame, width, height)?;
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let median = (samples[n / 2] + samples[(n - 1) / 2]) / 2.;
    Ok(
        json!({"adapter":renderer.adapter(),"width":width,"height":height,
        "sceneLoadMs":load_ms,"iterations":iterations,"verticesBeforeCulling":frame.vertex_count(),
        "mainBatchesBeforeCulling":frame.draw_count(),
        "renderAndReadbackMs":{"median":median,"min":samples[0],"p95":samples[(95*n).div_ceil(100)-1]}}),
    )
}
