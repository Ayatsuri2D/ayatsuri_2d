//! The puppet model: what a rig IS, independent of any file encoding.
//!
//! `ayatsuri-import` builds one of these from a `.moc3`; the `.aom` container
//! serializes one; `ayatsuri-core` evaluates one. Pools are flat and
//! keyform-major so the runtime reads linearly.
//!
//! Coordinates are model units, y up, matching moc3. Pixels enter only
//! through [`Canvas::pixels_per_unit`].

use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Bulk arrays serialize as MessagePack `bin` (packed little endian), never
/// as element lists; docs/aom-format.md rule 1, measured there.
pub mod f32_bin {
    use alloc::vec::Vec;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[f32], s: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::with_capacity(v.len() * 4);
        for x in v {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        s.serialize_bytes(&bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f32>, D::Error> {
        let bytes = serde_bytes::ByteBuf::deserialize(d)?;
        if bytes.len() % 4 != 0 {
            return Err(serde::de::Error::custom("f32 blob length not a multiple of 4"));
        }
        let (chunks, _) = bytes.as_chunks::<4>();
        Ok(chunks.iter().map(|c| f32::from_le_bytes(*c)).collect())
    }
}

/// Same for 32-bit index arrays.
pub mod u32_bin {
    use alloc::vec::Vec;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u32], s: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::with_capacity(v.len() * 4);
        for x in v {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        s.serialize_bytes(&bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
        let bytes = serde_bytes::ByteBuf::deserialize(d)?;
        if bytes.len() % 4 != 0 {
            return Err(serde::de::Error::custom("u32 blob length not a multiple of 4"));
        }
        let (chunks, _) = bytes.as_chunks::<4>();
        Ok(chunks.iter().map(|c| u32::from_le_bytes(*c)).collect())
    }
}

/// Same for 16-bit index arrays.
pub mod u16_bin {
    use alloc::vec::Vec;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u16], s: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::with_capacity(v.len() * 2);
        for x in v {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        s.serialize_bytes(&bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u16>, D::Error> {
        let bytes = serde_bytes::ByteBuf::deserialize(d)?;
        if bytes.len() % 2 != 0 {
            return Err(serde::de::Error::custom("u16 blob length not a multiple of 2"));
        }
        let (chunks, _) = bytes.as_chunks::<2>();
        Ok(chunks.iter().map(|c| u16::from_le_bytes(*c)).collect())
    }
}

/// The stage the puppet is placed on.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Canvas {
    pub pixels_per_unit: f32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub width: f32,
    pub height: f32,
}

/// A rigger-facing control: one scalar the host drives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Parameter {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Values wrap around the range instead of clamping (turn-around heads).
    pub repeat: bool,
    /// Displayed decimal places; also sets the key-snap epsilon the runtime
    /// uses (10^-decimals, the behaviour PurismCore verified).
    pub decimals: i32,
    /// Drives blend shapes (see [`BlendShape`]) instead of keyforms: its
    /// base key at 0.0 holds no keyform and the others add on top.
    #[serde(default)]
    pub blend_shape: bool,
}

/// One interpolation axis of a binding: a parameter and the key values at
/// which keyforms exist. Keys are strictly increasing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BindingAxis {
    pub parameter: u32,
    pub keys: Vec<f32>,
}

/// Which parameters move an object, in file order.
///
/// An object's keyforms form the cartesian product of its axes' keys, stored
/// with the FIRST axis varying fastest:
/// `keyform = sum(key_index[i] * stride[i])`, `stride[0] = 1`,
/// `stride[i+1] = stride[i] * keys[i].len()`. No axes means one keyform.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Binding {
    pub axes: Vec<BindingAxis>,
    /// Extended interpolation on some of the axes (Cubism 4.0): keyforms
    /// blend along a curve instead of a straight line. Empty for most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<AxisCurve>,
}

/// Extended interpolation on one parameter of a binding.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AxisCurve {
    pub parameter: u32,
    pub kind: CurveKind,
}

/// How the keyforms between keys follow a curve. `points` is how many keys
/// a moc3 export adds between two keys to carry the curve; `scale` bends
/// an ellipse's orbit further out (1 is the plain curve through the keys).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CurveKind {
    Ellipse { points: u8, scale: f32 },
    Sns { points: u8 },
}

