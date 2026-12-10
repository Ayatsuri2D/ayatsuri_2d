// .paramctrl3.json: one scene track's parameter controllers, in the layout
// the Cubism Editor writes, so files go both ways. Points are canvas pixels
// on a named art mesh with the model at its default values; we pin them
// back onto a triangle of that mesh on the way in. Lock, target, automatic
// grouping, extend and the calculation units are extra keys of ours; a
// file without them gets the defaults. Weight keys stay with the scene.

use ayatsuri_core::Puppet;
use ayatsuri_core::paramctrl as pcc;
use ayatsuri_format::Model;
use ayatsuri_format::paramctrl::{CalcUnit, CtrlPoint, ParamController};
use serde::{Deserialize, Serialize};

use crate::ImportError;

const VERSION: u32 = 3;

#[derive(Serialize, Deserialize)]
struct File {
    #[serde(rename = "Version", default)]
    version: u32,
    #[serde(rename = "ParamCtrlPoints", default)]
    points: Points,
    #[serde(rename = "ParamCtrls", default)]
    ctrls: Ctrls,
    #[serde(rename = "CalculationUnits", default, skip_serializing_if = "Vec::is_empty")]
    units: Vec<Unit>,
}

#[derive(Serialize, Deserialize, Default)]
struct Points {
    #[serde(rename = "Drawables", default)]
    drawables: Vec<Point>,
}

#[derive(Serialize, Deserialize, Default)]
struct Point {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    /// The art mesh, by id.
    #[serde(rename = "ObjectId", default)]
    object: String,
    #[serde(rename = "Point", default)]
    at: Xy,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy)]
struct Xy {
    #[serde(rename = "X", default)]
    x: f32,
    #[serde(rename = "Y", default)]
    y: f32,
}

#[derive(Serialize, Deserialize, Default)]
struct Ctrls {
    #[serde(rename = "Single", default)]
    single: Vec<Ctrl>,
    #[serde(rename = "Line", default)]
    line: Vec<Ctrl>,
}

#[derive(Serialize, Deserialize, Default)]
struct Ctrl {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    /// "RRGGBBAA".
    #[serde(rename = "Color", default)]
    color: String,
    #[serde(rename = "PointId", default, skip_serializing_if = "String::is_empty")]
    point: String,
    #[serde(rename = "StartId", default, skip_serializing_if = "String::is_empty")]
    start: String,
    #[serde(rename = "EndId", default, skip_serializing_if = "String::is_empty")]
    end: String,
    #[serde(rename = "ParameterIds", default)]
    parameters: Vec<String>,
    #[serde(rename = "Locked", default, skip_serializing_if = "is_false")]
    locked: bool,
    #[serde(rename = "Target", default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(rename = "AutomaticGrouping", default, skip_serializing_if = "Option::is_none")]
    auto_unit: Option<bool>,
    #[serde(rename = "ExtendDirection", default, skip_serializing_if = "Option::is_none")]
    extend: Option<bool>,
}

fn is_false(b: &bool) -> bool {
    !b
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct Unit {
    #[serde(rename = "Controllers", default)]
    controllers: Vec<String>,
    #[serde(rename = "Valid", default = "yes")]
    valid: bool,
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}FF", c[0], c[1], c[2])
}

/// "RRGGBBAA" or "RRGGBB", with or without a leading '#'; alpha is dropped.
fn unhex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if !(s.len() == 6 || s.len() == 8) || !s.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The model at its default values: where Cubism measures controller points.
fn rest(model: &Model) -> Puppet {
    let mut p = Puppet::new(model.clone());
    p.update();
    p
}

fn to_canvas(model: &Model, at: pcc::P2) -> Xy {
    let c = &model.canvas;
    let round = |v: f32| (v * 1000.0).round() / 1000.0;
    Xy {
        x: round(c.origin_x + at[0] * c.pixels_per_unit),
        y: round(c.origin_y + at[1] * c.pixels_per_unit),
    }
}

fn from_canvas(model: &Model, xy: Xy) -> pcc::P2 {
    let c = &model.canvas;
    let ppu = if c.pixels_per_unit.abs() > 1e-6 { c.pixels_per_unit } else { 1.0 };
    [(xy.x - c.origin_x) / ppu, (xy.y - c.origin_y) / ppu]
}

