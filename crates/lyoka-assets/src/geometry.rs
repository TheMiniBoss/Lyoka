//! Validate byte ranges before constructing gltf-rs readers. Those readers
//! merge sparse replacements into a dense stream, including implicit zeroes.
use crate::Result;
use gltf::{buffer::View, mesh::Mode};

const MAX_ELEMENTS: usize = 6_000_000;

fn packed<'a>(
    view: View<'_>,
    offset: usize,
    count: usize,
    width: usize,
    alignment: usize,
    buffers: &'a [Vec<u8>],
) -> Result<&'a [u8]> {
    if view.stride().is_some() || view.target().is_some() {
        return Err("sparse views must be tightly packed and have no target".into());
    }
    let end = offset.saturating_add(count.saturating_mul(width));
    if end > view.length()
        || !offset.is_multiple_of(alignment)
        || !view.offset().is_multiple_of(alignment)
    {
        return Err("invalid sparse range or alignment".into());
    }
    let data = &buffers[view.buffer().index()];
    Ok(&data[view.offset() + offset..view.offset() + end])
}

pub(super) fn validate(document: &gltf::Document, buffers: &[Vec<u8>]) -> Result<()> {
    for view in document.views() {
        if view.offset().saturating_add(view.length()) > view.buffer().length() {
            return Err("buffer view out of bounds".into());
        }
    }
    for a in document.accessors() {
        if !(1..=MAX_ELEMENTS).contains(&a.count()) {
            return Err("empty or oversized accessor".into());
        }
        if let Some(view) = a.view() {
            let stride = view.stride().unwrap_or(a.size());
            if stride < a.size()
                || a.offset()
                    .saturating_add((a.count() - 1).saturating_mul(stride))
                    .saturating_add(a.size())
                    > view.length()
            {
                return Err("accessor out of bounds".into());
            }
        } else if a.sparse().is_none() || a.offset() != 0 {
            return Err("missing accessor view or invalid offset".into());
        }
        let Some(sparse) = a.sparse() else { continue };
        let count = sparse.count();
        if !(1..=a.count()).contains(&count) {
            return Err("invalid sparse count".into());
        }
        let indices = sparse.indices();
        let width = indices.index_type().size();
        let bytes = packed(
            indices.view(),
            indices.offset(),
            count,
            width,
            width,
            buffers,
        )?;
        let values = sparse.values();
        packed(
            values.view(),
            values.offset(),
            count,
            a.size(),
            a.data_type().size(),
            buffers,
        )?;
        let mut previous = None;
        for chunk in bytes.chunks_exact(width) {
            let mut word = [0; 4];
            word[..width].copy_from_slice(chunk);
            let index = u32::from_le_bytes(word) as usize;
            if index >= a.count() || previous.is_some_and(|p| p >= index) {
                return Err("sparse indices must increase strictly within the accessor".into());
            }
            previous = Some(index);
        }
    }
    Ok(())
}

// Preserve source indices so UVs, skin influences and morph deltas follow
// the same winding and vertex expansion as the positions.
pub(super) fn triangles(mode: Mode, indices: Vec<u32>, vertices: usize) -> Result<Vec<u32>> {
    if indices.len() < 3 || indices.iter().any(|&i| i as usize >= vertices) {
        return Err("invalid triangle indices".into());
    }
    match mode {
        Mode::Triangles if indices.len().is_multiple_of(3) => Ok(indices),
        Mode::Triangles => Err("incomplete triangle list".into()),
        Mode::TriangleStrip | Mode::TriangleFan => {
            let count = (indices.len() - 2) * 3;
            if count > MAX_ELEMENTS {
                return Err("oversized expanded triangle list".into());
            }
            let mut out = Vec::with_capacity(count);
            for (i, w) in indices.array_windows::<3>().enumerate() {
                let [a, b, c] = *w;
                let tri = match mode {
                    Mode::TriangleFan => [indices[0], b, c],
                    _ if i % 2 == 1 => [b, a, c],
                    _ => [a, b, c],
                };
                out.extend(tri);
            }
            Ok(out)
        }
        _ => Err("expected triangles, triangle strip or triangle fan".into()),
    }
}
