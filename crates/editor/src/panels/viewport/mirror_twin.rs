// Mirror Edit across objects. Editing a key of an object that sits on one
// side of the axis (a left eye's mesh or warp) moves its twin on the other
// side (the right eye's) the mirrored way, in the twin's key at the same
// parameter values, as one undo step. An object that spans the axis keeps
// mirroring onto itself (`point_edit::mirror_moves`).
//
// The twin is the object of the same kind and point count whose points sit
// closest to this one's reflected, and it must be keyed on the same
// parameters, so the key the move lands in is the matching one.

use super::*;
use ayatsuri_core::edit::Target;

/// The twin's moves, in its parent's space, ready for `apply`.
pub(super) struct Twin {
    target: Target,
    moves: Vec<(usize, f32, f32)>,
}

impl Twin {
    /// The object across the axis that takes the moves.
    pub(super) fn target(&self) -> Target {
        self.target
    }
}

/// Where the edit happens: Mirror Edit's axis and tolerance on screen,
/// screen pixels to model units, and model points to screen.
pub(super) struct View<F: Fn(f32, f32) -> Pos2> {
    pub axis: f32,
    pub tol: f32,
    pub k_unit: f32,
    pub to_screen: F,
}

/// An object's points on screen as drawn now; meshes and warps only.
fn screen_points<F: Fn(f32, f32) -> Pos2>(
    s: &Session,
    t: Target,
    v: &View<F>,
) -> Option<Vec<Pos2>> {
    let flat: Vec<f32> = match t {
        Target::ArtMesh(m) => s.puppet.mesh_geometry(m)?.positions.to_vec(),
        Target::Deformer(d) => s.puppet.warp_grid(d)?.0.to_vec(),
        Target::Part(_) => return None,
    };
    Some(flat.as_chunks::<2>().0.iter().map(|p| (v.to_screen)(p[0], p[1])).collect())
}

fn keyed_on(model: &Model, t: Target) -> Vec<u32> {
    let binding = match t {
        Target::ArtMesh(m) => model.art_meshes.get(m).map(|a| &a.binding),
        Target::Deformer(d) => model.deformers.get(d).map(|x| &x.binding),
        Target::Part(p) => model.parts.get(p).map(|x| &x.binding),
    };
    let mut on: Vec<u32> =
        binding.map(|b| b.axes.iter().map(|a| a.parameter).collect()).unwrap_or_default();
    on.sort_unstable();
    on
}