impl CurveKind {
    pub fn points(self) -> u8 {
        match self {
            CurveKind::Ellipse { points, .. } | CurveKind::Sns { points } => points,
        }
    }
}

impl Binding {
    /// The curve set on `parameter`, if any.
    pub fn curve(&self, parameter: u32) -> Option<CurveKind> {
        self.curves.iter().find(|c| c.parameter == parameter).map(|c| c.kind)
    }
}

impl Binding {
    /// How many keyforms the cartesian product calls for.
    pub fn keyform_count(&self) -> usize {
        self.axes.iter().fold(1usize, |acc, a| acc.saturating_mul(a.keys.len().max(1)))
    }
}

/// Visibility grouping. Parts form a tree; opacity multiplies down it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub parent_part: Option<u32>,
    pub visible: bool,
    pub enabled: bool,
    pub binding: Binding,
    /// Per keyform.
    pub draw_orders: Vec<f32>,
    /// Drawn offscreen (Cubism 5.3): its children paint into a layer of
    /// their own first, which lands on the canvas as one image.
    // always written: a field after it must not shift in the timelapse's
    // positional arrays (see `ArtMesh::clip_group`)
    #[serde(default)]
    pub offscreen: Option<Offscreen>,
    /// Blend shapes on its draw order and offscreen opacity (Cubism 5.0).
    #[serde(default)]
    pub blend_shapes: Vec<BlendShape>,
}

/// How an offscreen part's layer lands on the canvas. Its children keep
/// together in the draw order while it is on, as a draw order group does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offscreen {
    /// Art meshes whose alpha clips the layer.
    #[serde(default)]
    pub masks: Vec<u32>,
    /// Show the layer outside the masks instead of inside.
    #[serde(default)]
    pub inverted: bool,
    #[serde(default)]
    pub blend: Blend,
    /// Per part keyform.
    pub opacities: Vec<f32>,
}

/// Free-form deformation lattice. The grid's control points live in the
/// PARENT's space; children of this deformer express their coordinates in
/// this deformer's normalized [0,1] x [0,1] domain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpData {
    pub rows: u32,
    pub cols: u32,
    /// Interpolate cells as quads (bilinear) rather than split triangles.
    pub quad: bool,
    /// Per keyform.
    pub opacities: Vec<f32>,
    /// Keyform-major control points: `keyforms * (rows+1)*(cols+1) * 2`.
    #[serde(with = "f32_bin")]
    pub positions: Vec<f32>,
}

impl WarpData {
    pub fn grid_points(&self) -> usize {
        (self.rows as usize)
            .saturating_add(1)
            .saturating_mul((self.cols as usize).saturating_add(1))
    }
}

/// Rotate / scale / reflect children about an origin given in the parent's
/// space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RotationData {
    pub base_angle: f32,
    /// All per keyform.
    pub opacities: Vec<f32>,
    pub angles: Vec<f32>,
    pub origins_x: Vec<f32>,
    pub origins_y: Vec<f32>,
    pub scales: Vec<f32>,
    pub reflect_x: Vec<bool>,
    pub reflect_y: Vec<bool>,
}

/// A bone: a rotation deformer that meshes can also be weighted to. Its
/// keyforms are a rotation deformer's and evaluate the same way, so an
/// unweighted child follows it rigidly, as under a rotation deformer;
/// meshes with a [`Skin`] blend between the bones they are weighted to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneData {
    /// Origin (the joint), angle, scale and reflection, per keyform, in
    /// the parent's space. Its `scales` scale the bone's x axis.
    pub rotation: RotationData,
    /// Rest length from the joint along the bone's local y axis, in the
    /// bone's own units. Only drawing, weight painting and IK read it.
    #[serde(default)]
    pub length: f32,
    /// All per keyform, or empty. The y axis's scale; empty scales it as
    /// the x axis.
    #[serde(default)]
    pub scales_y: Vec<f32>,
    /// Shear in degrees: how far the x axis and the y axis turn on their
    /// own, past the bone's angle. Empty is no shear.
    #[serde(default)]
    pub shears_x: Vec<f32>,
    #[serde(default)]
    pub shears_y: Vec<f32>,
    /// What the bone takes from its parent.
    #[serde(default)]
    pub inherit: Inherit,
    /// Auto IK stops here: dragging a bone below it by its tip bends the
    /// bones up to this one and no further.
    #[serde(default)]
    pub chain_root: bool,
}

