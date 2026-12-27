//! Editor-only scene navigation and undoable source edits.
use crate::ui::{Arg, Edited, modify, verbatim, view};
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

/// Its name in the scene, without the quotes.
fn node_name(d: &Declaration) -> Option<String> {
    let name = editor::argument(&d.id, "")?;
    Some(name.trim_matches('"').to_owned())
}

fn component(d: &Declaration) -> &str {
    d.name.trim_start_matches("lyoka.")
}

fn symbol(component: &str) -> &'static str {
    match component {
        "Scene" => "square.stack.3d.up",
        "Entity" => "square.stack",
        "Camera" => "video",
        "DirectionalLight" => "sun.max",
        "PointLight" | "SpotLight" | "AreaLight" => "lightbulb",
        "Environment" => "globe",
        "Landscape" => "mountain.2",
        "Material" => "paintpalette",
        "Particles" => "sparkles",
        "Sphere" => "circle",
        "Cylinder" | "Cone" | "Capsule3D" => "circle",
        "Plane" => "square",
        _ => "cube",
    }
}

type Built = Result<Element, String>;

fn secondary(element: Element) -> Built {
    let color = vec![("primary", Arg::Secondary("Foreground"))];
    modify(element, c"foregroundStyle", color)
}

fn font(element: Element, style: &'static str) -> Built {
    modify(element, c"font", vec![("style", Arg::Name(style))])
}

fn row(spacing: &'static str, items: Vec<Element>) -> Built {
    view(c"HStack", vec![("spacing", Arg::Name(spacing))], items)
}

fn spacer() -> Built {
    view(c"Spacer", vec![], vec![])
}

fn column(spacing: &'static str, rows: Vec<Element>) -> Built {
    let layout = vec![
        ("alignment", Arg::Name("leading")),
        ("spacing", Arg::Name(spacing)),
    ];
    view(c"VStack", layout, rows)
}

/// The rows of a panel, from the leading edge, scrolling when they are too many.
fn panel(spacing: &'static str, rows: Vec<Element>) -> Built {
    let rows = modify(
        column(spacing, rows)?,
        c"frame",
        vec![
            ("maxWidth", Arg::Number(f64::INFINITY)),
            ("alignment", Arg::Name("leading")),
        ],
    )?;
    let rows = rows.design_token("padding", "all", "medium")?;
    view(c"ScrollView", vec![], vec![rows])
}

fn unavailable(title: &str, symbol: &str, description: &str) -> Built {
    let texts = [
        ("title", title),
        ("systemImage", symbol),
        ("description", description),
    ];
    let texts = texts.map(|(name, text)| (name, Arg::Text(text.into())));
    view(c"ContentUnavailableView", texts.into(), vec![])
}

/// A line of the tree: a symbol, the name, then what it is.
fn node(d: &Declaration, depth: usize, selected: bool) -> Built {
    let component = component(d);
    let tint = |secondary| match (selected, secondary) {
        (true, _) => Arg::Token("Tint"),
        (false, true) => Arg::Secondary("Foreground"),
        (false, false) => Arg::Token("Foreground"),
    };
    let image = view(
        c"SystemImage",
        vec![("name", Arg::Text(symbol(component).into()))],
        vec![],
    )?;
    let name = node_name(d);
    let id = d.id.clone();
    let action = Arg::Action(Box::new(move || {
        editor::select(&id);
    }));
    let title = verbatim(name.as_deref().unwrap_or(component));
    let button = view(c"Button", vec![("action", action)], vec![title])?;
    let button = modify(
        button,
        c"buttonStyle",
        vec![("style", Arg::Name("borderless"))],
    )?;
    let indent = modify(
        spacer()?,
        c"frame",
        vec![("width", Arg::Number(16. * depth as f64))],
    )?;
    let mut items = vec![
        indent,
        modify(image, c"foregroundStyle", vec![("primary", tint(true))])?,
        modify(button, c"tint", vec![("paint", tint(false))])?,
        spacer()?,
    ];
    if name.is_some() {
        items.push(secondary(font(verbatim(component), "footnote")?)?);
    }
    row("xs", items)
}