/// `edited`'s twin across the Mirror Edit axis, and per point of `edited`
/// the twin's point; none for an object that spans the axis.
pub(super) fn find<F: Fn(f32, f32) -> Pos2>(
    s: &Session,
    edited: Target,
    v: &View<F>,
) -> Option<(Target, Vec<usize>)> {
    let ax = v.axis;
    let pts = screen_points(s, edited, v)?;
    if point_edit::straddles(&pts, ax, v.tol) {
        return None;
    }
    let first = *pts.first()?;
    let (lo, hi) = pts.iter().fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let size = (hi - lo).max_elem();
    // hand-drawn sides are never exact mirrors: a tenth of the object's size
    let tol = (v.tol * 4.0).max(size * 0.1);
    let model = s.puppet.model();
    let candidates: Vec<Target> = match edited {
        Target::ArtMesh(m) => {
            let n = model.art_meshes.get(m)?.vertex_count;
            (0..model.art_meshes.len())
                .filter(|&j| j != m && model.art_meshes.get(j).is_some_and(|a| a.vertex_count == n))
                .map(Target::ArtMesh)
                .collect()
        }
        Target::Deformer(d) => {
            let dims = s.puppet.warp_grid(d).map(|(_, r, c)| (r, c))?;
            (0..model.deformers.len())
                .filter(|&j| j != d && s.puppet.warp_grid(j).map(|(_, r, c)| (r, c)) == Some(dims))
                .map(Target::Deformer)
                .collect()
        }
        Target::Part(_) => return None,
    };
    let (target, pairs, _) = candidates
        .into_iter()
        .filter_map(|t| {
            let other = screen_points(s, t, v)?;
            let (pairs, err) = point_edit::twin_pairs(&pts, &other, ax, tol)?;
            Some((t, pairs, err))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    if keyed_on(model, target) != keyed_on(model, edited) {
        log::warn!(
            "Mirror Edit: the object across the axis is keyed on other parameters, so it was left as it is"
        );
        return None;
    }
    Some((target, pairs))
}

/// Before `edited` takes `moved` (screen offsets per point): its twin
/// across the Mirror Edit axis and the twin's mirrored moves, if it has one.
pub(super) fn twin_moves<F: Fn(f32, f32) -> Pos2>(
    s: &Session,
    edited: Target,
    moved: &[(usize, Vec2)],
    v: &View<F>,
) -> Option<Twin> {
    if moved.is_empty() {
        return None;
    }
    let (target, pairs) = find(s, edited, v)?;
    let model = s.puppet.model();
    let (local, parent) = match target {
        Target::ArtMesh(j) => (
            s.puppet.mesh_local_positions(j)?,
            model.art_meshes.get(j).and_then(|m| m.parent_deformer),
        ),
        Target::Deformer(j) => {
            (s.puppet.warp_local_grid(j)?, model.deformers.get(j).and_then(|d| d.parent_deformer))
        }
        Target::Part(_) => return None,
    };
    let mut moves: Vec<(usize, f32, f32)> = Vec::with_capacity(moved.len());
    for &(i, d) in moved {
        let Some(&j) = pairs.get(i) else { continue };
        if moves.iter().any(|m| m.0 == j) {
            continue;
        }
        let px = local.get(j * 2).copied().unwrap_or(0.0);
        let py = local.get(j * 2 + 1).copied().unwrap_or(0.0);
        let (dx, dy) = parent_delta(&s.puppet, parent, px, py, -d.x * v.k_unit, d.y * v.k_unit);
        moves.push((j, dx, dy));
    }
    Some(Twin { target, moves })
}

/// Land the twin's moves in its key at the current parameter values,
/// folded into the edit just made.
pub(super) fn apply(s: &mut Session, twin: Twin) {
    let values: Vec<f32> =
        (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
    let Some(k) = ayatsuri_core::keyform::keyform_at(s.puppet.model(), twin.target, &values) else {
        return;
    };
    let moves = twin.moves;
    let done = s.edit(|m| match twin.target {
        Target::ArtMesh(j) => ayatsuri_core::edit::move_vertices_in(m, j, Some(k), &moves),
        Target::Deformer(j) => ayatsuri_core::edit::move_warp_points(m, j, Some(k), &moves),
        Target::Part(_) => false,
    });
    if done {
        s.join_last_edit();
        log::debug!(
            "Mirror Edit: {} point(s) of {:?} moved in keyform {k}",
            moves.len(),
            twin.target
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding, BindingAxis, Canvas, Parameter};

    fn mesh(id: &str, positions: Vec<f32>, keyed: bool) -> ArtMesh {
        let (binding, positions) = if keyed {
            // two keys on P, the same shape at both
            let both = [positions.clone(), positions].concat();
            (
                Binding {
                    axes: vec![BindingAxis { parameter: 0, keys: vec![0.0, 1.0] }],
                    ..Default::default()
                },
                both,
            )
        } else {
            (Binding::default(), positions)
        };
        let keys = if keyed { 2 } else { 1 };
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
            uvs: vec![0.0; 6],
            indices: vec![0, 1, 2],
            masks: vec![],
            binding,
            opacities: vec![1.0; keys],
            draw_orders: vec![500.0; keys],
            positions,
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        }
    }

    /// A left and a right triangle mirrored about x = 50, both keyed on P
    /// unless `right_keyed` is false.
    fn session(right_keyed: bool) -> Session {
        let mut m = Model::new();
        m.canvas = Canvas { pixels_per_unit: 1.0, ..Canvas::default() };
        m.parameters.push(Parameter {
            id: "P".into(),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: false,
        });
        m.art_meshes.push(mesh("L", vec![10.0, 10.0, 30.0, 10.0, 20.0, 30.0], true));
        // listed in another order, and a pixel off, as drawn by hand
        m.art_meshes.push(mesh("R", vec![80.0, 31.0, 90.0, 10.0, 70.0, 10.0], right_keyed));
        let ctx = egui::Context::default();
        Session::create(&ctx, "t".into(), String::new(), m).unwrap()
    }

    fn view() -> View<impl Fn(f32, f32) -> Pos2> {
        View { axis: 50.0, tol: 2.0, k_unit: 1.0, to_screen: |x: f32, y: f32| pos2(x, y) }
    }

    fn form(s: &Session, mesh: usize, key: usize) -> Vec<f32> {
        let p = &s.puppet.model().art_meshes[mesh].positions;
        p[key * 6..key * 6 + 6].to_vec()
    }

    #[test]
    fn a_point_moved_on_one_side_moves_its_twin_the_mirrored_way() {
        let mut s = session(true);
        // the left triangle's tip (20, 30) goes 4 right and 2 down
        let twin = twin_moves(&s, Target::ArtMesh(0), &[(2, vec2(4.0, 2.0))], &view()).unwrap();
        assert!(s.edit(|m| ayatsuri_core::edit::move_vertices_in(m, 0, Some(0), &[(2, 4.0, 2.0)])));
        apply(&mut s, twin);
        // the right tip (80, 31) went 4 left and 2 down, in the same key
        assert_eq!(form(&s, 1, 0), vec![76.0, 33.0, 90.0, 10.0, 70.0, 10.0]);
        assert_eq!(form(&s, 1, 1), vec![80.0, 31.0, 90.0, 10.0, 70.0, 10.0]);
        // one undo takes both sides back
        s.undo();
        assert_eq!(form(&s, 0, 0), vec![10.0, 10.0, 30.0, 10.0, 20.0, 30.0]);
        assert_eq!(form(&s, 1, 0), vec![80.0, 31.0, 90.0, 10.0, 70.0, 10.0]);
    }

    #[test]
    fn a_twin_keyed_on_other_parameters_or_off_the_axis_is_left_alone() {
        let s = session(false);
        assert!(twin_moves(&s, Target::ArtMesh(0), &[(2, vec2(4.0, 2.0))], &view()).is_none());
        let s = session(true);
        let off = View { axis: 80.0, ..view() };
        assert!(twin_moves(&s, Target::ArtMesh(0), &[(2, vec2(4.0, 2.0))], &off).is_none());
    }
}