impl BoneData {
    /// A bone with only a rotation deformer's keyforms.
    pub fn new(rotation: RotationData, length: f32) -> Self {
        Self {
            rotation,
            length,
            scales_y: Vec::new(),
            shears_x: Vec::new(),
            shears_y: Vec::new(),
            inherit: Inherit::Normal,
            chain_root: false,
        }
    }
}

/// What a bone takes from its parent's frame at its joint. The joint
/// always lands where the parent maps it; the rest is the parent's turn,
/// its scale (shear included) and its reflection.
///
/// Under another bone that shears, scales unevenly or reflects, the frame
/// is that bone's whole map: its turn is the turn of its y axis, its
/// reflection a flip of its x axis, and its scale what is left. Under
/// anything else (a rotation deformer, a warp, a bone that only turns and
/// scales evenly) the frame is what a rotation deformer reads there: the
/// turn of a short vertical step and the parent's scale, with no
/// reflection, so `NoScale` and `NoScaleOrReflection` agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Inherit {
    /// The parent's whole frame.
    #[default]
    Normal,
    /// Only where the joint lands.
    OnlyTranslation,
    /// The parent's scale, not its turn or reflection.
    NoRotationOrReflection,
    /// The parent's turn and reflection, not its scale.
    NoScale,
    /// The parent's turn alone.
    NoScaleOrReflection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeformerKind {
    Warp(WarpData),
    Rotation(RotationData),
    Bone(BoneData),
}

impl DeformerKind {
    /// The rotation keyforms of a rotation deformer or a bone.
    pub fn rotation(&self) -> Option<&RotationData> {
        match self {
            DeformerKind::Rotation(r) | DeformerKind::Bone(BoneData { rotation: r, .. }) => Some(r),
            DeformerKind::Warp(_) => None,
        }
    }

    pub fn rotation_mut(&mut self) -> Option<&mut RotationData> {
        match self {
            DeformerKind::Rotation(r) | DeformerKind::Bone(BoneData { rotation: r, .. }) => Some(r),
            DeformerKind::Warp(_) => None,
        }
    }

    pub fn is_bone(&self) -> bool {
        matches!(self, DeformerKind::Bone(_))
    }
}

/// A node in the deformation hierarchy. Deformers are stored in topological
/// order, parents strictly before children, so the runtime evaluates them in
/// index order; import validates this.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deformer {
    pub id: String,
    pub parent_part: Option<u32>,
    pub parent_deformer: Option<u32>,
    pub visible: bool,
    pub enabled: bool,
    pub binding: Binding,
    pub kind: DeformerKind,
    /// Multiply and screen colour per keyform, as on art meshes: passed
    /// down to everything under the deformer.
    #[serde(default, with = "f32_bin")]
    pub multiply: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub screen: Vec<f32>,
    /// Blend shapes on its grid or rotation, opacity and colour (warps
    /// Cubism 4.2, rotations 5.0).
    #[serde(default)]
    pub blend_shapes: Vec<BlendShape>,
}

/// Drawable flag bits, matching moc3 slot 42.
pub mod flags {
    pub const BLEND_ADDITIVE: u8 = 1 << 0;
    pub const BLEND_MULTIPLICATIVE: u8 = 1 << 1;
    pub const DOUBLE_SIDED: u8 = 1 << 2;
    pub const INVERTED_MASK: u8 = 1 << 3;
}

/// How a mesh's colour meets what is drawn under it, in moc3 5.3's order
/// (its number is the moc3 code). The two `Compatible` modes are the
/// premultiplied Add and Multiply every moc3 before 5.3 has, which the
/// `flags` bits also say; the rest need the backdrop to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorBlend {
    #[default]
    Normal,
    AddCompatible,
    MultiplyCompatible,
    Add,
    AddGlow,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    Overlay,
    SoftLight,
    HardLight,
    LinearLight,
    Hue,
    Color,
}

impl ColorBlend {
    pub const ALL: [ColorBlend; 18] = [
        ColorBlend::Normal,
        ColorBlend::AddCompatible,
        ColorBlend::MultiplyCompatible,
        ColorBlend::Add,
        ColorBlend::AddGlow,
        ColorBlend::Darken,
        ColorBlend::Multiply,
        ColorBlend::ColorBurn,
        ColorBlend::LinearBurn,
        ColorBlend::Lighten,
        ColorBlend::Screen,
        ColorBlend::ColorDodge,
        ColorBlend::Overlay,
        ColorBlend::SoftLight,
        ColorBlend::HardLight,
        ColorBlend::LinearLight,
        ColorBlend::Hue,
        ColorBlend::Color,
    ];

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(c: u8) -> Option<Self> {
        Self::ALL.get(c as usize).copied()
    }
}

