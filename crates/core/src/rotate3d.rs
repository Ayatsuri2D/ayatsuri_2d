// 3D rotation expression (Cubism 5.1's Modeling > Parameter > Apply 3D
// rotation expression): write an object's keyforms on an X and/or a Y
// parameter as the object turned in 3D about a pivot and projected back
// onto the canvas. The object's default form is read as a flat plate in
// the canvas plane (optionally pushed forward in Z and bulged into a dome),
// turned by the yaw and pitch each key's parameter value stands for, seen
// through a camera in front of the pivot (perspective or parallel), and
// the result goes back into the object's own space, so the parent chain
// is honoured. The output is ordinary keyforms: a starting base for head
// angles that the rigger then hand-edits, and it exports to every moc3.

use ayatsuri_format::model::{DeformerKind, Model};

use crate::edit::{Target, add_keys, axis_lens, rest_puppet, to_local};
use crate::sphere::turn_angle;

/// What `rotate_3d` writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotate3d {
    /// The parameter that turns the object left and right (yaw): its
    /// maximum turns the front toward +x, the right of the screen.
    pub param_x: Option<usize>,
    /// The parameter that turns the object down and up (pitch): its
    /// maximum turns the front up, toward -y as the screen draws it.
    pub param_y: Option<usize>,
    /// The keys to write on each parameter. The default is always among
    /// them, since that key is the front. Empty means the parameter's
    /// minimum, default and maximum.
    pub keys_x: Vec<f32>,
    pub keys_y: Vec<f32>,
    /// The centre of rotation, in model units in the canvas frame (where a
    /// root object's points live). The camera looks straight at it.
    pub pivot: (f32, f32),
    /// How far the whole object sits in front of the pivot's plane before
    /// it turns, model units; toward the viewer is positive. A nose plate
    /// pushed forward swings further than the face behind it.
    pub depth: f32,
    /// A dome lift, 0 to 1: how much of half the object's smaller extent
    /// its middle rises toward the viewer, falling to nothing at its edge,
    /// so a face turns like a ball rather than a card.
    pub bulge: f32,
    /// Perspective strength: 0 is a parallel projection; above it the
    /// camera stands one canvas diagonal divided by this in front of the
    /// pivot's plane, so the near side grows and the far side shrinks.
    pub perspective: f32,
    /// The turn in degrees at the key farthest from a parameter's default.
    pub max_angle_deg: f32,
}

impl Default for Rotate3d {
    fn default() -> Self {
        Self {
            param_x: None,
            param_y: None,
            keys_x: Vec::new(),
            keys_y: Vec::new(),
            pivot: (0.0, 0.0),
            depth: 0.0,
            bulge: 0.0,
            perspective: 0.0,
            max_angle_deg: 30.0,
        }
    }
}

/// A keyform's index from its coordinate on each axis, first axis fastest.
fn index_of(lens: &[usize], coords: &[usize]) -> usize {
    let mut idx = 0usize;
    let mut stride = 1usize;
    for (i, &len) in lens.iter().enumerate() {
        idx += coords.get(i).copied().unwrap_or(0).min(len.saturating_sub(1)) * stride;
        stride *= len.max(1);
    }
    idx
}

