// .paramctrl3.json: one scene track's parameter controllers, to move them
// between projects. Our own layout in the style of the other *3.json
// files: a version, a little meta, then one object per controller and the
// calculation units. Weight keys stay with the scene and are not written.

use ayatsuri_format::paramctrl::{CalcUnit, CtrlPoint, ParamController};
use serde::{Deserialize, Serialize};

use crate::ImportError;

const VERSION: u32 = 3;

#[derive(Serialize, Deserialize)]
struct File {
    #[serde(rename = "Version", default)]
    version: u32,
    #[serde(rename = "Meta", default)]
    meta: Meta,
    #[serde(rename = "Controllers", default)]
    controllers: Vec<Controller>,
    #[serde(rename = "CalculationUnits", default)]
    units: Vec<Unit>,
}

#[derive(Serialize, Deserialize, Default)]
struct Meta {
    #[serde(rename = "ControllerCount", default)]
    controller_count: usize,
}

#[derive(Serialize, Deserialize)]
struct Controller {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    /// "#RRGGBB".
    #[serde(rename = "Color", default)]
    color: String,
    #[serde(rename = "Locked", default)]
    locked: bool,
    #[serde(rename = "Start", default)]
    start: Point,
    #[serde(rename = "End", default, skip_serializing_if = "Option::is_none")]
    end: Option<Point>,
    #[serde(rename = "Target", default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(rename = "Parameters", default)]
    parameters: Vec<String>,
    #[serde(rename = "AutomaticGrouping", default = "yes")]
    auto_unit: bool,
    #[serde(rename = "ExtendDirection", default = "yes")]
    extend: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Default)]
struct Point {
    #[serde(rename = "ArtMesh", default)]
    mesh: String,
    #[serde(rename = "Vertices", default)]
    vertices: [u32; 3],
    #[serde(rename = "Weights", default)]
    weights: [f32; 3],
    #[serde(rename = "Uv", default)]
    uv: [f32; 2],
}

#[derive(Serialize, Deserialize)]
struct Unit {
    #[serde(rename = "Controllers", default)]
    controllers: Vec<String>,
    #[serde(rename = "Valid", default = "yes")]
    valid: bool,
}

fn point_out(p: &CtrlPoint) -> Point {
    Point { mesh: p.mesh.clone(), vertices: p.vertices, weights: p.weights, uv: p.uv }
}

fn point_in(p: Point) -> CtrlPoint {
    let finite = |w: [f32; 3]| if w.iter().all(|x| x.is_finite()) { w } else { [1.0, 0.0, 0.0] };
    CtrlPoint { mesh: p.mesh, vertices: p.vertices, weights: finite(p.weights), uv: p.uv }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn unhex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Write a track's controllers and units as .paramctrl3.json.
pub fn to_paramctrl3(ctrls: &[ParamController], units: &[CalcUnit]) -> Vec<u8> {
    let file = File {
        version: VERSION,
        meta: Meta { controller_count: ctrls.len() },
        controllers: ctrls
            .iter()
            .map(|c| Controller {
                id: c.id.clone(),
                name: c.name.clone(),
                color: hex(c.color),
                locked: c.locked,
                start: point_out(&c.start),
                end: c.end.as_ref().map(point_out),
                target: c.target.clone(),
                parameters: c.params.clone(),
                auto_unit: c.auto_unit,
                extend: c.extend,
            })
            .collect(),
        units: units
            .iter()
            .map(|u| Unit { controllers: u.controllers.clone(), valid: u.valid })
            .collect(),
    };
    let v = serde_json::to_value(&file).unwrap_or_default();
    crate::cubism_json(&v)
}

/// Read a .paramctrl3.json: its controllers and calculation units.
pub fn from_paramctrl3(bytes: &[u8]) -> Result<(Vec<ParamController>, Vec<CalcUnit>), ImportError> {
    let bad = |e: String| ImportError::Controllers(e);
    let text = core::str::from_utf8(bytes).map_err(|e| bad(e.to_string()))?;
    let text = text.trim_start_matches('\u{feff}');
    let file: File = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
    if file.version > VERSION {
        log::warn!("paramctrl3.json version {} is newer than this reader", file.version);
    }
    let ctrls = file
        .controllers
        .into_iter()
        .filter(|c| !c.id.is_empty() && !c.start.mesh.is_empty())
        .map(|c| ParamController {
            color: unhex(&c.color).unwrap_or(ParamController::default().color),
            id: c.id,
            name: c.name,
            locked: c.locked,
            start: point_in(c.start),
            end: c.end.map(point_in),
            target: c.target,
            params: c.parameters,
            auto_unit: c.auto_unit,
            extend: c.extend,
        })
        .collect();
    let units = file
        .units
        .into_iter()
        .map(|u| CalcUnit { controllers: u.controllers, valid: u.valid })
        .collect();
    Ok((ctrls, units))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(mesh: &str) -> CtrlPoint {
        CtrlPoint {
            mesh: mesh.into(),
            vertices: [3, 1, 4],
            weights: [0.25, 0.5, 0.25],
            uv: [0.125, 0.75],
        }
    }

    #[test]
    fn controllers_come_back_as_they_went() {
        let ctrls = vec![
            ParamController {
                id: "ParamController0".into(),
                name: "Eye L".into(),
                color: [0x12, 0xab, 0xef],
                locked: true,
                start: pt("ArtMesh3"),
                end: Some(pt("ArtMesh4")),
                target: Some("ParamController1".into()),
                params: vec!["ParamEyeBallX".into(), "ParamEyeBallY".into()],
                auto_unit: false,
                extend: false,
            },
            ParamController {
                id: "ParamController1".into(),
                name: "Look".into(),
                start: pt("ArtMesh9"),
                params: vec!["ParamAngleX".into()],
                ..ParamController::default()
            },
        ];
        let units = vec![
            CalcUnit { controllers: vec!["ParamController1".into()], valid: false },
            CalcUnit { controllers: vec!["ParamController0".into()], valid: true },
        ];
        let bytes = to_paramctrl3(&ctrls, &units);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"Version\": 3"), "{text}");
        assert!(text.contains("#12ABEF"));
        let (back, back_units) = from_paramctrl3(&bytes).unwrap();
        assert_eq!(back, ctrls);
        assert_eq!(back_units, units);
    }

    #[test]
    fn a_broken_file_is_an_error_and_odd_entries_are_skipped() {
        assert!(from_paramctrl3(b"{ nope").is_err());
        let (c, u) = from_paramctrl3(
            br#"{"Version":3,"Controllers":[{"Id":"","Start":{"ArtMesh":"A"}},{"Id":"x","Start":{"ArtMesh":"A"},"Color":"bad"}]}"#,
        )
        .unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].color, ParamController::default().color);
        assert!(c[0].auto_unit && c[0].extend);
        assert!(u.is_empty());
    }
}