/// How a mesh's alpha meets the backdrop's, in moc3 5.3's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AlphaBlend {
    #[default]
    Over,
    Atop,
    Out,
    Conjoint,
    Disjoint,
}

impl AlphaBlend {
    pub const ALL: [AlphaBlend; 5] = [
        AlphaBlend::Over,
        AlphaBlend::Atop,
        AlphaBlend::Out,
        AlphaBlend::Conjoint,
        AlphaBlend::Disjoint,
    ];

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(c: u8) -> Option<Self> {
        Self::ALL.get(c as usize).copied()
    }
}

/// A mesh's blend: colour and alpha. moc3 5.3 stores it as one word,
/// colour in the low byte and alpha in the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Blend {
    pub color: ColorBlend,
    pub alpha: AlphaBlend,
}

impl Blend {
    pub const NORMAL: Blend = Blend { color: ColorBlend::Normal, alpha: AlphaBlend::Over };

    /// The blend a mesh draws with: what it stores, or for a mesh saved
    /// before blends had their own field, what its flag bits say.
    pub fn of(stored: Blend, mesh_flags: u8) -> Blend {
        if stored != Blend::NORMAL {
            return stored;
        }
        let color = if mesh_flags & flags::BLEND_ADDITIVE != 0 {
            ColorBlend::AddCompatible
        } else if mesh_flags & flags::BLEND_MULTIPLICATIVE != 0 {
            ColorBlend::MultiplyCompatible
        } else {
            ColorBlend::Normal
        };
        Blend { color, alpha: AlphaBlend::Over }
    }

    /// Draws with plain hardware blending (no backdrop read). The two
    /// compatible modes ignore the alpha blend, as in Cubism.
    pub fn is_simple(self) -> bool {
        matches!(self.color, ColorBlend::AddCompatible | ColorBlend::MultiplyCompatible)
            || self == Blend::NORMAL
    }

    pub fn to_moc3(self) -> i32 {
        i32::from(self.color.code()) | i32::from(self.alpha.code()) << 8
    }

    pub fn from_moc3(word: i32) -> Blend {
        Blend {
            color: ColorBlend::from_code((word & 0xff) as u8).unwrap_or_default(),
            alpha: AlphaBlend::from_code(((word >> 8) & 0xff) as u8).unwrap_or_default(),
        }
    }

    /// The flag bits a moc3 before 5.3 can carry: the closest of normal,
    /// add and multiply. `exact` is false when that changes how it looks.
    pub fn legacy_bits(self) -> (u8, bool) {
        use ColorBlend::*;
        let (bits, same) = match self.color {
            Normal => (0, true),
            AddCompatible => return (flags::BLEND_ADDITIVE, true),
            MultiplyCompatible => return (flags::BLEND_MULTIPLICATIVE, true),
            Add | AddGlow | Lighten | Screen | ColorDodge => (flags::BLEND_ADDITIVE, false),
            Multiply | Darken | ColorBurn | LinearBurn => (flags::BLEND_MULTIPLICATIVE, false),
            Overlay | SoftLight | HardLight | LinearLight | Hue | Color => (0, false),
        };
        (bits, same && self.alpha == AlphaBlend::Over)
    }
}