pub fn hierarchy(_: &mut ViewCall) -> Built {
    let source = editor::document().unwrap_or_default();
    let declarations = editor::declarations();
    let selected = editor::selection();
    let rows = nodes(&source, &declarations)
        .into_iter()
        .map(|(i, depth)| {
            let d = &declarations[i];
            node(d, depth, selected.as_ref() == Some(&d.id))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if rows.is_empty() {
        return unavailable(
            "No 3D scene",
            "cube",
            "Add a Lyoka scene to this file to see its nodes.",
        );
    }
    panel("xxs", rows)
}

fn set(d: &Declaration, key: &'static str, value: &str) -> bool {
    editor::edit(&format!("Lyoka · {key}"), || {
        editor::set_argument(&d.id, key, value)
    })
}

/// A button that shows only its symbol, named for screen readers and in its tip.
fn step(d: &Declaration, symbol: &str, name: &str, key: &'static str, value: String) -> Built {
    let d = d.clone();
    let path = editor::document_path();
    let before = editor::argument(&d.id, key);
    let action = move || {
        // IDs are structural and can be reused after a selection or file change.
        if editor::document_path() == path
            && editor::selection().as_ref() == Some(&d.id)
            && editor::argument(&d.id, key) == before
        {
            set(&d, key, &value);
        }
    };
    let button = view(
        c"Button",
        vec![
            ("title", Arg::Text(name.into())),
            ("systemImage", Arg::Text(symbol.into())),
            ("action", Arg::Action(Box::new(action))),
        ],
        vec![],
    )?;
    let button = modify(
        button,
        c"labelStyle",
        vec![("style", Arg::Name("iconOnly"))],
    )?;
    let button = modify(
        button,
        c"buttonStyle",
        vec![("style", Arg::Name("borderless"))],
    )?;
    modify(
        button,
        c"accessibilityLabel",
        vec![("label", Arg::Text(name.into()))],
    )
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

/// A title, then its rows, under a line.
fn section(title: &str, rows: Vec<Element>) -> Built {
    let mut all = vec![
        view(c"Divider", vec![], vec![])?,
        font(Element::text(title), "headline")?,
    ];
    all.extend(rows);
    column("small", all)
}

/// A label at the leading edge and its value at the other.
fn value(label: Element, value: &str) -> Built {
    let value = modify(verbatim(value), c"numeric", vec![])?;
    row("small", vec![secondary(label)?, spacer()?, value])
}

/// `0.1 + 0.2` is written `0.3`.
fn rounded(n: f64) -> f64 {
    (n * 1e6).round() / 1e6
}

fn transform(d: &Declaration, title: &str, key: &'static str, default: &str, amount: f64) -> Built {
    let raw = editor::argument(&d.id, key).unwrap_or_else(|| default.to_owned());
    let Some(values) = vector(&raw) else {
        return section(title, vec![modify(verbatim(&raw), c"monospaced", vec![])?]);
    };
    let mut rows = Vec::new();
    for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
        let adjust = |symbol, action: &str, delta| {
            let mut next = values;
            next[axis] = rounded(next[axis] + delta);
            let next = format!("[{}, {}, {}]", next[0], next[1], next[2]);
            step(d, symbol, &format!("{action} {key} {name}"), key, next)
        };
        let number = modify(verbatim(&values[axis].to_string()), c"numeric", vec![])?;
        rows.push(row(
            "small",
            vec![
                secondary(verbatim(name))?,
                spacer()?,
                number,
                adjust("minus", "Decrease", -amount)?,
                adjust("plus", "Increase", amount)?,
            ],
        )?);
    }
    section(title, rows)
}

const SPEEDS: [&str; 3] = ["0.5", "1", "2"];

fn playback(
    d: &Declaration,
    toggle: &Edited,
    speed: &Edited,
    reverse: Option<&Edited>,
    additive: Option<&Edited>,
) -> Built {
    let mut rows = Vec::new();
    let mut flag =
        |control: &Edited, key: &'static str, title: &str, default: bool| -> Result<(), String> {
            let source = editor::argument(&d.id, key).unwrap_or_else(|| default.to_string());
            // Values the code computes are shown as they are written.
            if let Ok(on) = source.parse::<bool>() {
                if let Some(choice) = control.choice(&d.id, on.into())
                    && !set(d, key, &(choice != 0).to_string())
                {
                    control.reset(on.into());
                }
                rows.push(control.control(title, &[])?);
            } else {
                rows.push(value(Element::text(title), &source)?);
            }
            Ok(())
        };
    if let Some(control) = reverse {
        flag(toggle, "looping", "Loop", true)?;
        flag(control, "autoreverses", "Auto-reverse", false)?;
        if let Some(additive) = additive {
            if let Some(source) = editor::argument(&d.id, "referenceTime") {
                // Turning the mode off would leave an invalid referenceTime in the source.
                rows.push(value(Element::text("Additive reference (s)"), &source)?);
            } else {
                flag(additive, "additive", "Additive", false)?;
            }
        }
    } else {
        flag(toggle, "autoplay", "Autoplay", false)?;
    }
    let source = editor::argument(&d.id, "speed").unwrap_or_else(|| "1".into());
    if let Ok(number) = source.parse::<f64>() {
        let index = SPEEDS
            .iter()
            .position(|s| s.parse() == Ok(number))
            .map_or(-1, |i| i as i64);
        if let Some(choice) = speed.choice(&d.id, index)
            && let Some(chosen) = SPEEDS.get(choice as usize)
            && !set(d, "speed", chosen)
        {
            speed.reset(index);
        }
        rows.push(value(Element::text("Speed"), &format!("{number}×"))?);
        rows.push(speed.control("", &["0.5×", "1×", "2×"])?);
    } else {
        rows.push(value(Element::text("Speed"), &source)?);
    }
    section("Playback", rows)
}

pub fn inspector(_: &mut ViewCall) -> Built {
    // First, in the same order whatever is selected: Veka finds the states of a view by their order.
    let (autoplay, speed) = (Edited::flag()?, Edited::index()?);
    let (looping, reverse) = (Edited::flag()?, Edited::flag()?);
    let additive = Edited::flag()?;
    let declarations = editor::declarations();
    let selection = editor::selection();
    let source = editor::document().unwrap_or_default();
    let Some((i, depth)) = nodes(&source, &declarations)
        .into_iter()
        .find(|(i, _)| Some(&declarations[*i].id) == selection.as_ref())
    else {
        return unavailable(
            "No selection",
            "cube",
            "Select a node in Lyoka Scene or in the code.",
        );
    };
    let d = &declarations[i];
    let component = component(d);
    let name = node_name(d);
    let title = font(verbatim(name.as_deref().unwrap_or(component)), "title3")?;
    let mut rows = vec![title];
    if matches!(component, "Model" | "ClipTrack") && editor::argument(&d.id, "animation").is_some()
    {
        rows.push(playback(
            d,
            &looping,
            &speed,
            Some(&reverse),
            (component == "ClipTrack").then_some(&additive),
        )?);
    }
    if component == "BlendShape" {
        let mut settings = Vec::new();
        for key in ["node", "target", "enabled"] {
            if let Some(raw) = editor::argument(&d.id, key) {
                settings.push(value(verbatim(key), raw.trim_matches('"'))?);
            }
        }
        if let Some(raw) = editor::argument(&d.id, "weight") {
            if let Some(n) = raw
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| (*n as f32).is_finite())
            {
                settings.push(row(
                    "small",
                    vec![
                        secondary(verbatim("Weight"))?,
                        spacer()?,
                        verbatim(&raw),
                        step(
                            d,
                            "minus",
                            "Decrease morph weight",
                            "weight",
                            rounded(n - 0.05).to_string(),
                        )?,
                        step(
                            d,
                            "plus",
                            "Increase morph weight",
                            "weight",
                            rounded(n + 0.05).to_string(),
                        )?,
                    ],
                )?);
            } else {
                settings.push(value(verbatim("Weight"), &raw)?);
            }
        }
        rows.push(section("Blend shape", settings)?);
        return panel("medium", rows);
    }
    let mut about = Vec::new();
    if name.is_some() {
        about.push(value(Element::text("Type"), component)?);
    }
    about.push(value(Element::text("Line"), &d.line.to_string())?);
    if let Some(parent) = editor::argument(&d.id, "parent") {
        about.push(value(Element::text("Parent"), parent.trim_matches('"'))?);
    }
    rows.push(column("small", about)?);
    if depth == 0 {
        rows.push(playback(d, &autoplay, &speed, None, None)?);
    } else {
        rows.push(transform(d, "Position", "position", "[0, 0, 0]", 0.25)?);
        rows.push(transform(d, "Rotation", "rotation", "[0, 0, 0]", 5.)?);
        rows.push(transform(d, "Scale", "scale", "[1, 1, 1]", 0.25)?);
        let properties = COMPONENTS
            .iter()
            .find(|c| c.name == component)
            .map_or(&[][..], |c| c.properties);
        let written = properties
            .iter()
            .filter_map(|(key, _)| Some((key, editor::argument(&d.id, key)?)))
            .map(|(key, text)| value(verbatim(key), text.trim_matches('"')))
            .collect::<Result<Vec<_>, _>>()?;
        if !written.is_empty() {
            rows.push(section("Properties", written)?);
        }
    }
    panel("medium", rows)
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
