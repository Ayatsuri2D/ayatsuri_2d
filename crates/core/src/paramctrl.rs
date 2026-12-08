//! Parameter controllers: where a controller sits on its mesh, which
//! parameters can move it, solving parameters so it reaches a point or
//! follows its target, calculation units and their order, and baking the
//! following into keys.
//!
//! Solving is damped least squares (Levenberg-Marquardt) on a scratch
//! puppet: the Jacobian of the controller's points over its parameters is
//! taken by finite differences, one evaluation per parameter per step,
//! and every value stays inside its parameter's range.

use ayatsuri_format::Animation;
use ayatsuri_format::model::{Binding, Model};
use ayatsuri_format::paramctrl::{CtrlPoint, ParamController};

use crate::Puppet;

mod bake;
mod follow;
mod units;

pub use bake::bake;
pub use follow::{Follow, Scratch, Shape, follow, plain_values, track, weight_at};
pub use units::{Hint, HintKind, auto_order, groups, hints, sync_units, unit_of};

pub type P2 = [f32; 2];

/// A controller point resolved against a model: mesh index, three vertex
/// indices and their weights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attach {
    pub mesh: usize,
    pub v: [usize; 3],
    pub w: [f32; 3],
}

/// The point's mesh and vertices as the model has them now; None when the
/// mesh is gone or the vertices no longer exist.
pub fn resolve(model: &Model, pt: &CtrlPoint) -> Option<Attach> {
    let mesh = model.art_meshes.iter().position(|m| m.id == pt.mesh)?;
    let n = model.art_meshes.get(mesh)?.vertex_count as usize;
    let v = pt.vertices.map(|i| i as usize);
    if v.iter().any(|&i| i >= n) || pt.weights.iter().any(|w| !w.is_finite()) {
        return None;
    }
    Some(Attach { mesh, v, w: pt.weights })
}

/// Where an attached point is in the puppet's last evaluation.
pub fn position(p: &Puppet, a: &Attach) -> Option<P2> {
    let g = p.mesh_geometry(a.mesh)?;
    let mut out = [0.0f32; 2];
    for (&i, &w) in a.v.iter().zip(&a.w) {
        let x = *g.positions.get(i * 2)?;
        let y = *g.positions.get(i * 2 + 1)?;
        out[0] += x * w;
        out[1] += y * w;
    }
    Some(out)
}

/// Barycentric weights of `p` in triangle (a, b, c); None when degenerate.
fn barycentric(a: P2, b: P2, c: P2, p: P2) -> Option<[f32; 3]> {
    let (v0, v1, v2) = (sub(b, a), sub(c, a), sub(p, a));
    let d00 = dot(v0, v0);
    let d01 = dot(v0, v1);
    let d11 = dot(v1, v1);
    let d20 = dot(v2, v0);
    let d21 = dot(v2, v1);
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-12 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    Some([1.0 - v - w, v, w])
}

/// The closest point to `p` on segment a-b, as its fraction from a.
fn seg_t(a: P2, b: P2, p: P2) -> f32 {
    let ab = sub(b, a);
    let len = dot(ab, ab);
    if len < 1e-12 { 0.0 } else { (dot(sub(p, a), ab) / len).clamp(0.0, 1.0) }
}

/// Weights of the point of triangle (a, b, c) nearest `p`, and how far it
/// is: inside, `p` itself at distance 0.
fn nearest_in_triangle(a: P2, b: P2, c: P2, p: P2) -> Option<([f32; 3], f32)> {
    let w = barycentric(a, b, c, p)?;
    if w.iter().all(|&x| x >= -1e-5) {
        return Some((w, 0.0));
    }
    let mut best: Option<([f32; 3], f32)> = None;
    for (i, j) in [(0usize, 1usize), (1, 2), (2, 0)] {
        let (pi, pj) = match (i, j) {
            (0, 1) => (a, b),
            (1, 2) => (b, c),
            _ => (c, a),
        };
        let t = seg_t(pi, pj, p);
        let q = lerp(pi, pj, t);
        let d = len(sub(p, q));
        let mut ww = [0.0f32; 3];
        if let Some(x) = ww.get_mut(i) {
            *x = 1.0 - t;
        }
        if let Some(x) = ww.get_mut(j) {
            *x = t;
        }
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((ww, d));
        }
    }
    best
}