/// A textured triangle mesh: the thing that is actually drawn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtMesh {
    pub id: String,
    pub parent_part: Option<u32>,
    pub parent_deformer: Option<u32>,
    pub visible: bool,
    pub enabled: bool,
    pub texture: u32,
    pub flags: u8,
    /// Colour and alpha blend; Normal and Over by default, and for files
    /// saved before it existed (their flag bits still count, see
    /// [`Blend::of`]).
    #[serde(default)]
    pub blend: Blend,
    pub vertex_count: u32,
    /// `vertex_count * 2`, shared by every keyform.
    #[serde(with = "f32_bin")]
    pub uvs: Vec<f32>,
    /// Triangle list, indices local to this mesh.
    #[serde(with = "u16_bin")]
    pub indices: Vec<u16>,
    /// Art meshes whose alpha clips this one.
    pub masks: Vec<u32>,
    /// A clip group (index into `Model::clip_groups`) whose masks clip this
    /// mesh too.
    // always written: the timelapse stores models as positional arrays, where
    // a skipped field in the middle would shift every later one
    #[serde(default)]
    pub clip_group: Option<u32>,
    /// Also clipped by whatever its masks are clipped by: a highlight
    /// clipped by the iris stays inside the eye white the iris is clipped by.
    #[serde(default)]
    pub clip_inherit: bool,
    pub binding: Binding,
    /// All per keyform.
    pub opacities: Vec<f32>,
    pub draw_orders: Vec<f32>,
    /// Keyform-major vertex positions: `keyforms * vertex_count * 2`.
    #[serde(with = "f32_bin")]
    pub positions: Vec<f32>,
    /// Shapes added on top of the blended keyform, in no particular order.
    // always written: a field after it must not shift in the timelapse's
    // positional arrays (see `clip_group`)
    #[serde(default)]
    pub blend_shapes: Vec<BlendShape>,
    /// Multiply colour per keyform, rgb (`keyforms * 3`), 0 to 1; empty is
    /// white, which leaves the art as it is (Cubism 4.2).
    #[serde(default, with = "f32_bin")]
    pub multiply: Vec<f32>,
    /// Screen colour per keyform, rgb; empty is black, which leaves the art
    /// as it is.
    #[serde(default, with = "f32_bin")]
    pub screen: Vec<f32>,
    /// Bone weights; none follows the parent deformer alone, as before.
    #[serde(default)]
    pub skin: Option<Skin>,
}

/// A mesh's bone weights, any number per vertex: vertex `v`'s (bone,
/// weight) pairs are `bones[offsets[v]..offsets[v + 1]]` with the same
/// range of `weights`. A vertex's weights sum to 1 at most: what is left,
/// and all of a vertex with no pairs, follows the parent deformer alone.
/// Bones are deformer indices, each a [`DeformerKind::Bone`] under the mesh's parent deformer (any bone when
/// the mesh has none), with only rotation deformers and bones between.
///
/// A weighted mesh's keyforms and blend shapes are made first, in its
/// parent's space; then each vertex moves by its bones' change from their
/// rest pose (every parameter at its default), blended by weight; then the
/// parent deformer applies as usual.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Skin {
    /// `vertex_count + 1` offsets into `bones`: the first 0, never falling,
    /// the last `bones.len()`.
    #[serde(with = "u32_bin")]
    pub offsets: Vec<u32>,
    /// Deformer indices.
    #[serde(with = "u32_bin")]
    pub bones: Vec<u32>,
    /// Parallel to `bones`.
    #[serde(with = "f32_bin")]
    pub weights: Vec<f32>,
    /// The pose the weights were bound in: for each bone in `bind_bones`,
    /// six floats in `bind_maps` (m00, m01, m10, m11, tx, ty), the map of
    /// its chain of rotation deformers and bones in the mesh parent's
    /// space at that pose. A vertex moves by its bones' change from their
    /// bind. A bone with no bind here (files saved before binds existed)
    /// is bound where it sits with every parameter at its default.
    #[serde(with = "u32_bin")]
    pub bind_bones: Vec<u32>,
    #[serde(with = "f32_bin")]
    pub bind_maps: Vec<f32>,
}

impl Skin {
    /// The bind map of `bone`, when it has one.
    pub fn bind_of(&self, bone: u32) -> Option<[f32; 6]> {
        let i = self.bind_bones.iter().position(|&b| b == bone)?;
        let m = self.bind_maps.get(i.checked_mul(6)?..i.checked_mul(6)?.checked_add(6)?)?;
        m.try_into().ok()
    }

    /// Set (or add) the bind map of `bone`.
    pub fn set_bind(&mut self, bone: u32, map: [f32; 6]) {
        // a list out of step is dropped rather than misread
        if self.bind_maps.len() != self.bind_bones.len().saturating_mul(6) {
            self.bind_bones.clear();
            self.bind_maps.clear();
        }
        match self.bind_bones.iter().position(|&b| b == bone) {
            Some(i) => {
                if let Some(slot) = self.bind_maps.get_mut(i * 6..i * 6 + 6) {
                    slot.copy_from_slice(&map);
                }
            }
            None => {
                self.bind_bones.push(bone);
                self.bind_maps.extend_from_slice(&map);
            }
        }
    }

