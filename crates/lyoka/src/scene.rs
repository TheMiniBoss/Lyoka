use lyoka_core::Vec3;
use lyoka_vk::{ChildView, Value, build_indexed, name};
use serde_json::{Value as Json, json};
use std::path::Path;
use veka_lang::ast::{Arg, Closure, Expr, ExprKind as E, Stmt, StrPart, UnaryOp};

/// Read a UTF-8 Veka source file.
pub fn read(path: &Path) -> Result<String, String> {
    if path.extension().is_none_or(|s| s != "vk") || !path.is_file() {
        return Err("expected an existing .vk file".into());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

fn literal(expr: &Expr) -> Result<Value, String> {
    let unsupported = || format!("{}: static inspection requires a literal value", expr.span);
    Ok(match &expr.kind {
        E::Bool(v) => Value::Bool(*v),
        E::Int(v) => Value::Int(*v),
        E::Float(v) => Value::Number(*v),
        E::Str(parts) => {
            let mut s = String::new();
            for part in parts {
                let StrPart::Text(text) = part else {
                    return Err(unsupported());
                };
                s.push_str(text);
            }
            Value::Text(s)
        }
        E::Unary {
            op: UnaryOp::Neg,
            expr,
        } => Value::Number(-literal(expr)?.as_number().ok_or_else(unsupported)?),
        E::Array(items) => Value::List(items.iter().map(literal).collect::<Result<_, _>>()?),
        _ => return Err(unsupported()),
    })
}

fn json_value(value: &Value) -> Json {
    match value {
        Value::Text(s) => json!(s),
        Value::Bool(v) => json!(v),
        Value::List(items) => Json::Array(items.iter().map(json_value).collect()),
        _ => json!(value.as_number()),
    }
}

fn plugin_call(expr: &Expr) -> Option<(&str, &[Arg], Option<&Closure>)> {
    let (callee, args, block) = match &expr.kind {
        E::Call {
            callee,
            args,
            trailing,
        } => (&**callee, args.as_slice(), trailing.as_ref()),
        _ => (expr, &[][..], None),
    };
    let E::Member { recv, name } = &callee.kind else {
        return None;
    };
    matches!(&recv.kind, E::Ident(id) if id == "lyoka").then_some((name, args, block))
}

fn declaration(stmt: &Stmt, spans: &mut Vec<veka_lang::Span>) -> Result<ChildView, String> {
    let Stmt::Expr(expr) = stmt else {
        return Err("only Lyoka declarations can be inspected inside lyoka.Scene".into());
    };
    let Some((kind, args, block)) = plugin_call(expr) else {
        return Err(format!("{}: expected a Lyoka component", expr.span));
    };
    spans.push(expr.span);
    let children = block
        .into_iter()
        .flat_map(|b| &b.body)
        .map(|child| declaration(child, spans).map(Some))
        .collect::<Result<Vec<_>, _>>()?;
    let args = args
        .iter()
        .map(|arg| Ok((arg.label.clone(), literal(&arg.value)?)))
        .collect::<Result<_, String>>()?;
    Ok(ChildView {
        children,
        name: format!("lyoka.{kind}"),
        args,
    })
}

/// A validated Lyoka declaration and its evaluated world matrix.
pub struct Node {
    /// Evaluated arguments in declaration order.
    pub declaration: ChildView,
    /// Node-to-world matrix, including simulation when requested.
    pub world: lyoka_core::Mat4,
    pub(crate) objects: std::ops::Range<usize>,
    pub(crate) meshes: std::ops::Range<usize>,
    pub(crate) terrain: Option<usize>,
    pub(crate) local: lyoka_core::Transform,
    span: veka_lang::Span,
}

/// A transition detected during one fixed simulation step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent {
    /// Index of the first shape or landscape in Scene::nodes.
    pub first: usize,
    /// Index of the second shape or landscape in Scene::nodes.
    pub second: usize,
    /// Fixed step at 120 Hz, starting at 1.
    pub step: u32,
    /// True on entry and false on separation.
    pub started: bool,
    /// True when at least one shape is a nonblocking sensor.
    pub sensor: bool,
}

/// A single scene block from a Veka source file.
pub struct Scene {
    view: String,
    line: u32,
    /// Nodes in source order.
    pub nodes: Vec<Node>,
    /// Latest contact transitions during this sample, oldest first.
    pub contacts: std::collections::VecDeque<ContactEvent>,
    /// Number of earlier transitions lost to the bounded history.
    pub dropped_contacts: usize,
}

fn nodes(block: &Closure) -> Result<Vec<Node>, String> {
    let mut spans = Vec::new();
    let children = block
        .body
        .iter()
        .map(|stmt| declaration(stmt, &mut spans))
        .collect::<Result<Vec<_>, _>>()?;
    evaluated(&children, |i| spans[i])
}

fn flatten(
    view: &ChildView,
    parent: Option<&str>,
    out: &mut Vec<ChildView>,
    span: &impl Fn(usize) -> veka_lang::Span,
) -> Result<(), String> {
    let here = span(out.len());
    let id = name(view).map_err(|e| format!("{here}: {e}"))?;
    let mut args = view.args.clone();
    if let Some(parent) = parent {
        match view.arg("parent") {
            Some(value) if value.as_str() != Some(parent) => {
                return Err(format!(
                    "{here}: nested node {id} conflicts with parent {parent}"
                ));
            }
            None => args.push((Some("parent".into()), Value::Text(parent.into()))),
            _ => {}
        }
    }
    out.push(ChildView {
        name: view.name.clone(),
        args,
        children: Vec::new(),
    });
    for child in &view.children {
        let child = child
            .as_ref()
            .ok_or_else(|| format!("{here}: expected a Lyoka declaration under {id}"))?;
        flatten(child, Some(id), out, span)?;
    }
    Ok(())
}

/// Construct a scene from evaluated Veka child views without reparsing source.
pub fn from_views(children: &[ChildView]) -> Result<Scene, String> {
    Ok(Scene {
        view: "Preview".into(),
        contacts: Default::default(),
        dropped_contacts: 0,
        line: 0,
        nodes: evaluated(children, |_| veka_lang::Span { line: 0, col: 0 })?,
    })
}

fn evaluated(
    children: &[ChildView],
    span: impl Fn(usize) -> veka_lang::Span,
) -> Result<Vec<Node>, String> {
    let mut flat = Vec::new();
    for child in children {
        flatten(child, None, &mut flat, &span)?;
    }
    let children = &flat;
    let built = build_indexed(children).map_err(|(i, e)| format!("{}: {e}", span(i)))?;
    let mut result = Vec::new();
    for (i, (node, entity)) in children.iter().zip(built.entities).enumerate() {
        let local = built
            .scene
            .local_transform(entity)
            .map_err(|e| e.to_string())?;
        let world = built
            .scene
            .global_transform(entity)
            .map_err(|e| e.to_string())?;
        if !world.is_finite() {
            return Err(format!("{}: non-finite world transform", span(i)));
        }
        result.push(Node {
            declaration: node.clone(),
            objects: 0..0,
            meshes: 0..0,
            terrain: None,
            world,
            local,
            span: span(i),
        });
    }
    Ok(result)
}

impl Scene {
    /// Resolve a geometry index from the paired sampled frame to its declaration.
    pub fn owner(&self, geometry: lyoka_render::query::Geometry) -> Option<&Node> {
        self.nodes.iter().find(|node| match geometry {
            lyoka_render::query::Geometry::Object(i) => node.objects.contains(&i),
            lyoka_render::query::Geometry::Mesh(i) => {
                node.meshes.contains(&i) || node.terrain == Some(i)
            }
        })
    }
}

impl Node {
    fn inspect(&self) -> Result<Json, String> {
        let Self {
            declaration: node,
            world,
            local,
            span,
            ..
        } = self;
        let properties: Json = node
            .args
            .iter()
            .filter_map(|(key, v)| Some((key.as_ref()?.clone(), json_value(v))))
            .collect();
        Ok(json!({
            "line":span.line, "column":span.col,
            "name": name(node)?, "component": node.name, "parent": node.arg("parent").and_then(Value::as_str),
            "properties": properties, "position": local.translation.to_array(),
            "rotationQuaternion": local.rotation.to_array(), "scale": local.scale.to_array(),
            "worldPosition": world.transform_point3(Vec3::ZERO).to_array(), "worldMatrix": world.to_cols_array()
        }))
    }
}

fn visit_expr(expr: &Expr, view: &str, scenes: &mut Vec<Scene>) -> Result<(), String> {
    if let Some((kind, args, block)) = plugin_call(expr) {
        if kind != "Scene" {
            return Err(format!(
                "{}: lyoka.{kind} must be inside lyoka.Scene",
                expr.span
            ));
        }
        let options = args
            .iter()
            .map(|arg| Ok((arg.label.clone(), literal(&arg.value)?)))
            .collect::<Result<Vec<_>, String>>()?;
        lyoka_vk::playback_rate(&options).map_err(|e| format!("{}: {e}", expr.span))?;
        let entries = match block {
            Some(body) => nodes(body)?,
            None => Vec::new(),
        };
        scenes.push(Scene {
            view: view.into(),
            contacts: Default::default(),
            dropped_contacts: 0,
            line: expr.span.line,
            nodes: entries,
        });
    } else {
        match &expr.kind {
            E::Call {
                callee, trailing, ..
            } => {
                visit_expr(callee, view, scenes)?;
                if let Some(block) = trailing {
                    visit(&block.body, view, scenes)?;
                }
            }
            E::Member { recv, .. } => visit_expr(recv, view, scenes)?,
            _ => {}
        }
    }
    Ok(())
}

fn visit(body: &[Stmt], view: &str, scenes: &mut Vec<Scene>) -> Result<(), String> {
    for stmt in body {
        match stmt {
            Stmt::Expr(expr) => visit_expr(expr, view, scenes)?,
            Stmt::If { then, els, .. } => {
                visit(then, view, scenes)?;
                if let Some(other) = els {
                    visit(other, view, scenes)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Resolve literal scene blocks and parent links without loading assets.
pub fn parse(source: &str) -> Result<Vec<Scene>, String> {
    let (module, diagnostics) = veka_lang::parse(source.trim_start_matches('\u{feff}'));
    if let Some(error) = diagnostics.iter().find(|d| d.is_error()) {
        return Err(error.to_string());
    }
    let module = if module
        .items
        .iter()
        .any(|i| matches!(i,veka_lang::ast::Item::Use(u) if u.prefix=="lyoka"))
    {
        veka_lang::add_plugin_views(
            "lyoka",
            std::iter::once("Scene").chain(lyoka_vk::catalog::COMPONENTS.iter().map(|c| c.name)),
        );
        let program = veka_lang::Program::new(source.trim_start_matches('\u{feff}'));
        if let Some(error) = program.errors().iter().find(|d| d.is_error()) {
            return Err(error.to_string());
        }
        program.module()
    } else {
        std::rc::Rc::new(module)
    };
    let mut scenes = Vec::new();
    for view in module.views() {
        visit(&view.body, &view.name, &mut scenes)?;
    }
    if scenes.is_empty() {
        return Err("1:1: no lyoka.Scene found in this file".into());
    }
    Ok(scenes)
}

/// Produce a JSON description of the authored transforms.
pub fn inspect(source: &str) -> Result<Json, String> {
    let parsed = parse(source)?;
    let count: usize = parsed.iter().map(|s| s.nodes.len()).sum();
    let mut scenes = Vec::new();
    for scene in parsed {
        let nodes = scene
            .nodes
            .iter()
            .map(Node::inspect)
            .collect::<Result<Vec<_>, _>>()?;
        scenes.push(json!({"view":scene.view,"line":scene.line,"nodes":nodes}));
    }
    Ok(json!({"sceneCount": scenes.len(), "nodeCount":count, "scenes":scenes}))
}