/// Pin a point on triangle mesh `pos`/`indices` at `at`: the triangle
/// holding it, else the nearest point of the nearest triangle.
fn pin(pos: &[f32], indices: &[u16], at: P2) -> Option<([u32; 3], [f32; 3])> {
    let pt =
        |i: u16| -> Option<P2> { Some([*pos.get(i as usize * 2)?, *pos.get(i as usize * 2 + 1)?]) };
    let mut best: Option<([u32; 3], [f32; 3], f32)> = None;
    for t in indices.as_chunks::<3>().0 {
        let (Some(a), Some(b), Some(c)) = (pt(t[0]), pt(t[1]), pt(t[2])) else { continue };
        let Some((w, d)) = nearest_in_triangle(a, b, c, at) else { continue };
        if best.is_none_or(|(_, _, bd)| d < bd) {
            best = Some(([t[0] as u32, t[1] as u32, t[2] as u32], w, d));
            if d == 0.0 {
                break;
            }
        }
    }
    best.map(|(v, w, _)| (v, w))
}

/// A controller point on mesh `mesh` at model position `at`, as the puppet
/// draws the mesh now.
pub fn attach_at(p: &Puppet, mesh: usize, at: P2) -> Option<CtrlPoint> {
    let m = p.model().art_meshes.get(mesh)?;
    let g = p.mesh_geometry(mesh)?;
    let (vertices, weights) = pin(g.positions, &m.indices, at)?;
    let mut uv = [0.0f32; 2];
    for (&v, &w) in vertices.iter().zip(&weights) {
        uv[0] += m.uvs.get(v as usize * 2).copied().unwrap_or(0.0) * w;
        uv[1] += m.uvs.get(v as usize * 2 + 1).copied().unwrap_or(0.0) * w;
    }
    Some(CtrlPoint { mesh: m.id.clone(), vertices, weights, uv })
}

/// Put a point back on its mesh after the model changed: kept as it is
/// while its vertices exist, else pinned again by its spot on the art.
/// False when its mesh is gone (the controller then shows grayed).
pub fn restore_point(model: &Model, pt: &mut CtrlPoint) -> bool {
    if resolve(model, pt).is_some() {
        return true;
    }
    let Some(m) = model.art_meshes.iter().find(|m| m.id == pt.mesh) else { return false };
    match pin(&m.uvs, &m.indices, pt.uv) {
        Some((vertices, weights)) => {
            pt.vertices = vertices;
            pt.weights = weights;
            true
        }
        None => false,
    }
}

/// Restore every controller of a scene; true when any point moved.
pub fn restore(anim: &mut Animation, model: &Model) -> bool {
    let mut changed = false;
    for c in &mut anim.controllers {
        for pt in core::iter::once(&mut c.start).chain(c.end.as_mut()) {
            let before = (pt.vertices, pt.weights);
            restore_point(model, pt);
            changed |= before != (pt.vertices, pt.weights);
        }
    }
    changed
}

/// Every controller point of `c` resolves against `model`.
pub fn resolves(model: &Model, c: &ParamController) -> bool {
    c.points().all(|pt| resolve(model, pt).is_some())
}

// ---- which parameters move a mesh ------------------------------------------

fn binding_params(b: &Binding, out: &mut Vec<usize>) {
    for a in &b.axes {
        out.push(a.parameter as usize);
    }
}

fn deformer_params(model: &Model, mut d: Option<u32>, out: &mut Vec<usize>) {
    let mut hops = 0usize;
    while let Some(di) = d {
        let Some(def) = model.deformers.get(di as usize) else { break };
        binding_params(&def.binding, out);
        out.extend(def.blend_shapes.iter().map(|s| s.parameter as usize));
        d = def.parent_deformer;
        hops += 1;
        if hops > model.deformers.len() {
            break;
        }
    }
}

fn own_params(model: &Model, mesh: usize, out: &mut Vec<usize>) {
    let Some(m) = model.art_meshes.get(mesh) else { return };
    binding_params(&m.binding, out);
    for s in &m.blend_shapes {
        out.push(s.parameter as usize);
        out.extend(s.limits.iter().map(|l| l.parameter as usize));
    }
    deformer_params(model, m.parent_deformer, out);
    if let Some(skin) = &m.skin {
        for &b in &skin.bones {
            deformer_params(model, Some(b), out);
        }
    }
}

