#![forbid(unsafe_code)]

extern crate alloc;

pub mod buffer;
pub mod container;
pub mod error;
pub mod model;
pub mod paramctrl;
pub mod payload;
pub mod read;
pub mod writer;

pub use model::Model;
pub use paramctrl::{CalcUnit, CtrlPoint, ParamController};
pub use payload::{
    Animation, AomPayload, Composition, CubismKeep, Curve, CurveTarget, DisplayInfo, Event,
    Expression, ExpressionBlend, ExpressionParam, GuideImage, GuideLine, Interp, Key, Layer,
    LayerSource, Meta, Playlist, PlaylistGroup, PlaylistScene, SceneKind, Track,
};
pub use read::read;
pub use writer::write;

pub use container::{CONTAINER_VERSION, Flags, HEADER_LENGTH, Header, MAGIC, MAX_P_SIZE};
pub use error::Error;
