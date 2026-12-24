//! Editor-only scene navigation and undoable source edits.
use crate::bridge;
use lyoka_vk::catalog::COMPONENTS;
use veka_plugin::{
    Element, ViewCall,
    editor::{self, Declaration},
};

fn kind(name: &str, short: bool) -> Option<&str> {
    name.strip_prefix("lyoka.")
        .or_else(|| short.then_some(name))
}

// Veka reports parents before children. Ignore unrelated declarations, even
// when a file contains a mixture of ordinary UI and several 3D scenes.
fn nodes(source: &str, declarations: &[Declaration]) -> Vec<(usize, usize)> {
    let short = source
        .lines()
        .any(|line| line.split("//").next().unwrap_or("").trim() == "use lyoka");
    let mut depths = vec![None; declarations.len()];
    let mut result = Vec::new();
    for (index, d) in declarations.iter().enumerate() {
        let Some(name) = kind(&d.name, short) else {
            continue;
        };
        let depth = if name == "Scene" {
            0
        } else if COMPONENTS.iter().any(|c| c.name == name)
            && let Some(parent) = d.parent.and_then(|i| depths.get(i).copied().flatten())
        {
            parent + 1
        } else {
            continue;
        };
        depths[index] = Some(depth);
        result.push((index, depth));
    }
    result
}

fn label(d: &Declaration) -> String {
    let name = d.name.trim_start_matches("lyoka.");
    match editor::argument(&d.id, "") {
        Some(id) => format!("{} · {name}", id.trim_matches('"')),
        None => name.to_owned(),
    }
}

pub fn hierarchy(_: &mut ViewCall) -> Result<Element, String> {
    let source = editor::document().unwrap_or_default();
    let declarations = editor::declarations();
    let selected = editor::selection();
    let mut rows = vec![Element::text("Lyoka · Scene")];
    for (i, depth) in nodes(&source, &declarations) {
        let d = &declarations[i];
        let marker = if selected.as_ref() == Some(&d.id) {
            "› "
        } else {
            ""
        };
        let title = format!("{}{marker}{}", "  ".repeat(depth), label(d));
        let id = d.id.clone();
        rows.push(Element::button(&title, move || {
            editor::select(&id);
        }));
    }
    if rows.len() == 1 {
        rows.push(Element::text("No Lyoka scene in this file"));
    }
    bridge::panel(rows)
}

fn change(d: &Declaration, title: &str, key: &'static str, value: String) -> Element {
    let id = d.id.clone();
    let path = editor::document_path();
    let before = editor::argument(&id, key);
    Element::button(title, move || {
        // IDs are structural and can be reused after a selection or file change.
        if editor::document_path() == path
            && editor::selection().as_ref() == Some(&id)
            && editor::argument(&id, key) == before
        {
            editor::edit(&format!("Lyoka · {key}"), || {
                editor::set_argument(&id, key, &value)
            });
        }
    })
}

fn vector(value: &str) -> Option<[f64; 3]> {
    let mut parts = value
        .trim()
        .strip_prefix('[')?
        .strip_suffix(']')?
        .split(',');
    let mut numbers = [0.; 3];
    for number in &mut numbers {
        *number = parts
            .next()?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())?;
    }
    parts.next().is_none().then_some(numbers)
}

fn transform(
    rows: &mut Vec<Element>,
    d: &Declaration,
    key: &'static str,
    default: &str,
    step: f64,
) {
    let raw = editor::argument(&d.id, key).unwrap_or_else(|| default.to_owned());
    rows.push(Element::text(key));
    let Some(values) = vector(&raw) else {
        rows.push(Element::text(&raw));
        return;
    };
    for (axis, name) in ["X", "Y", "Z"].iter().enumerate() {
        let adjust = |title, delta| {
            let mut next = values;
            next[axis] += delta;
            change(
                d,
                title,
                key,
                format!("[{}, {}, {}]", next[0], next[1], next[2]),
            )
        };
        rows.push(Element::hstack(
            6.,
            vec![
                Element::text(&format!("{name}  {}", values[axis])),
                adjust("−", -step),
                adjust("+", step),
            ],
        ));
    }
}

pub fn inspector(_: &mut ViewCall) -> Result<Element, String> {
    let declarations = editor::declarations();
    let selection = editor::selection();
    let source = editor::document().unwrap_or_default();
    let Some((i, depth)) = nodes(&source, &declarations)
        .into_iter()
        .find(|(i, _)| Some(&declarations[*i].id) == selection.as_ref())
    else {
        return Ok(Element::text("Select a node in Lyoka Scene or in the code"));
    };
    let d = &declarations[i];
    let mut rows = vec![
        Element::text(&label(d)),
        Element::text(&format!("Line {}", d.line)),
    ];
    if depth == 0 {
        let autoplay = editor::argument(&d.id, "autoplay").unwrap_or_else(|| "false".into());
        let speed = editor::argument(&d.id, "speed").unwrap_or_else(|| "1".into());
        rows.push(Element::text(&format!("Autoplay · {autoplay}")));
        if matches!(autoplay.as_str(), "true" | "false") {
            rows.push(change(
                d,
                if autoplay == "true" {
                    "Disable autoplay"
                } else {
                    "Enable autoplay"
                },
                "autoplay",
                (autoplay != "true").to_string(),
            ));
        }
        rows.push(Element::text(&format!("Speed · {speed}")));
        if speed.parse::<f32>().is_ok_and(f32::is_finite) {
            rows.push(Element::hstack(
                4.,
                ["0.5", "1", "2"]
                    .map(|v| change(d, &format!("{v}×"), "speed", v.into()))
                    .into(),
            ));
        }
    } else {
        if let Some(parent) = editor::argument(&d.id, "parent") {
            rows.push(Element::text(&format!("Parent · {parent}")));
        }
        transform(&mut rows, d, "position", "[0, 0, 0]", 0.25);
        transform(&mut rows, d, "rotation", "[0, 0, 0]", 5.);
        transform(&mut rows, d, "scale", "[1, 1, 1]", 0.25);
        if let Some(c) = COMPONENTS
            .iter()
            .find(|c| c.name == d.name.trim_start_matches("lyoka."))
        {
            for (key, _) in c.properties {
                if let Some(value) = editor::argument(&d.id, key) {
                    rows.push(Element::text(&format!("{key} · {value}")));
                }
            }
        }
    }
    bridge::panel(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_nodes_inside_a_lyoka_scene_are_listed() {
        let make = |name: &str, parent| Declaration {
            id: String::new(),
            name: name.into(),
            range: 0..0,
            line: 1,
            column: 1,
            parent,
        };
        let list = [
            make("Cube", None),
            make("Scene", None),
            make("Entity", Some(1)),
            make("Cube", Some(2)),
            make("other.Model", Some(1)),
            make("lyoka.Scene", None),
            make("lyoka.Camera", Some(5)),
        ];
        assert_eq!(nodes("", &list), [(5, 0), (6, 1)]);
        assert_eq!(
            nodes("use lyoka", &list),
            [(1, 0), (2, 1), (3, 2), (5, 0), (6, 1)]
        );
    }

    #[test]
    fn only_literal_triples_can_be_adjusted() {
        assert_eq!(vector("[1, -0.5, 0]"), Some([1., -0.5, 0.]));
        for input in [
            "offset",
            "[x, 1, 2]",
            "[0, 1]",
            "[0, 1, 2, 3]",
            "[NaN, 0, 0]",
        ] {
            assert!(vector(input).is_none());
        }
    }
}