/// The parameters that can deform art mesh `mesh`: its own keys and blend
/// shapes, every deformer above it, its bones, and through a glue the
/// other mesh's. Sorted, no repeats.
pub fn mesh_params(model: &Model, mesh: usize) -> Vec<usize> {
    let mut out = Vec::new();
    own_params(model, mesh, &mut out);
    for g in &model.glues {
        let other = if g.art_mesh_a as usize == mesh {
            g.art_mesh_b
        } else if g.art_mesh_b as usize == mesh {
            g.art_mesh_a
        } else {
            continue;
        };
        binding_params(&g.binding, &mut out);
        own_params(model, other as usize, &mut out);
    }
    out.retain(|&p| p < model.parameters.len());
    out.sort_unstable();
    out.dedup();
    out
}

/// The meshes any of `params` can deform.
pub fn affected_meshes(model: &Model, params: &[usize]) -> Vec<usize> {
    (0..model.art_meshes.len())
        .filter(|&mi| mesh_params(model, mi).iter().any(|p| params.contains(p)))
        .collect()
}

/// The parameters a controller may move: those that can deform every mesh
/// it sits on.
pub fn allowed_params(model: &Model, c: &ParamController) -> Vec<usize> {
    let mut out: Option<Vec<usize>> = None;
    for pt in c.points() {
        let Some(mi) = model.art_meshes.iter().position(|m| m.id == pt.mesh) else { continue };
        let ps = mesh_params(model, mi);
        out = Some(match out {
            None => ps,
            Some(prev) => {
                let mut both: Vec<usize> = prev.into_iter().chain(ps).collect();
                both.sort_unstable();
                both.dedup();
                both
            }
        });
    }
    out.unwrap_or_default()
}

