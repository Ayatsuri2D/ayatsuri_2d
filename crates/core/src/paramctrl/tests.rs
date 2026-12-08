use super::*;
use ayatsuri_format::Animation;
use ayatsuri_format::model::{ArtMesh, BindingAxis, Canvas, Parameter};

fn param(id: &str) -> Parameter {
    Parameter {
        id: id.into(),
        min: 0.0,
        max: 1.0,
        default: 0.0,
        repeat: false,
        decimals: 3,
        blend_shape: false,
    }
}

/// A triangle (0,0) (2,0) (0,2) keyed on two parameters: A moves it by
/// (1, 0.5), B by (-0.3, 1), so a point's place gives both values back.
fn mesh(id: &str, a: u32, b: u32, at: P2) -> ArtMesh {
    let base = [(0.0f32, 0.0f32), (2.0, 0.0), (0.0, 2.0)];
    let mut positions = Vec::new();
    for ib in 0..2 {
        for ia in 0..2 {
            for (x, y) in base {
                positions.push(at[0] + x + ia as f32 * 1.0 - ib as f32 * 0.3);
                positions.push(at[1] + y + ia as f32 * 0.5 + ib as f32 * 1.0);
            }
        }
    }
    ArtMesh {
        id: id.into(),
        parent_part: None,
        parent_deformer: None,
        visible: true,
        enabled: true,
        texture: 0,
        flags: 0,
        blend: Default::default(),
        vertex_count: 3,
        uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        indices: vec![0, 1, 2],
        masks: vec![],
        binding: ayatsuri_format::model::Binding {
            curves: Vec::new(),
            axes: vec![
                BindingAxis { parameter: a, keys: vec![0.0, 1.0] },
                BindingAxis { parameter: b, keys: vec![0.0, 1.0] },
            ],
        },
        opacities: vec![1.0; 4],
        draw_orders: vec![500.0; 4],
        positions,
        blend_shapes: Vec::new(),
        clip_group: None,
        clip_inherit: false,
        multiply: Vec::new(),
        screen: Vec::new(),
        skin: None,
    }
}

/// Mesh M on A and B, mesh T on C and D sitting further right.
fn model() -> Model {
    Model {
        canvas: Canvas { pixels_per_unit: 1.0, ..Canvas::default() },
        parameters: vec![param("A"), param("B"), param("C"), param("D")],
        art_meshes: vec![mesh("M", 0, 1, [0.0, 0.0]), mesh("T", 2, 3, [3.0, 0.0])],
        ..Model::default()
    }
}

fn centroid(mesh: &str) -> CtrlPoint {
    CtrlPoint {
        mesh: mesh.into(),
        vertices: [0, 1, 2],
        weights: [1.0 / 3.0; 3],
        uv: [1.0 / 3.0; 2],
    }
}

fn ctrl(id: &str, mesh: &str, params: &[&str]) -> ParamController {
    ParamController {
        id: id.into(),
        name: id.into(),
        start: centroid(mesh),
        params: params.iter().map(|p| p.to_string()).collect(),
        ..ParamController::default()
    }
}

/// Where the centroid of M is for parameter values a, b.
fn m_at(a: f32, b: f32) -> P2 {
    [2.0 / 3.0 + a - 0.3 * b, 2.0 / 3.0 + 0.5 * a + b]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn dragging_the_point_recovers_both_parameters() {
    let mut p = Puppet::new(model());
    let c = ctrl("c", "M", &["A", "B"]);
    let out = drag(&mut p, &c, Handle::Start, m_at(0.3, 0.7), 20);
    assert_eq!(out.len(), 2);
    assert!(close(p.value(0), 0.3), "A = {}", p.value(0));
    assert!(close(p.value(1), 0.7), "B = {}", p.value(1));
    // parameters not on the controller stay put
    assert_eq!(p.value(2), 0.0);
}

#[test]
fn a_drag_past_the_range_stops_at_the_limit() {
    let mut p = Puppet::new(model());
    let c = ctrl("c", "M", &["A", "B"]);
    drag(&mut p, &c, Handle::Start, m_at(3.0, 0.5), 30);
    assert!(close(p.value(0), 1.0), "A = {}", p.value(0));
    assert!((0.0..=1.0).contains(&p.value(1)));
}

#[test]
fn a_controller_only_moves_its_own_parameters() {
    let mut p = Puppet::new(model());
    let c = ctrl("c", "M", &["A"]);
    drag(&mut p, &c, Handle::Start, m_at(0.5, 0.5), 20);
    assert!(close(p.value(0), 0.5) || p.value(0) > 0.4);
    assert_eq!(p.value(1), 0.0);
}

#[test]
fn mesh_parameters_are_the_ones_that_key_it() {
    let m = model();
    assert_eq!(mesh_params(&m, 0), vec![0, 1]);
    assert_eq!(mesh_params(&m, 1), vec![2, 3]);
    assert_eq!(affected_meshes(&m, &[2]), vec![1]);
    assert_eq!(allowed_params(&m, &ctrl("c", "T", &[])), vec![2, 3]);
}

/// A scene of 1 s at 10 fps holding `ctrls`.
fn scene(ctrls: Vec<ParamController>) -> Animation {
    let mut a = Animation { name: "s".into(), fps: 10.0, duration: 1.0, ..Animation::default() };
    a.controllers = ctrls;
    a
}

#[test]
fn a_point_whose_vertices_went_is_pinned_again_by_its_art() {
    let mut m = model();
    let mut pt = centroid("M");
    pt.vertices = [0, 1, 7];
    assert!(resolve(&m, &pt).is_none());
    assert!(restore_point(&m, &mut pt));
    assert_eq!(pt.vertices, [0, 1, 2]);
    assert!((pt.weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    m.art_meshes.remove(0);
    let mut gone = centroid("M");
    assert!(!restore_point(&m, &mut gone));
}

#[test]
fn attaching_finds_the_triangle_under_the_point() {
    let p = {
        let mut p = Puppet::new(model());
        p.update();
        p
    };
    let pt = attach_at(&p, 0, [0.5, 0.5]).unwrap();
    assert_eq!(pt.vertices, [0, 1, 2]);
    let at = position(&p, &resolve(p.model(), &pt).unwrap()).unwrap();
    assert!(close(at[0], 0.5) && close(at[1], 0.5));
    // outside the mesh: the nearest point of it
    let pt = attach_at(&p, 0, [5.0, -1.0]).unwrap();
    let at = position(&p, &resolve(p.model(), &pt).unwrap()).unwrap();
    assert!(close(at[0], 2.0) && close(at[1], 0.0), "{at:?}");
}

#[test]
fn flip_split_and_join() {
    let mut d = ctrl("d", "M", &["A"]);
    d.end = Some(centroid("T"));
    flip(&mut d);
    assert_eq!(d.start.mesh, "T");
    assert_eq!(d.end.as_ref().map(|e| e.mesh.as_str()), Some("M"));
    let [a, b] = split(&d, ["x".into(), "y".into()]).unwrap();
    assert!(!a.is_direction() && !b.is_direction());
    assert_eq!((a.start.mesh.as_str(), b.start.mesh.as_str()), ("T", "M"));
    let j = join(&ctrl("p", "M", &["A"]), &ctrl("q", "T", &["C"])).unwrap();
    assert_eq!(j.end.as_ref().map(|e| e.mesh.as_str()), Some("T"));
    assert_eq!(j.params, vec!["A".to_string(), "C".to_string()]);
    assert!(join(&d, &a).is_none());
}

mod bake;
mod follow;
mod units;