/// Write a track's controllers and units as .paramctrl3.json. A controller
/// whose mesh is gone has no spot to write and is left out.
pub fn to_paramctrl3(ctrls: &[ParamController], units: &[CalcUnit], model: &Model) -> Vec<u8> {
    let p = rest(model);
    let mut file = File {
        version: VERSION,
        points: Points::default(),
        ctrls: Ctrls::default(),
        units: units
            .iter()
            .map(|u| Unit { controllers: u.controllers.clone(), valid: u.valid })
            .collect(),
    };
    let mut skipped = 0;
    for c in ctrls {
        let spots: Option<Vec<Xy>> = c
            .points()
            .map(|pt| {
                let a = pcc::resolve(model, pt)?;
                Some(to_canvas(model, pcc::position(&p, &a)?))
            })
            .collect();
        let Some(spots) = spots else {
            skipped += 1;
            continue;
        };
        let mut ids = Vec::new();
        for (pt, at) in c.points().zip(spots) {
            let id = format!("ControlPoint_{}", file.points.drawables.len());
            file.points.drawables.push(Point {
                id: id.clone(),
                name: c.name.clone(),
                object: pt.mesh.clone(),
                at,
            });
            ids.push(id);
        }
        let mut out = Ctrl {
            id: c.id.clone(),
            name: c.name.clone(),
            color: hex(c.color),
            parameters: c.params.clone(),
            locked: c.locked,
            target: c.target.clone(),
            auto_unit: Some(c.auto_unit),
            extend: Some(c.extend),
            ..Ctrl::default()
        };
        match ids.as_slice() {
            [start, end] => {
                out.start = start.clone();
                out.end = end.clone();
                file.ctrls.line.push(out);
            }
            [point] => {
                out.point = point.clone();
                file.ctrls.single.push(out);
            }
            _ => {}
        }
    }
    if skipped > 0 {
        log::warn!("{skipped} controller(s) sit on a missing mesh and were not exported");
    }
    let v = serde_json::to_value(&file).unwrap_or_default();
    crate::cubism_json(&v)
}