/// A controller's parameters as indices into `model`, unknown ids left out.
pub fn param_indices(model: &Model, c: &ParamController) -> Vec<usize> {
    let mut out: Vec<usize> = c
        .params
        .iter()
        .filter_map(|id| model.parameters.iter().position(|p| &p.id == id))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

// ---- small vector helpers --------------------------------------------------

pub(crate) fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub(crate) fn scale(a: P2, k: f32) -> P2 {
    [a[0] * k, a[1] * k]
}

pub(crate) fn dot(a: P2, b: P2) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

pub(crate) fn len(a: P2) -> f32 {
    dot(a, a).sqrt()
}

pub(crate) fn lerp(a: P2, b: P2, t: f32) -> P2 {
    add(a, scale(sub(b, a), t))
}

pub(crate) fn angle(a: P2) -> f32 {
    a[1].atan2(a[0])
}

/// An angle brought into (-pi, pi]: the short way round.
pub fn wrap_pi(a: f32) -> f32 {
    let tau = core::f32::consts::TAU;
    let mut x = (a + core::f32::consts::PI).rem_euclid(tau) - core::f32::consts::PI;
    if x <= -core::f32::consts::PI {
        x += tau;
    }
    x
}

// ---- the solver --------------------------------------------------------------

/// Solve `a x = b` in place (Gaussian elimination, partial pivoting).
fn linsolve(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    for col in 0..n {
        let mut piv = col;
        let mut best = 0.0f64;
        for r in col..n {
            let v = a.get(r * n + col).copied().unwrap_or(0.0).abs();
            if v > best {
                best = v;
                piv = r;
            }
        }
        if best < 1e-18 {
            return false;
        }
        if piv != col {
            for k in 0..n {
                a.swap(piv * n + k, col * n + k);
            }
            b.swap(piv, col);
        }
        let d = a.get(col * n + col).copied().unwrap_or(1.0);
        for r in (col + 1)..n {
            let f = a.get(r * n + col).copied().unwrap_or(0.0) / d;
            if f == 0.0 {
                continue;
            }
            for k in col..n {
                let v = a.get(col * n + k).copied().unwrap_or(0.0);
                if let Some(x) = a.get_mut(r * n + k) {
                    *x -= f * v;
                }
            }
            let bc = b.get(col).copied().unwrap_or(0.0);
            if let Some(x) = b.get_mut(r) {
                *x -= f * bc;
            }
        }
    }
    for r in (0..n).rev() {
        let mut v = b.get(r).copied().unwrap_or(0.0);
        for k in (r + 1)..n {
            v -= a.get(r * n + k).copied().unwrap_or(0.0) * b.get(k).copied().unwrap_or(0.0);
        }
        let d = a.get(r * n + r).copied().unwrap_or(1.0);
        if let Some(x) = b.get_mut(r) {
            *x = v / d;
        }
    }
    b.iter().all(|x| x.is_finite())
}

fn cost_of(r: &[f32]) -> f32 {
    r.iter().map(|x| x * x).sum()
}

/// Range and wrap of each parameter solved.
fn ranges(p: &Puppet, params: &[usize]) -> Vec<(f32, f32, bool)> {
    params
        .iter()
        .map(|&pi| {
            p.model()
                .parameters
                .get(pi)
                .map_or((0.0, 1.0, false), |q| (q.min.min(q.max), q.max.max(q.min), q.repeat))
        })
        .collect()
}

/// Least squares over `params` on `p`, starting where they are: `residual`
/// fills the error of the puppet's current evaluation (false when it
/// cannot be measured). Each step is evaluated before it is kept, and every
/// value stays in range. Leaves the puppet evaluated at the answer and
/// returns the remaining squared error.
pub fn solve(
    p: &mut Puppet,
    params: &[usize],
    iters: usize,
    residual: &mut dyn FnMut(&Puppet, &mut Vec<f32>) -> bool,
) -> f32 {
    p.update();
    let mut r0 = Vec::new();
    if !residual(p, &mut r0) {
        return f32::INFINITY;
    }
    let mut cost = cost_of(&r0);
    let n = params.len();
    if n == 0 || r0.is_empty() {
        return cost;
    }
    let rng = ranges(p, params);
    let mut x: Vec<f32> = params.iter().map(|&pi| p.value(pi)).collect();
    let m = r0.len();
    let mut jac = vec![0.0f64; m * n];
    let mut rj = Vec::with_capacity(m);
    let mut lambda = 1e-3f64;
    let floor = cost * 1e-10 + 1e-14;
    for _ in 0..iters {
        if cost <= floor {
            break;
        }
        for (j, (&pi, &(lo, hi, rep))) in params.iter().zip(&rng).enumerate() {
            let xj = x.get(j).copied().unwrap_or(0.0);
            let mut h = ((hi - lo).abs() * 1e-3).max(1e-5);
            if !rep && xj + h > hi {
                h = -h;
            }
            p.set_value(pi, xj + h);
            p.update();
            let ok = residual(p, &mut rj) && rj.len() == m;
            for (i, r0i) in r0.iter().enumerate() {
                let d = if ok { (rj.get(i).copied().unwrap_or(*r0i) - r0i) / h } else { 0.0 };
                if let Some(c) = jac.get_mut(i * n + j) {
                    *c = d as f64;
                }
            }
            p.set_value(pi, xj);
        }
        // normal equations
        let mut a = vec![0.0f64; n * n];
        let mut g = vec![0.0f64; n];
        for i in 0..m {
            let ri = r0.get(i).copied().unwrap_or(0.0) as f64;
            for j in 0..n {
                let jij = jac.get(i * n + j).copied().unwrap_or(0.0);
                if let Some(x) = g.get_mut(j) {
                    *x += jij * ri;
                }
                for k in 0..n {
                    let jik = jac.get(i * n + k).copied().unwrap_or(0.0);
                    if let Some(x) = a.get_mut(j * n + k) {
                        *x += jij * jik;
                    }
                }
            }
        }
        // a parameter at its limit that the error pulls further out stays
        let fixed: Vec<bool> = (0..n)
            .map(|j| {
                let (lo, hi, rep) = rng.get(j).copied().unwrap_or((0.0, 1.0, false));
                let xj = x.get(j).copied().unwrap_or(0.0);
                let gj = g.get(j).copied().unwrap_or(0.0);
                let eps = (hi - lo).abs() * 1e-6;
                !rep && ((xj <= lo + eps && gj > 0.0) || (xj >= hi - eps && gj < 0.0))
            })
            .collect();
        let free: Vec<usize> = (0..n).filter(|&j| !fixed.get(j).copied().unwrap_or(true)).collect();
        if free.is_empty() {
            break;
        }
        let nf = free.len();
        let mut accepted = false;
        for _ in 0..8 {
            let mut af = vec![0.0f64; nf * nf];
            let mut bf = vec![0.0f64; nf];
            for (fi, &j) in free.iter().enumerate() {
                for (fk, &k) in free.iter().enumerate() {
                    let mut v = a.get(j * n + k).copied().unwrap_or(0.0);
                    if j == k {
                        v += lambda * v.max(1e-12) + 1e-12;
                    }
                    if let Some(x) = af.get_mut(fi * nf + fk) {
                        *x = v;
                    }
                }
                if let Some(x) = bf.get_mut(fi) {
                    *x = -g.get(j).copied().unwrap_or(0.0);
                }
            }
            if !linsolve(&mut af, &mut bf, nf) {
                lambda *= 10.0;
                continue;
            }
            let mut cand = x.clone();
            for (fi, &j) in free.iter().enumerate() {
                let (lo, hi, rep) = rng.get(j).copied().unwrap_or((0.0, 1.0, false));
                if let Some(c) = cand.get_mut(j) {
                    *c += bf.get(fi).copied().unwrap_or(0.0) as f32;
                    if !rep {
                        *c = c.clamp(lo, hi);
                    }
                }
            }
            for (&pi, &v) in params.iter().zip(&cand) {
                p.set_value(pi, v);
            }
            p.update();
            if residual(p, &mut rj) && rj.len() == m {
                let c = cost_of(&rj);
                if c < cost {
                    x = params.iter().map(|&pi| p.value(pi)).collect();
                    core::mem::swap(&mut r0, &mut rj);
                    cost = c;
                    lambda = (lambda / 3.0).max(1e-9);
                    accepted = true;
                    break;
                }
            }
            lambda *= 4.0;
        }
        if !accepted {
            break;
        }
    }
    for (&pi, &v) in params.iter().zip(&x) {
        p.set_value(pi, v);
    }
    p.update();
    cost
}

// ---- dragging ----------------------------------------------------------------

/// Which point of a controller a drag holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

/// Solve `c`'s parameters on `p` so the held point reaches `to`: a single
/// point or a direction's start goes there, a direction's end turns the
/// controller from its start toward `to`. Returns the solved values.
pub fn drag(
    p: &mut Puppet,
    c: &ParamController,
    handle: Handle,
    to: P2,
    iters: usize,
) -> Vec<(usize, f32)> {
    let model = p.model();
    let params = param_indices(model, c);
    let Some(s) = resolve(model, &c.start) else { return Vec::new() };
    let e = c.end.as_ref().and_then(|pt| resolve(model, pt));
    p.update();
    let s0 = position(p, &s);
    let mut residual = |p: &Puppet, r: &mut Vec<f32>| -> bool {
        r.clear();
        let Some(sp) = position(p, &s) else { return false };
        match (handle, e) {
            (Handle::End, Some(e)) => {
                let Some(ep) = position(p, &e) else { return false };
                let d = sub(ep, sp);
                let l = len(d);
                let to_s = sub(to, sp);
                if l < 1e-9 || len(to_s) < 1e-9 {
                    r.push(0.0);
                } else {
                    r.push(l * wrap_pi(angle(to_s) - angle(d)));
                }
                // the start keeps loosely where it was, so a turn does not
                // wander off
                if let Some(s0) = s0 {
                    let off = sub(sp, s0);
                    r.push(off[0] * 0.2);
                    r.push(off[1] * 0.2);
                }
            }
            _ => {
                let off = sub(sp, to);
                r.push(off[0]);
                r.push(off[1]);
            }
        }
        true
    };
    solve(p, &params, iters, &mut residual);
    params.iter().map(|&pi| (pi, p.value(pi))).collect()
}

// ---- editing helpers --------------------------------------------------------------

/// A direction controller with its start and end swapped.
pub fn flip(c: &mut ParamController) {
    if let Some(e) = c.end.take() {
        c.end = Some(core::mem::replace(&mut c.start, e));
    }
}

/// A direction controller as two single-point ones (start, end), ids taken
/// from `ids`.
pub fn split(c: &ParamController, ids: [String; 2]) -> Option<[ParamController; 2]> {
    let end = c.end.clone()?;
    let [a_id, b_id] = ids;
    let a = ParamController { id: a_id, end: None, ..c.clone() };
    let b = ParamController {
        id: b_id,
        name: alloc_name(&c.name, "end"),
        start: end,
        end: None,
        ..c.clone()
    };
    Some([a, b])
}

fn alloc_name(base: &str, tail: &str) -> String {
    if base.is_empty() { tail.to_string() } else { format!("{base} {tail}") }
}

/// Two single-point controllers as one direction controller from `a` to
/// `b`, moving the parameters of both.
pub fn join(a: &ParamController, b: &ParamController) -> Option<ParamController> {
    if a.is_direction() || b.is_direction() {
        return None;
    }
    let mut params = a.params.clone();
    for p in &b.params {
        if !params.contains(p) {
            params.push(p.clone());
        }
    }
    Some(ParamController { end: Some(b.start.clone()), params, ..a.clone() })
}

#[cfg(test)]
mod tests;