    /// From each vertex's (bone, weight) pairs.
    pub fn from_pairs<'a>(per_vertex: impl IntoIterator<Item = &'a [(u32, f32)]>) -> Skin {
        let mut s = Skin { offsets: vec![0], ..Skin::default() };
        for pairs in per_vertex {
            for &(b, w) in pairs {
                s.bones.push(b);
                s.weights.push(w);
            }
            s.offsets.push(s.bones.len() as u32);
        }
        s
    }

    /// Whether the offsets fit `vertex_count` vertices and the pairs.
    pub fn fits(&self, vertex_count: usize) -> bool {
        let n = self.bones.len();
        self.offsets.len() == vertex_count.saturating_add(1)
            && self.offsets.first() == Some(&0)
            && self.offsets.last().is_some_and(|&l| l as usize == n)
            && self.offsets.is_sorted()
            && self.weights.len() == n
    }
}

/// Keyforms added on top of an object's normal blend instead of multiplied
/// into it (Cubism 5.0). What lands on the object is `weight * (key form -
/// base form)`, the base form being its blend at every parameter's default.
/// The parameter's base key, 0.0, is implied and holds no keyform.
///
/// Every object kind uses this one type; each channel holds one block per
/// key, in key order, and an empty channel is not shaped (it stays as the
/// base). Which channels an object has follows its kind: meshes positions,
/// opacity and colour; warps their grid as positions, opacity and colour;
/// rotations angle, origin, scale, opacity and colour; parts draw order and
/// offscreen opacity; glue intensity.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BlendShape {
    /// Index into `Model::parameters`; that parameter has `blend_shape` set.
    pub parameter: u32,
    /// The keys that hold a keyform: strictly increasing, never 0.0.
    pub keys: Vec<f32>,
    /// Points: a mesh's `vertex_count * 2`, or a warp's grid, per key.
    #[serde(with = "f32_bin")]
    pub positions: Vec<f32>,
    /// Limit settings for the shape's weight (Cubism 4.2): its weight is
    /// multiplied by the smallest of these limits at the current values.
    #[serde(default)]
    pub limits: Vec<WeightLimit>,
    /// One per key: opacity (meshes, deformers; a part's offscreen layer).
    #[serde(default, with = "f32_bin")]
    pub opacities: Vec<f32>,
    /// Three per key: multiply and screen colour.
    #[serde(default, with = "f32_bin")]
    pub multiply: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub screen: Vec<f32>,
    /// One per key, rotation deformers.
    #[serde(default, with = "f32_bin")]
    pub angles: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub origins_x: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub origins_y: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub scales: Vec<f32>,
    /// One per key: a part's draw order, a glue's intensity.
    #[serde(default, with = "f32_bin")]
    pub draw_orders: Vec<f32>,
    #[serde(default, with = "f32_bin")]
    pub intensities: Vec<f32>,
}

/// One limit on a blend shape's weight: a line graph over another
/// parameter's value. Past the ends the graph holds the end's weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightLimit {
    /// Index into `Model::parameters`: the parameter the graph reads.
    pub parameter: u32,
    /// The graph's parameter values, strictly increasing (2 to 5 of them).
    pub keys: Vec<f32>,
    /// The limit at each key, 0.0 to 1.0.
    pub weights: Vec<f32>,
}

/// Stitches two meshes' edges together: paired vertices pull toward each
/// other by a parameter-bound intensity. Pairs alternate: entry 2i is a
/// vertex of mesh `a`, entry 2i+1 a vertex of mesh `b`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Glue {
    pub id: String,
    pub art_mesh_a: u32,
    pub art_mesh_b: u32,
    pub binding: Binding,
    /// Per keyform.
    pub intensities: Vec<f32>,
    /// Per pair entry (even = mesh a, odd = mesh b).
    #[serde(with = "f32_bin")]
    pub weights: Vec<f32>,
    /// Vertex index in the owning mesh, parallel to `weights`.
    #[serde(with = "u16_bin")]
    pub indices: Vec<u16>,
    /// Blend shapes on its intensity (Cubism 5.0).
    #[serde(default)]
    pub blend_shapes: Vec<BlendShape>,
}

/// One entry in a draw-order group: an art mesh, or a part whose own group
/// nests inside at this position.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawItem {
    pub part: bool,
    pub object: u32,
    pub child_group: Option<u32>,
}

