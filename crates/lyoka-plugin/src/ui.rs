//! Checked wrappers for the controls of Veka's schema that its Rust SDK has no function for.
#![allow(unsafe_code)]
use std::ffi::{CStr, CString};
use std::mem::offset_of;
use std::ptr::null_mut;
use veka_plugin::veka::{
    VekaApi, VekaHierarchy, VekaPaint, VekaParam, VekaPickerStyle, VekaState, VekaValue,
};
use veka_plugin::{Element, veka};

/// An argument of a view or of a modifier.
pub enum Arg {
    /// A text, translated by the editor.
    Text(String),
    /// A name: `.leading`, `.headline`.
    Name(&'static str),
    /// A color of the theme, by its token.
    Token(&'static str),
    /// The quieter shade of a color of the theme.
    Secondary(&'static str),
    Number(f64),
    Action(Box<dyn Fn()>),
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

/// Calls `f` with the arguments as Veka wants them.
fn with_args<R>(args: Vec<(&str, Arg)>, f: impl FnOnce(&[VekaParam]) -> R) -> R {
    let api = veka();
    let names: Vec<CString> = args.iter().map(|(name, _)| c(name)).collect();
    let texts: Vec<CString> = args
        .iter()
        .map(|(_, arg)| match arg {
            Arg::Text(s) => c(s),
            Arg::Name(s) | Arg::Token(s) | Arg::Secondary(s) => c(s),
            Arg::Number(_) | Arg::Action(_) => CString::default(),
        })
        .collect();
    let mut paints: Vec<*mut VekaPaint> = Vec::new();
    let mut paint = |token: &CStr, hierarchy| {
        // SAFETY: the paint is owned here, copied by `paint_value` when it is used, and freed below.
        unsafe {
            let paint = (api.token)(token.as_ptr(), hierarchy);
            paints.push(paint);
            (api.paint_value)(paint)
        }
    };
    let params: Vec<VekaParam> = args
        .into_iter()
        .zip(names.iter().zip(&texts))
        .map(|((_, arg), (name, text))| {
            // SAFETY: Veka reads the names and the texts during `f`, and they outlive it. An action is
            // consumed by the one element it is given to.
            let value: VekaValue = unsafe {
                match arg {
                    Arg::Text(_) => (api.string)(text.as_ptr()),
                    Arg::Name(_) => (api.enum_)(text.as_ptr()),
                    Arg::Token(_) => paint(text, VekaHierarchy::Primary),
                    Arg::Secondary(_) => paint(text, VekaHierarchy::Secondary),
                    Arg::Number(n) => (api.number)(n),
                    Arg::Action(action) => veka_plugin::action(action),
                }
            };
            VekaParam {
                name: name.as_ptr(),
                value,
            }
        })
        .collect();
    let result = f(&params);
    for paint in paints {
        // SAFETY: made above, no longer used.
        unsafe { (api.paint_free)(paint) };
    }
    result
}

/// The view `name` of the schema.
pub fn view(
    name: &CStr,
    args: Vec<(&str, Arg)>,
    children: Vec<Element>,
) -> Result<Element, String> {
    let children: Vec<_> = children.into_iter().map(Element::into_raw).collect();
    with_args(args, |params| {
        // SAFETY: Veka consumes the children and returns an owned element.
        unsafe {
            Element::from_raw((veka().element)(
                name.as_ptr(),
                params.as_ptr(),
                params.len(),
                children.as_ptr(),
                children.len(),
            ))
        }
    })
    .ok_or_else(Element::last_error)
}

/// `element` with the modifier `name` of the schema.
pub fn modify(element: Element, name: &CStr, args: Vec<(&str, Arg)>) -> Result<Element, String> {
    with_args(args, |params| {
        // SAFETY: the modifier consumes the element and returns an owned one.
        element
            .map(|e| unsafe { (veka().modifier)(e, name.as_ptr(), params.as_ptr(), params.len()) })
    })
}

/// A text of the scene, such as a name: never translated.
pub fn verbatim(text: &str) -> Element {
    let api = veka();
    if !api.has(offset_of!(VekaApi, text_verbatim)) {
        return Element::text(text);
    }
    let text = c(text);
    // SAFETY: Veka copies the text and returns an owned element.
    unsafe { Element::from_raw((api.text_verbatim)(text.as_ptr())) }.expect("veka_text_verbatim")
}

/// A value of the source that a control edits. The control writes in a state of Veka. The next
/// evaluation of the panel compares it with the source: a source that changed (another selection, an
/// undo, the code) wins, else the difference is what the person chose.
pub struct Edited {
    shown: Shown,
    source: *mut VekaState,
}

enum Shown {
    Flag(*mut VekaState),
    Index(*mut VekaState),
}

impl Shown {
    fn get(&self) -> i64 {
        // SAFETY: a state of the view being evaluated, of this type, on its thread.
        unsafe {
            match *self {
                Shown::Flag(s) => (veka().state_get_bool)(null_mut(), s).into(),
                Shown::Index(s) => (veka().state_get_int)(null_mut(), s),
            }
        }
    }

    fn set(&self, value: i64) {
        // SAFETY: as in `get`.
        unsafe {
            match *self {
                Shown::Flag(s) => (veka().state_set_bool)(null_mut(), s, value != 0),
                Shown::Index(s) => (veka().state_set_int)(null_mut(), s, value),
            }
        }
    }
}

/// A state just made by Veka.
fn made(state: *mut VekaState) -> Result<*mut VekaState, String> {
    (!state.is_null())
        .then_some(state)
        .ok_or_else(Element::last_error)
}

impl Edited {
    /// Yes or no. Always make the values of a view in the same order.
    pub fn flag() -> Result<Self, String> {
        // SAFETY: called while a view is evaluated; Veka owns the state.
        Self::new(|| {
            Ok(Shown::Flag(made(unsafe {
                (veka().state_new_bool)(null_mut(), false)
            })?))
        })
    }

    /// The place of a choice in a list, -1 for none. Always make the values of a view in the same order.
    pub fn index() -> Result<Self, String> {
        // SAFETY: as in `flag`.
        Self::new(|| {
            Ok(Shown::Index(made(unsafe {
                (veka().state_new_int)(null_mut(), -1)
            })?))
        })
    }

    fn new(shown: impl FnOnce() -> Result<Shown, String>) -> Result<Self, String> {
        let api = veka();
        if !api.has(offset_of!(VekaApi, text_verbatim)) {
            return Err("Lyoka's panels need a newer Veka".into());
        }
        Ok(Self {
            shown: shown()?,
            // SAFETY: as in `flag`.
            source: made(unsafe { (api.state_new_int)(null_mut(), 0) })?,
        })
    }

    /// The choice the person made since the last evaluation, if any. `source` is the choice written in the
    /// source and `key` says what is edited.
    pub fn choice(&self, key: &str, source: i64) -> Option<i64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        (key, source).hash(&mut hasher);
        let seen = hasher.finish() as i64;
        // SAFETY: an integer state of the view being evaluated, on its thread.
        let known = unsafe { (veka().state_get_int)(null_mut(), self.source) };
        if known != seen {
            // SAFETY: as above.
            unsafe { (veka().state_set_int)(null_mut(), self.source, seen) };
            self.shown.set(source);
            return None;
        }
        Some(self.shown.get()).filter(|shown| *shown != source)
    }

    /// Shows what the source says again: the edit was refused.
    pub fn reset(&self, source: i64) {
        self.shown.set(source);
    }

    /// The control: a switch, or `labels` side by side.
    pub fn control(&self, title: &str, labels: &[&str]) -> Result<Element, String> {
        let title = c(title);
        let labels: Vec<CString> = labels.iter().map(|l| c(l)).collect();
        let labels: Vec<_> = labels.iter().map(|l| l.as_ptr()).collect();
        // SAFETY: the texts live through the call; the state belongs to this view and has the type wanted.
        unsafe {
            Element::from_raw(match self.shown {
                Shown::Flag(s) => (veka().toggle)(title.as_ptr(), s),
                Shown::Index(s) => (veka().picker)(
                    title.as_ptr(),
                    s,
                    labels.as_ptr(),
                    labels.len(),
                    VekaPickerStyle::Segmented,
                ),
            })
        }
        .ok_or_else(Element::last_error)
    }
}