/// The key nearest `v`, or 0 on an empty axis.
fn nearest_key(keys: &[f32], v: f32) -> usize {
    keys.iter()
        .enumerate()
        .min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

/// The keys to write on a parameter: the ones asked for plus the default.
fn keys_with_default(asked: &[f32], min: f32, max: f32, default: f32) -> Vec<f32> {
    let mut keys: Vec<f32> = if asked.is_empty() {
        vec![min, default, max]
    } else {
        asked.iter().copied().filter(|k| k.is_finite()).collect()
    };
    keys.push(default);
    keys.sort_by(f32::total_cmp);
    keys.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    keys
}

/// The parent deformer an object's points are expressed under.
fn parent_of(model: &Model, target: Target) -> Option<Option<usize>> {
    match target {
        Target::ArtMesh(i) => {
            let m = model.art_meshes.get(i)?;
            if m.skin.is_some() {
                return None;
            }
            Some(m.parent_deformer.map(|d| d as usize))
        }
        Target::Deformer(i) => {
            let d = model.deformers.get(i)?;
            match d.kind {
                DeformerKind::Warp(_) | DeformerKind::Rotation(_) => {
                    Some(d.parent_deformer.map(|p| p as usize))
                }
                DeformerKind::Bone(_) => None,
            }
        }
        Target::Part(_) => None,
    }
}

/// How many keyforms the object's binding holds.
fn total_forms(model: &Model, target: Target) -> usize {
    let binding = match target {
        Target::ArtMesh(i) => model.art_meshes.get(i).map(|m| &m.binding),
        Target::Deformer(i) => model.deformers.get(i).map(|d| &d.binding),
        Target::Part(_) => None,
    };
    binding.map_or(1, |b| axis_lens(b).iter().product::<usize>().max(1))
}

/// Keyform `k` of the object as point pairs in its own space: a mesh's
/// vertices, a warp's grid, a rotation deformer's one fulcrum.
fn read_form(model: &Model, target: Target, k: usize) -> Option<Vec<f32>> {
    match target {
        Target::ArtMesh(i) => {
            let m = model.art_meshes.get(i)?;
            let stride = (m.vertex_count as usize).checked_mul(2)?;
            let at = k.checked_mul(stride)?;
            m.positions.get(at..at.checked_add(stride)?).map(<[f32]>::to_vec)
        }
        Target::Deformer(i) => match &model.deformers.get(i)?.kind {
            DeformerKind::Warp(w) => {
                let stride = w.grid_points().checked_mul(2)?;
                let at = k.checked_mul(stride)?;
                w.positions.get(at..at.checked_add(stride)?).map(<[f32]>::to_vec)
            }
            DeformerKind::Rotation(r) => Some(vec![*r.origins_x.get(k)?, *r.origins_y.get(k)?]),
            DeformerKind::Bone(_) => None,
        },
        Target::Part(_) => None,
    }
}

/// Put `pts` (as `read_form` gives them) into keyform `k`.
fn write_form(model: &mut Model, target: Target, k: usize, pts: &[f32]) -> bool {
    let dst: Option<&mut [f32]> = match target {
        Target::ArtMesh(i) => model.art_meshes.get_mut(i).and_then(|m| {
            let stride = (m.vertex_count as usize).checked_mul(2)?;
            let at = k.checked_mul(stride)?;
            m.positions.get_mut(at..at.checked_add(stride)?)
        }),
        Target::Deformer(i) => match model.deformers.get_mut(i).map(|d| &mut d.kind) {
            Some(DeformerKind::Warp(w)) => {
                let stride = w.grid_points().checked_mul(2);
                stride.and_then(|stride| {
                    let at = k.checked_mul(stride)?;
                    w.positions.get_mut(at..at.checked_add(stride)?)
                })
            }
            Some(DeformerKind::Rotation(r)) => {
                let (Some(x), Some(y)) = (r.origins_x.get_mut(k), r.origins_y.get_mut(k)) else {
                    return false;
                };
                let (Some(&px), Some(&py)) = (pts.first(), pts.get(1)) else { return false };
                *x = px;
                *y = py;
                return true;
            }
            _ => None,
        },
        Target::Part(_) => None,
    };
    match dst {
        Some(d) if d.len() == pts.len() => {
            d.copy_from_slice(pts);
            true
        }
        _ => false,
    }
}

/// The object's default form (the keyform on every parameter's default
/// key) as canvas-frame points, model units, with the parent chain at
/// rest applied; and the parent it was read under.
fn rest_world(model: &Model, target: Target) -> Option<(Vec<f32>, Option<usize>, crate::Puppet)> {
    let parent = parent_of(model, target)?;
    let defaults: Vec<f32> = model.parameters.iter().map(|p| p.default).collect();
    let k = crate::keyform::keyform_at(model, target, &defaults).unwrap_or(0);
    let local = read_form(model, target, k).or_else(|| read_form(model, target, 0))?;
    let puppet = rest_puppet(model);
    let mut world = local;
    if let Some(d) = parent {
        for q in world.as_chunks_mut::<2>().0 {
            let (x, y) = puppet.deformer_point(d, q[0], q[1]);
            q[0] = x;
            q[1] = y;
        }
    }
    Some((world, parent, puppet))
}

/// The box around the object's default form on the canvas, model units:
/// (left, top, right, bottom). None for an object this tool cannot turn
/// (a part, a bone, a skinned mesh) or one without points.
pub fn rest_bounds(model: &Model, target: Target) -> Option<(f32, f32, f32, f32)> {
    let (world, _, _) = rest_world(model, target)?;
    let (pts, _) = world.as_chunks::<2>();
    let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for q in pts {
        b.0 = b.0.min(q[0]);
        b.1 = b.1.min(q[1]);
        b.2 = b.2.max(q[0]);
        b.3 = b.3.max(q[1]);
    }
    (b.0 <= b.2 && b.1 <= b.3 && b.0.is_finite() && b.3.is_finite()).then_some(b)
}

/// Whether `rotate_3d` can write this object: a mesh without a skin, a
/// warp or a rotation deformer.
pub fn can_rotate(model: &Model, target: Target) -> bool {
    parent_of(model, target).is_some()
}

/// Write `target`'s keyforms on `p`'s parameters as the object turned in
/// 3D (see the module notes). Keys are added to the binding first, so the
/// object may be unkeyed on them or keyed already: every key on the axes
/// is written, keyforms where any other axis sits off its default key are
/// left alone, and the keyform at the defaults equals the default form
/// exactly. Returns false, with the model untouched, when no parameter is
/// given, the two are the same, one drives blend shapes or is missing, a
/// setting is not a number, or the object is not one this tool turns.
pub fn rotate_3d(model: &mut Model, target: Target, p: &Rotate3d) -> bool {
    let axes: Vec<(usize, &Vec<f32>)> = [(p.param_x, &p.keys_x), (p.param_y, &p.keys_y)]
        .into_iter()
        .filter_map(|(param, keys)| param.map(|q| (q, keys)))
        .collect();
    if axes.is_empty()
        || (axes.len() == 2 && axes.first().map(|a| a.0) == axes.get(1).map(|a| a.0))
        || ![p.pivot.0, p.pivot.1, p.depth, p.bulge, p.perspective, p.max_angle_deg]
            .iter()
            .all(|v| v.is_finite())
    {
        return false;
    }
    for (q, _) in &axes {
        match model.parameters.get(*q) {
            Some(pr) if !pr.blend_shape => {}
            _ => return false,
        }
    }
    let Some((rest, parent, puppet)) = rest_world(model, target) else { return false };
    if rest.is_empty() {
        return false;
    }

    // the keys first: an object unkeyed on a parameter tiles its forms
    // across the new axis, so the default form read above is unchanged
    for (q, keys) in &axes {
        let Some(pr) = model.parameters.get(*q).cloned() else { return false };
        let keys = keys_with_default(keys, pr.min, pr.max, pr.default);
        add_keys(model, target, *q, &keys);
    }
    let binding = match target {
        Target::ArtMesh(i) => model.art_meshes.get(i).map(|m| m.binding.clone()),
        Target::Deformer(i) => model.deformers.get(i).map(|d| d.binding.clone()),
        Target::Part(_) => None,
    };
    let Some(binding) = binding else { return false };
    let lens = axis_lens(&binding);
    let defaults: Vec<usize> = binding
        .axes
        .iter()
        .map(|a| {
            let default = model.parameters.get(a.parameter as usize).map_or(0.0, |q| q.default);
            nearest_key(&a.keys, default)
        })
        .collect();
    let rest_k = index_of(&lens, &defaults);
    let Some(rest_local) = read_form(model, target, rest_k) else { return false };
    if total_forms(model, target) * rest_local.len() == 0 {
        return false;
    }

    // the plate's extent, for the dome
    let (pts, _) = rest.as_chunks::<2>();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for q in pts {
        x0 = x0.min(q[0]);
        y0 = y0.min(q[1]);
        x1 = x1.max(q[0]);
        y1 = y1.max(q[1]);
    }
    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let (rx, ry) = ((x1 - x0) * 0.5, (y1 - y0) * 0.5);
    let lift = p.bulge.clamp(0.0, 1.0) * rx.min(ry);

    // the camera: one canvas diagonal over the strength in front of the
    // pivot's plane; a model without a canvas size uses the plate's
    let c = &model.canvas;
    let diag = (c.width * c.width + c.height * c.height).sqrt() / c.pixels_per_unit.max(1e-6);
    let base = if diag > 1e-6 { diag } else { (rx.max(ry) * 4.0).max(1.0) };
    let camera = if p.perspective > 1e-6 { Some(base / p.perspective) } else { None };

    // each axis: its place in the binding and the parameter's range
    let mut turns: Vec<(usize, Vec<f32>)> = Vec::new();
    for (q, _) in &axes {
        let Some(at) = binding.axes.iter().position(|a| a.parameter as usize == *q) else {
            return false;
        };
        let Some(pr) = model.parameters.get(*q) else { return false };
        let Some(axis) = binding.axes.get(at) else { return false };
        let angles: Vec<f32> = axis
            .keys
            .iter()
            .map(|&k| turn_angle(pr.min, pr.max, pr.default, k, p.max_angle_deg).to_radians())
            .collect();
        turns.push((at, angles));
    }
    let yaw_axis = p
        .param_x
        .and_then(|q| axes.iter().position(|a| a.0 == q).and_then(|i| turns.get(i).cloned()));
    let pitch_axis = p
        .param_y
        .and_then(|q| axes.iter().position(|a| a.0 == q).and_then(|i| turns.get(i).cloned()));
    let yaws = yaw_axis.as_ref().map_or(vec![0.0], |(_, a)| a.clone());
    let pitches = pitch_axis.as_ref().map_or(vec![0.0], |(_, a)| a.clone());

    let mut coords = defaults.clone();
    let mut out = vec![0.0f32; rest.len()];
    for (ix, &yaw) in yaws.iter().enumerate() {
        if let Some((at, _)) = &yaw_axis
            && let Some(c) = coords.get_mut(*at)
        {
            *c = ix;
        }
        for (iy, &pitch) in pitches.iter().enumerate() {
            if let Some((at, _)) = &pitch_axis
                && let Some(c) = coords.get_mut(*at)
            {
                *c = iy;
            }
            let k = index_of(&lens, &coords);
            if yaw == 0.0 && pitch == 0.0 {
                // the front is the default form, bit for bit
                write_form(model, target, k, &rest_local);
                continue;
            }
            let (sy, cyaw) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            for (dst, q) in out.as_chunks_mut::<2>().0.iter_mut().zip(pts) {
                let x = q[0] - p.pivot.0;
                // up is -y on screen
                let up = p.pivot.1 - q[1];
                let (u, v) = (
                    if rx > 1e-9 { (q[0] - cx) / rx } else { 0.0 },
                    if ry > 1e-9 { (q[1] - cy) / ry } else { 0.0 },
                );
                let z = p.depth + lift * (1.0 - u * u - v * v).max(0.0).sqrt();
                // yaw about the vertical axis, then pitch about the
                // horizontal one
                let x1 = x * cyaw + z * sy;
                let z1 = z * cyaw - x * sy;
                let up1 = up * cp + z1 * sp;
                let z2 = z1 * cp - up * sp;
                // the plate at rest projects at its own size, so the front
                // stays put whatever the depth
                let s = match camera {
                    Some(d) => {
                        let near = (d - z2).max(d * 1e-3);
                        (d - p.depth) / near
                    }
                    None => 1.0,
                };
                let wx = p.pivot.0 + x1 * s;
                let wy = p.pivot.1 - up1 * s;
                let (lx, ly) = to_local(&puppet, parent, (wx, wy));
                dst[0] = lx;
                dst[1] = ly;
            }
            write_form(model, target, k, &out);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use ayatsuri_format::model::{
        ArtMesh, Binding, BindingAxis, Deformer, DeformerKind, Model, Parameter, WarpData,
    };

    use super::*;

    fn param(id: &str, min: f32, max: f32, default: f32) -> Parameter {
        Parameter {
            id: id.into(),
            min,
            max,
            default,
            repeat: false,
            decimals: 1,
            blend_shape: false,
        }
    }

    /// A square mesh, `half` units each way from (cx, cy), one keyform.
    fn square(cx: f32, cy: f32, half: f32, parent: Option<u32>) -> ArtMesh {
        ArtMesh {
            id: "M".into(),
            parent_part: None,
            parent_deformer: parent,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 4,
            uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
            indices: vec![0, 1, 2, 0, 2, 3],
            masks: vec![],
            clip_group: None,
            clip_inherit: false,
            binding: Binding::default(),
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![
                cx - half,
                cy - half,
                cx + half,
                cy - half,
                cx + half,
                cy + half,
                cx - half,
                cy + half,
            ],
            blend_shapes: vec![],
            multiply: vec![],
            screen: vec![],
            skin: None,
        }
    }

    /// Angle X and Angle Y, and a root square 10 units each way from the
    /// origin.
    fn model() -> Model {
        Model {
            parameters: vec![
                param("ParamAngleX", -30.0, 30.0, 0.0),
                param("ParamAngleY", -30.0, 30.0, 0.0),
            ],
            art_meshes: vec![square(0.0, 0.0, 10.0, None)],
            ..Model::new()
        }
    }

    /// The mesh's keyform at key `ix` on X and `iy` on Y.
    fn form(m: &Model, ix: usize, iy: usize) -> Vec<f32> {
        let mesh = m.art_meshes.first().expect("mesh");
        let lens = axis_lens(&mesh.binding);
        let k = index_of(&lens, &[ix, iy]);
        mesh.positions[k * 8..k * 8 + 8].to_vec()
    }

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    fn settings(max_angle_deg: f32) -> Rotate3d {
        Rotate3d { param_x: Some(0), param_y: Some(1), max_angle_deg, ..Rotate3d::default() }
    }

    #[test]
    fn a_flat_plate_turned_about_its_centre_foreshortens_and_the_front_stays() {
        let mut m = model();
        assert!(rotate_3d(&mut m, Target::ArtMesh(0), &settings(60.0)));
        // keyed on both, three keys each
        let b = &m.art_meshes[0].binding;
        assert_eq!(b.axes.len(), 2);
        assert_eq!(b.axes[0].keys, vec![-30.0, 0.0, 30.0]);
        // the front is the rest square
        assert!(close(&form(&m, 1, 1), &square(0.0, 0.0, 10.0, None).positions));
        // yaw 60 degrees halves the width, parallel projection; y stays
        let right = form(&m, 2, 1);
        assert!(close(&right, &[-5.0, -10.0, 5.0, -10.0, 5.0, 10.0, -5.0, 10.0]), "{right:?}");
        // pitch 60 degrees at the Y maximum halves the height
        let up = form(&m, 1, 2);
        assert!(close(&up, &[-10.0, -5.0, 10.0, -5.0, 10.0, 5.0, -10.0, 5.0]), "{up:?}");
    }

    #[test]
    fn depth_in_front_of_the_pivot_swings_with_the_turn() {
        let mut m = model();
        let p = Rotate3d { depth: 10.0, ..settings(90.0) };
        assert!(rotate_3d(&mut m, Target::ArtMesh(0), &p));
        // a plate 10 in front, turned 90 degrees to the right: every point
        // lands 10 to the right of the pivot, edge on
        let right = form(&m, 2, 1);
        assert!(right.iter().step_by(2).all(|x| (x - 10.0).abs() < 1e-3), "{right:?}");
        // the front still equals the rest form
        assert!(close(&form(&m, 1, 1), &square(0.0, 0.0, 10.0, None).positions));
    }

    #[test]
    fn perspective_grows_the_near_side_and_shrinks_the_far_one() {
        let mut m = model();
        m.canvas.width = 100.0;
        m.canvas.height = 100.0;
        let p = Rotate3d { perspective: 1.0, ..settings(30.0) };
        assert!(rotate_3d(&mut m, Target::ArtMesh(0), &p));
        let right = form(&m, 2, 1);
        // turned toward +x, the left edge comes toward the camera
        let (left_x, right_x) = (right[0], right[2]);
        assert!(left_x.abs() > right_x.abs(), "{right:?}");
        // and it grows taller while the far edge shrinks
        assert!(right[7] - right[1] > 20.0, "{right:?}");
        assert!(right[5] - right[3] < 20.0, "{right:?}");
    }

    #[test]
    fn a_mesh_under_a_warp_is_written_in_the_warps_frame() {
        let mut m =
            Model { parameters: vec![param("ParamAngleX", -30.0, 30.0, 0.0)], ..Model::new() };
        // a 1x1 warp over [0,100]^2
        m.deformers.push(Deformer {
            id: "W".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Warp(WarpData {
                rows: 1,
                cols: 1,
                quad: true,
                opacities: vec![1.0],
                positions: vec![0.0, 0.0, 100.0, 0.0, 0.0, 100.0, 100.0, 100.0],
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        });
        // the mesh spans the middle half of the warp
        m.art_meshes.push(square(0.5, 0.5, 0.25, Some(0)));
        let bounds = rest_bounds(&m, Target::ArtMesh(0)).expect("bounds");
        assert!(close(&[bounds.0, bounds.1, bounds.2, bounds.3], &[25.0, 25.0, 75.0, 75.0]));
        let p = Rotate3d {
            param_x: Some(0),
            pivot: (50.0, 50.0),
            max_angle_deg: 60.0,
            ..Rotate3d::default()
        };
        assert!(rotate_3d(&mut m, Target::ArtMesh(0), &p));
        let mesh = &m.art_meshes[0];
        assert_eq!(mesh.binding.axes.len(), 1);
        // key 2 is +30: the half width of 25 canvas units becomes 12.5,
        // which is 0.125 of the warp
        let right = &mesh.positions[16..24];
        assert!(close(right, &[0.375, 0.25, 0.625, 0.25, 0.625, 0.75, 0.375, 0.75]), "{right:?}");
    }

    #[test]
    fn a_rotation_deformer_moves_its_fulcrum_and_refusals_leave_the_model() {
        let mut m = model();
        m.deformers.push(Deformer {
            id: "R".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Rotation(ayatsuri_format::model::RotationData {
                base_angle: 0.0,
                opacities: vec![1.0],
                angles: vec![0.0],
                origins_x: vec![20.0],
                origins_y: vec![0.0],
                scales: vec![1.0],
                reflect_x: vec![false],
                reflect_y: vec![false],
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        });
        let p = Rotate3d { param_x: Some(0), max_angle_deg: 90.0, ..Rotate3d::default() };
        assert!(rotate_3d(&mut m, Target::Deformer(0), &p));
        let DeformerKind::Rotation(r) = &m.deformers[0].kind else { panic!("rotation") };
        // at +30 (90 degrees) the fulcrum 20 to the right folds onto the pivot
        assert!(r.origins_x[2].abs() < 1e-3, "{:?}", r.origins_x);
        assert!((r.origins_x[1] - 20.0).abs() < 1e-6);

        let before = model();
        let mut same = before.clone();
        assert!(!rotate_3d(&mut same, Target::ArtMesh(0), &Rotate3d::default()));
        let both = Rotate3d { param_x: Some(0), param_y: Some(0), ..Rotate3d::default() };
        assert!(!rotate_3d(&mut same, Target::ArtMesh(0), &both));
        let missing = Rotate3d { param_x: Some(7), ..Rotate3d::default() };
        assert!(!rotate_3d(&mut same, Target::ArtMesh(0), &missing));
        assert!(!rotate_3d(&mut same, Target::Part(0), &settings(30.0)));
        assert_eq!(same.art_meshes[0].positions, before.art_meshes[0].positions);
        assert!(same.art_meshes[0].binding.axes.is_empty());
    }

    #[test]
    fn keys_already_there_are_rewritten_and_other_axes_are_left_alone() {
        let mut m = model();
        m.parameters.push(param("C", 0.0, 1.0, 0.0));
        // keyed on C already: at 1 the square sits 100 to the right
        let mesh = &mut m.art_meshes[0];
        mesh.binding = Binding {
            axes: vec![BindingAxis { parameter: 2, keys: vec![0.0, 1.0] }],
            curves: vec![],
        };
        let shifted: Vec<f32> = mesh
            .positions
            .iter()
            .enumerate()
            .map(|(i, v)| if i % 2 == 0 { v + 100.0 } else { *v })
            .collect();
        mesh.positions.extend(shifted.clone());
        mesh.opacities.push(1.0);
        mesh.draw_orders.push(500.0);
        let p = Rotate3d { param_x: Some(0), max_angle_deg: 60.0, ..Rotate3d::default() };
        assert!(rotate_3d(&mut m, Target::ArtMesh(0), &p));
        let mesh = &m.art_meshes[0];
        // axes: C first (it was there), then X
        let lens = axis_lens(&mesh.binding);
        assert_eq!(lens, vec![2, 3]);
        let at = |c: usize, x: usize| {
            let k = index_of(&lens, &[c, x]);
            mesh.positions[k * 8..k * 8 + 8].to_vec()
        };
        // C at 0: turned; C at 1: the shifted square, untouched on every X key
        assert!(close(&at(0, 2), &[-5.0, -10.0, 5.0, -10.0, 5.0, 10.0, -5.0, 10.0]));
        for x in 0..3 {
            assert!(close(&at(1, x), &shifted), "C=1, X key {x}: {:?}", at(1, x));
        }
    }
}