/// The painting order tree. Items bucket-sort by their object's blended draw
/// order; a part item reserves a slot range for its child group.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawGroup {
    /// Objects in this group and every nested one.
    pub total: u32,
    pub min_order: i32,
    pub max_order: i32,
    pub items: Vec<DrawItem>,
}

/// A named set of masks any number of meshes can clip by together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipGroup {
    pub name: String,
    /// Art mesh indices.
    pub masks: Vec<u32>,
}

/// A whole puppet.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Model {
    pub canvas: Canvas,
    pub parameters: Vec<Parameter>,
    pub parts: Vec<Part>,
    pub deformers: Vec<Deformer>,
    pub art_meshes: Vec<ArtMesh>,
    pub glues: Vec<Glue>,
    pub draw_groups: Vec<DrawGroup>,
    #[serde(default)]
    pub clip_groups: Vec<ClipGroup>,
    /// Pendulum physics, when the model has any. Older .aom files simply
    /// have none.
    #[serde(default)]
    pub physics: Option<PhysicsRig>,
    #[serde(default)]
    pub art_paths: Vec<ArtPath>,
    #[serde(default)]
    pub art_path_colors: Vec<[u8; 4]>,
    #[serde(default)]
    pub art_path_page: Option<u32>,
    /// What Revert to Original puts objects back to (Cubism 5.2), at most
    /// one per art mesh or deformer.
    #[serde(default)]
    pub original_shapes: Vec<OriginalShape>,
    /// Bone chains that reach for a target, solved each frame.
    #[serde(default)]
    pub ik: Vec<IkConstraint>,
    /// Alternative bone sets switched by a parameter (vitruvian bones).
    #[serde(default)]
    pub bone_switches: Vec<BoneSwitch>,
    /// Mutually exclusive part groups (`pose3.json`), when the model has any.
    #[serde(default)]
    pub pose: Option<PoseRig>,
}

/// Several sets of bones standing in for one another (a straight arm and a
/// bent one), one of them active at a time: the set whose number is the
/// switch parameter's value, rounded (stepped, no blend between sets).
///
/// Sets correspond bone for bone, in list order. A mesh weighted to the
/// k-th bone of any set follows the k-th bone of the active set, from the
/// pose it was bound in, so the same art takes each set's pose. A bone
/// with no counterpart in the active set keeps its own. Bones of inactive
/// sets are hidden on the canvas; what hangs from them without weights
/// still follows them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoneSwitch {
    pub id: String,
    /// Index into `Model::parameters`.
    pub parameter: u32,
    pub sets: Vec<BoneSet>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoneSet {
    pub name: String,
    /// Deformer indices, in the order they correspond across sets.
    pub bones: Vec<u32>,
}

impl BoneSwitch {
    /// The set a parameter value picks.
    pub fn active(&self, value: f32) -> usize {
        let last = self.sets.len().saturating_sub(1);
        if !value.is_finite() || value <= 0.0 {
            return 0;
        }
        (value.round() as usize).min(last)
    }
}

/// Turns a chain of bones toward a target bone's joint. One bone aims its
/// y axis at the target; two (a bone and its child) bend so the child's
/// tip, `length` along its y axis, reaches it, or point straight at it
/// when it is out of reach. Three or more, each the child of the one
/// before, are bent from their keyed pose by cyclic coordinate descent
/// until the last one's tip reaches it. Solved after the chain's own
/// keyforms, before anything under it, so everything under it follows.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IkConstraint {
    pub id: String,
    /// Deformer indices: the chain's root first, each the child of the one
    /// before.
    pub bones: Vec<u32>,
    /// A bone before the chain in deformer order, so it is placed first.
    pub target: u32,
    pub binding: Binding,
    /// Per keyform: how far to go from the keyed pose to the solved one,
    /// 0 to 1.
    pub mix: Vec<f32>,
    /// Per keyform: the elbow of a two-bone chain bends counterclockwise.
    pub bend_positive: Vec<bool>,
    /// How far short of full reach (model units) a chain of two bones or
    /// more starts easing in, so the elbow does not snap straight. 0: none.
    pub softness: f32,
    /// Past full reach the chain's root bone stretches along its length so
    /// the tip still lands on the target (a straight chain stretches as one).
    pub stretch: bool,
    /// A single bone shrinks along its length when the target is nearer
    /// than its tip.
    pub compress: bool,
}