/// Read a .paramctrl3.json against the scene's model: its controllers,
/// pinned onto the model's meshes, and calculation units.
pub fn from_paramctrl3(
    bytes: &[u8],
    model: &Model,
) -> Result<(Vec<ParamController>, Vec<CalcUnit>), ImportError> {
    let bad = |e: String| ImportError::Controllers(e);
    let text = core::str::from_utf8(bytes).map_err(|e| bad(e.to_string()))?;
    let text = text.trim_start_matches('\u{feff}');
    let file: File = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
    if file.version > VERSION {
        log::warn!("paramctrl3.json version {} is newer than this reader", file.version);
    }
    let p = rest(model);
    let place = |id: &str| -> Option<CtrlPoint> {
        let d = file.points.drawables.iter().find(|d| d.id == id && !d.object.is_empty())?;
        let at = from_canvas(model, d.at);
        let pinned = model
            .art_meshes
            .iter()
            .position(|m| m.id == d.object)
            .and_then(|mi| pcc::attach_at(&p, mi, at));
        // a mesh this model lacks keeps its id, so the controller shows grayed
        Some(pinned.unwrap_or_else(|| CtrlPoint { mesh: d.object.clone(), ..CtrlPoint::default() }))
    };
    let build = |c: Ctrl, start: CtrlPoint, end: Option<CtrlPoint>| ParamController {
        color: unhex(&c.color).unwrap_or(ParamController::default().color),
        id: c.id,
        name: c.name,
        locked: c.locked,
        start,
        end,
        target: c.target,
        params: c.parameters,
        auto_unit: c.auto_unit.unwrap_or(true),
        extend: c.extend.unwrap_or(true),
    };
    let mut out = Vec::new();
    for c in file.ctrls.single {
        if c.id.is_empty() {
            continue;
        }
        if let Some(pt) = place(&c.point) {
            out.push(build(c, pt, None));
        }
    }
    for c in file.ctrls.line {
        if c.id.is_empty() {
            continue;
        }
        if let (Some(s), Some(e)) = (place(&c.start), place(&c.end)) {
            out.push(build(c, s, Some(e)));
        }
    }
    let units = file
        .units
        .into_iter()
        .map(|u| CalcUnit { controllers: u.controllers, valid: u.valid })
        .collect();
    Ok((out, units))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding, Canvas};

    /// One square mesh, 2 units wide at the origin, 100 px per unit, the
    /// canvas origin at (500, 400).
    fn model() -> Model {
        let mesh = ArtMesh {
            id: "ArtMesh7".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 4,
            uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
            indices: vec![0, 1, 2, 0, 2, 3],
            masks: vec![],
            binding: Binding { curves: Vec::new(), axes: Vec::new() },
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0],
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        };
        Model {
            canvas: Canvas {
                pixels_per_unit: 100.0,
                origin_x: 500.0,
                origin_y: 400.0,
                width: 1000.0,
                height: 800.0,
            },
            art_meshes: vec![mesh],
            ..Model::default()
        }
    }

    const CUBISM: &str = r#"{
	"Version": 3,
	"ParamCtrlPoints": {
		"Drawables": [
			{ "Id": "ControlPoint_0", "Name": "A", "ObjectId": "ArtMesh7", "Point": { "X": 550.0, "Y": 425.0 } },
			{ "Id": "ControlPoint_1", "Name": "B", "ObjectId": "ArtMesh7", "Point": { "X": 450.0, "Y": 350.0 } },
			{ "Id": "ControlPoint_2", "Name": "B", "ObjectId": "ArtMesh99", "Point": { "X": 1.0, "Y": 2.0 } }
		]
	},
	"ParamCtrls": {
		"Single": [
			{ "Id": "Control_0", "Name": "A", "Color": "00FF00FF", "PointId": "ControlPoint_0", "ParameterIds": ["Param"] }
		],
		"Line": [
			{ "Id": "Control_1", "Name": "B", "Color": "FF0000FF", "StartId": "ControlPoint_1", "EndId": "ControlPoint_2", "ParameterIds": ["Param3", "Param2"] }
		]
	}
}"#;

    fn spot(m: &Model, pt: &CtrlPoint) -> pcc::P2 {
        let p = rest(m);
        pcc::position(&p, &pcc::resolve(m, pt).unwrap()).unwrap()
    }

    #[test]
    fn a_cubism_file_lands_on_its_meshes() {
        let m = model();
        let (c, u) = from_paramctrl3(CUBISM.as_bytes(), &m).unwrap();
        assert_eq!(c.len(), 2);
        assert!(u.is_empty());
        assert_eq!(c[0].id, "Control_0");
        assert_eq!(c[0].color, [0, 255, 0]);
        assert_eq!(c[0].params, ["Param"]);
        assert!(c[0].end.is_none() && c[0].auto_unit && c[0].extend && !c[0].locked);
        let a = spot(&m, &c[0].start);
        assert!((a[0] - 0.5).abs() < 1e-4 && (a[1] - 0.25).abs() < 1e-4, "{a:?}");
        // the end's mesh is missing: kept by id, so it shows grayed
        let end = c[1].end.as_ref().unwrap();
        assert_eq!(end.mesh, "ArtMesh99");
        assert!(!pcc::resolves(&m, &c[1]));
        assert_eq!(c[1].color, [255, 0, 0]);
    }

    #[test]
    fn controllers_come_back_as_they_went() {
        let m = model();
        let (mut ctrls, _) = from_paramctrl3(CUBISM.as_bytes(), &m).unwrap();
        ctrls.truncate(1);
        let mut two = ctrls[0].clone();
        two.id = "Control_9".into();
        two.end = Some(ctrls[0].start.clone());
        two.target = Some("Control_0".into());
        two.locked = true;
        two.auto_unit = false;
        two.extend = false;
        ctrls.push(two);
        let units = vec![CalcUnit { controllers: vec!["Control_9".into()], valid: false }];
        let bytes = to_paramctrl3(&ctrls, &units, &m);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"ObjectId\": \"ArtMesh7\""), "{text}");
        assert!(text.contains("00FF00FF"));
        assert!(text.contains("\"X\": 550"));
        let (back, back_units) = from_paramctrl3(&bytes, &m).unwrap();
        assert_eq!(back_units, units);
        assert_eq!(back.len(), 2);
        let b = &back[1];
        assert_eq!(b.target.as_deref(), Some("Control_0"));
        assert!(b.locked && !b.auto_unit && !b.extend && b.end.is_some());
        let (x, y) = (spot(&m, &ctrls[0].start), spot(&m, &back[0].start));
        assert!((x[0] - y[0]).abs() < 1e-4 && (x[1] - y[1]).abs() < 1e-4);
    }

    #[test]
    fn a_broken_file_is_an_error_and_odd_entries_are_skipped() {
        let m = model();
        assert!(from_paramctrl3(b"{ nope", &m).is_err());
        let (c, _) = from_paramctrl3(
            br#"{"Version":3,"ParamCtrlPoints":{"Drawables":[{"Id":"p","ObjectId":"ArtMesh7"}]},
                "ParamCtrls":{"Single":[{"Id":"","PointId":"p"},{"Id":"x","PointId":"nowhere"},
                {"Id":"y","PointId":"p","Color":"bad"}]}}"#,
            &m,
        )
        .unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].color, ParamController::default().color);
    }
}
