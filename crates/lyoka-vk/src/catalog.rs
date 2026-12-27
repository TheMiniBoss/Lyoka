//! Shared descriptions for registration, validation and MCP discovery.

#[derive(Clone, Copy)]
/// Supported argument shapes and ranges.
pub enum Kind {
    /// One finite weight per morph target.
    Weights,
    /// Finite scalar for a single morph target.
    MorphWeight,
    /// Nonempty string.
    Text,
    /// Boolean.
    Flag,
    /// Three finite numbers.
    Vector,
    /// Two positive numbers.
    Size,
    /// Degrees strictly between zero and 180.
    Fov,
    /// Nonnegative number.
    Intensity,
    /// Strictly positive number.
    Positive,
    /// Integer in 0..=4096.
    Count,
    /// Terrain subdivisions in 2..=256.
    Resolution,
    /// Number from zero to one inclusive.
    Fraction,
    /// RGB hexadecimal string.
    Color,
}

use Kind::*;

/// A direct child of lyoka.Scene.
pub struct Component {
    /// Unqualified component name.
    pub name: &'static str,
    /// Component-specific named arguments.
    pub properties: &'static [(&'static str, Kind)],
    /// Mandatory named arguments.
    pub required: &'static [&'static str],
}

/// Named arguments shared by all nodes.
pub const COMMON: &[(&str, Kind)] = &[
    ("parent", Text),
    ("position", Vector),
    ("rotation", Vector),
    ("scale", Vector),
];

/// Node types understood by the plugin.
pub const COMPONENTS: &[Component] = &[
    Component {
        name: "Particles",
        properties: &[
            ("count", Count),
            ("speed", Intensity),
            ("lifetime", Positive),
            ("radius", Positive),
            ("color", Color),
        ],
        required: &[],
    },
    Component {
        name: "RigidBody",
        properties: &[
            ("dynamic", Flag),
            ("mass", Positive),
            ("velocity", Vector),
            ("restitution", Fraction),
            ("friction", Intensity),
        ],
        required: &["parent"],
    },
    Component {
        name: "Environment",
        properties: &[
            ("sky", Color),
            ("hdr", Text),
            ("exposure", Intensity),
            ("bloom", Fraction),
            ("vignette", Fraction),
            ("fog", Intensity),
        ],
        required: &[],
    },
    Component {
        name: "AreaLight",
        properties: &[
            ("range", Positive),
            ("intensity", Intensity),
            ("color", Color),
            ("temperature", Positive),
            ("size", Size),
        ],
        required: &["size"],
    },
    Component {
        name: "PointLight",
        properties: &[
            ("temperature", Positive),
            ("range", Positive),
            ("intensity", Intensity),
            ("color", Color),
        ],
        required: &[],
    },
    Component {
        name: "SpotLight",
        properties: &[
            ("temperature", Positive),
            ("range", Positive),
            ("intensity", Intensity),
            ("color", Color),
            ("angle", Fov),
        ],
        required: &[],
    },
    Component {
        name: "Cube",
        properties: &[("color", Color), ("cornerRadius", Fraction)],
        required: &[],
    },
    Component {
        name: "Sphere",
        properties: &[("color", Color)],
        required: &[],
    },
    Component {
        name: "Cylinder",
        properties: &[("color", Color)],
        required: &[],
    },
    Component {
        name: "Cone",
        properties: &[("color", Color)],
        required: &[],
    },
    Component {
        name: "Capsule3D",
        properties: &[("color", Color)],
        required: &[],
    },
    Component {
        name: "Plane",
        properties: &[("color", Color)],
        required: &[],
    },
    Component {
        name: "Entity",
        properties: &[
            ("enabled", Flag),
            ("moveTo", Vector),
            ("rotateTo", Vector),
            ("scaleTo", Vector),
            ("spin", Vector),
            ("duration", Positive),
            ("delay", Intensity),
            ("looping", Flag),
            ("autoreverses", Flag),
            ("smooth", Flag),
        ],
        required: &[],
    },
    Component {
        name: "Camera",
        properties: &[
            ("fieldOfView", Fov),
            ("orthographicHeight", Positive),
            ("nearClip", Positive),
            ("farClip", Positive),
        ],
        required: &[],
    },
    Component {
        name: "DirectionalLight",
        properties: &[
            ("temperature", Positive),
            ("intensity", Intensity),
            ("shadows", Flag),
            ("color", Color),
        ],
        required: &[],
    },
    Component {
        name: "Landscape",
        properties: &[
            ("size", Size),
            ("heightmap", Text),
            ("color", Color),
            ("texture", Text),
            ("height", Intensity),
            ("resolution", Resolution),
            ("vegetation", Count),
        ],
        required: &["size"],
    },
    Component {
        name: "Model",
        properties: &[
            ("source", Text),
            ("animation", Text),
            ("speed", Intensity),
            ("looping", Flag),
            ("autoreverses", Flag),
            ("delay", Intensity),
            ("timeOffset", Intensity),
            ("trimStart", Intensity),
            ("trimEnd", Positive),
            ("blendShapeWeights", Weights),
        ],
        required: &["source"],
    },
    Component {
        name: "InputTarget",
        properties: &[
            ("acceptsInput", Flag),
            ("hoverColor", Color),
            ("selectedColor", Color),
        ],
        required: &["parent"],
    },
    Component {
        name: "BlendShape",
        properties: &[
            ("node", Text),
            ("target", Text),
            ("weight", MorphWeight),
            ("enabled", Flag),
        ],
        required: &["parent", "node", "target", "weight"],
    },
    Component {
        name: "ClipMarker",
        properties: &[("time", Intensity), ("enabled", Flag)],
        required: &["time", "parent"],
    },
    Component {
        name: "ClipTrack",
        properties: &[
            ("animation", Text),
            ("speed", Intensity),
            ("looping", Flag),
            ("autoreverses", Flag),
            ("delay", Intensity),
            ("timeOffset", Intensity),
            ("trimStart", Intensity),
            ("trimEnd", Positive),
            ("duration", Positive),
            ("fadeIn", Intensity),
            ("fadeOut", Intensity),
            ("weight", Fraction),
            ("keyedOnly", Flag),
            ("additive", Flag),
            ("referenceTime", Intensity),
            ("maskRoot", Text),
            ("enabled", Flag),
        ],
        required: &["animation", "parent"],
    },
    Component {
        name: "Material",
        properties: &[
            ("color", Color),
            ("metallic", Fraction),
            ("roughness", Fraction),
            ("texture", Text),
            ("transparent", Flag),
            ("opacityThreshold", Fraction),
            ("opacity", Fraction),
            ("metallicRoughnessTexture", Text),
            ("normalTexture", Text),
            ("normalScale", Intensity),
            ("unlit", Flag),
            ("emissiveColor", Color),
            ("emissiveIntensity", Intensity),
            ("emissiveTexture", Text),
            ("occlusionTexture", Text),
            ("occlusionStrength", Fraction),
        ],
        required: &["parent"],
    },
];