/// How an original shape was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OriginalHow {
    /// When the deformer was made.
    #[default]
    Created,
    /// When a key was added to it.
    KeyAdded,
    /// By Update Original Shape.
    Manual,
}

/// An object's shape on the canvas as it was drawn when taken: a mesh's
/// vertices, a warp's grid, or a rotation's origin x, origin y, angle and
/// scale. Kept by id, like [`ArtPath`]; one whose point count no longer
/// matches its object is ignored.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OriginalShape {
    /// The art mesh's or deformer's id.
    pub id: String,
    /// A deformer's (ids of meshes and deformers may be the same).
    pub deformer: bool,
    #[serde(with = "f32_bin")]
    pub points: Vec<f32>,
    pub how: OriginalHow,
    /// Seconds since 1970.
    pub time: u64,
    /// Taken again each time a key is added (deformers only).
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtPath {
    pub mesh: String,
    pub anchors: Vec<[f32; 6]>,
    pub closed: bool,
    pub width: f32,
    pub feather: f32,
    pub stroke: bool,
    pub fill: bool,
    pub stroke_color: [u8; 4],
    pub fill_color: [u8; 4],
    pub step: f32,
    pub mask_only: bool,
}

impl Default for ArtPath {
    fn default() -> Self {
        Self {
            mesh: String::new(),
            anchors: Vec::new(),
            closed: false,
            width: 6.0,
            feather: 1.5,
            stroke: true,
            fill: false,
            stroke_color: [40, 30, 40, 255],
            fill_color: [255, 255, 255, 255],
            step: 6.0,
            mask_only: false,
        }
    }
}

impl Model {
    fn default_canvas() -> Canvas {
        Canvas { pixels_per_unit: 1.0, ..Canvas::default() }
    }

    pub fn new() -> Self {
        Self { canvas: Self::default_canvas(), ..Self::default() }
    }
}

/// What a physics input reads from its source parameter, or what an output
/// writes to its destination: a horizontal pull, a vertical pull, or a tilt.
/// From the published physics3.json spec (CubismSpecs repo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PhysicsIo {
    #[default]
    X,
    Y,
    Angle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsInput {
    /// Source parameter id; resolved to an index when the puppet loads.
    pub param: String,
    /// Influence in percent, 0 to 100.
    pub weight: f32,
    pub kind: PhysicsIo,
    pub reflect: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsOutput {
    /// Destination parameter id.
    pub param: String,
    /// Which pendulum node's swing drives this output (0-based).
    pub vertex: u32,
    pub scale: f32,
    /// Influence in percent, 0 to 100.
    pub weight: f32,
    pub kind: PhysicsIo,
    pub reflect: bool,
}

/// One pendulum node. The first node is the anchor the inputs move; each
/// one after hangs off the previous at its rest offset's length.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsNode {
    pub x: f32,
    pub y: f32,
    /// Ease of swinging, usually 0.7 to 0.99.
    pub mobility: f32,
    /// Reaction time: 1 is neutral, above 1 reacts quicker.
    pub delay: f32,
    /// Scales the force the node feels.
    pub acceleration: f32,
    pub radius: f32,
}

/// Normalization for one input channel: source values map into this range
/// around the default.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PhysicsRange {
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsGroup {
    pub id: String,
    pub name: String,
    pub inputs: Vec<PhysicsInput>,
    pub outputs: Vec<PhysicsOutput>,
    pub nodes: Vec<PhysicsNode>,
    pub norm_position: PhysicsRange,
    pub norm_angle: PhysicsRange,
}

/// The whole pendulum rig, physics3.json's shape carried natively.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhysicsRig {
    /// Simulation rate; 0 means step at the render rate.
    pub fps: f32,
    pub gravity_x: f32,
    pub gravity_y: f32,
    pub wind_x: f32,
    pub wind_y: f32,
    pub groups: Vec<PhysicsGroup>,
}

/// One part entry in a pose group, with linked parts that mirror its opacity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PosePart {
    pub id: String,
    #[serde(default)]
    pub link: Vec<String>,
}

/// A set of mutually exclusive parts (e.g. alternate arm poses): at most one
/// stays fully visible, the others fade out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PoseGroup {
    pub parts: Vec<PosePart>,
}

/// Mutually exclusive part switching (`pose3.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PoseRig {
    pub fade_in_time: f32,
    pub groups: Vec<PoseGroup>,
}
