//! Parameter controllers: handles pinned to an art mesh in a scene that
//! move many parameters together. Dragging one solves its parameters so
//! the pinned point follows the cursor and keys them at the playhead; given
//! a target controller it follows that one every frame instead, without
//! keys. Controllers belong to a scene and are never exported to a motion.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::payload::{Curve, CurveTarget};

/// One controller: a single point, or with `end` a direction controller
/// (start to end) that follows and is dragged by its angle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParamController {
    /// Unique within its scene; targets and the weight curve name it.
    pub id: String,
    pub name: String,
    /// 0xRRGGBB as three bytes.
    pub color: [u8; 3],
    /// Locked controllers draw gray and cannot be picked or moved.
    pub locked: bool,
    pub start: CtrlPoint,
    /// A direction controller's end point; None for a single point.
    pub end: Option<CtrlPoint>,
    /// The controller this one follows, by id.
    pub target: Option<String>,
    /// The parameters it moves, by id.
    pub params: Vec<String>,
    /// Joins the calculation unit of controllers sharing a parameter; off,
    /// it is solved alone.
    pub auto_unit: bool,
    /// Follows a direction target along its whole line (or turns until its
    /// own line meets a point target) instead of keeping to the segment.
    pub extend: bool,
}

impl Default for ParamController {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            color: [0xe0, 0x40, 0x40],
            locked: false,
            start: CtrlPoint::default(),
            end: None,
            target: None,
            params: Vec::new(),
            auto_unit: true,
            extend: true,
        }
    }
}

impl ParamController {
    pub fn is_direction(&self) -> bool {
        self.end.is_some()
    }

    /// The points it sits on: the start, then the end of a direction one.
    pub fn points(&self) -> impl Iterator<Item = &CtrlPoint> {
        core::iter::once(&self.start).chain(self.end.as_ref())
    }
}

/// Where a controller point sits: on a triangle of an art mesh, by weights
/// over its three vertices, so it rides along however the mesh deforms.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CtrlPoint {
    /// The art mesh, by id.
    pub mesh: String,
    pub vertices: [u32; 3],
    pub weights: [f32; 3],
    /// The point in texture space: the mesh's art does not move when the
    /// mesh is edited or re-imported, so a point whose vertices are gone is
    /// put back on whichever triangle now covers this spot.
    pub uv: [f32; 2],
}

/// One calculation unit's place in the scene's order: controllers solved
/// together, whether it runs at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcUnit {
    /// Its controllers, by id.
    pub controllers: Vec<String>,
    pub valid: bool,
}

impl Default for CalcUnit {
    fn default() -> Self {
        Self { controllers: Vec::new(), valid: true }
    }
}

/// The weight curve's id prefix: a scene keeps each controller's Weight
/// (0 to 100) as a Model curve of this id so the Timeline edits it like
/// any other row; motion exports leave these curves out.
pub const WEIGHT_PREFIX: &str = "ParamControllerWeight:";

/// A controller's weight when its scene has no key for it.
pub const DEFAULT_WEIGHT: f32 = 100.0;

pub fn weight_curve_id(controller: &str) -> String {
    format!("{WEIGHT_PREFIX}{controller}")
}

/// The controller a weight curve belongs to, if it is one.
pub fn weight_curve_of(c: &Curve) -> Option<&str> {
    match c.target {
        CurveTarget::Model => c.id.strip_prefix(WEIGHT_PREFIX),
        _ => None,
    }
}

pub fn is_weight_curve(c: &Curve) -> bool {
    weight_curve_of(c).is_some()
}

/// A controller id not yet used in `taken`.
pub fn free_id(taken: &[ParamController]) -> String {
    let mut n = 0usize;
    loop {
        let id = format!("ParamController{n}");
        if !taken.iter().any(|c| c.id == id) {
            return id;
        }
        n += 1;
    }
}
