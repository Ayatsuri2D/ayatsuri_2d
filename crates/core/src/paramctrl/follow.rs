//! Following a target: what each pairing of point and direction asks,
//! and solving a scene's units in order every frame.

use ayatsuri_format::Animation;
use ayatsuri_format::CurveTarget;
use ayatsuri_format::model::Model;
use ayatsuri_format::paramctrl::{self as pc, ParamController};

use super::{
    Attach, P2, add, angle, dot, len, param_indices, position, resolve, scale, solve, sub, wrap_pi,
};
use crate::Puppet;

// ---- following a target ----------------------------------------------------

/// A controller where the puppet draws it: one point, or start and end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Point(P2),
    Dir(P2, P2),
}

/// What following asks of a controller this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follow {
    /// Bring its point (0 the single point or the start, 1 the end) here.
    Move(u8, P2),
    /// Turn its direction by this many radians, the short way.
    Turn(f32),
    /// Nothing to do (the target is degenerate).
    Rest,
}

/// How a controller of shape `me` follows a target of shape `target`.
///
/// - point to point: the point goes to the target point;
/// - point to direction: the point goes to the nearest point of the
///   target's line, or with `extend` off of its segment;
/// - direction to point: it turns from its start toward the target; with
///   `extend` off a target before the start or past the end pulls that end
///   onto it instead;
/// - direction to direction: it turns until both point the same way.
pub fn follow(me: Shape, target: Shape, extend: bool) -> Follow {
    match (me, target) {
        (Shape::Point(_), Shape::Point(t)) => Follow::Move(0, t),
        (Shape::Point(p), Shape::Dir(s, e)) => {
            let d = sub(e, s);
            let l2 = dot(d, d);
            if l2 < 1e-12 {
                return Follow::Move(0, s);
            }
            let mut u = dot(sub(p, s), d) / l2;
            if !extend {
                u = u.clamp(0.0, 1.0);
            }
            Follow::Move(0, add(s, scale(d, u)))
        }
        (Shape::Dir(s, e), Shape::Point(t)) => {
            let d = sub(e, s);
            let l2 = dot(d, d);
            if l2 < 1e-12 {
                return Follow::Rest;
            }
            if !extend {
                let u = dot(sub(t, s), d) / l2;
                if u < 0.0 {
                    return Follow::Move(0, t);
                }
                if u > 1.0 {
                    return Follow::Move(1, t);
                }
            }
            let to = sub(t, s);
            if dot(to, to) < 1e-12 {
                return Follow::Rest;
            }
            Follow::Turn(wrap_pi(angle(to) - angle(d)))
        }
        (Shape::Dir(s, e), Shape::Dir(ts, te)) => {
            let (d, td) = (sub(e, s), sub(te, ts));
            if dot(d, d) < 1e-12 || dot(td, td) < 1e-12 {
                return Follow::Rest;
            }
            Follow::Turn(wrap_pi(angle(td) - angle(d)))
        }
    }
}

// ---- following, frame by frame -----------------------------------------------

/// A controller's weight (0 to 1) at `t`.
pub fn weight_at(anim: &Animation, id: &str, t: f32) -> f32 {
    let cid = pc::weight_curve_id(id);
    anim.curves
        .iter()
        .find(|c| c.target == CurveTarget::Model && c.id == cid)
        .and_then(|c| crate::anim::sample(anim, c, t))
        .unwrap_or(pc::DEFAULT_WEIGHT)
        .clamp(0.0, 100.0)
        / 100.0
}

/// A controller resolved for following: its points and its target's.
struct Live {
    me: (Attach, Option<Attach>),
    target: (Attach, Option<Attach>),
    extend: bool,
}

fn shape(p: &Puppet, a: &(Attach, Option<Attach>)) -> Option<Shape> {
    let s = position(p, &a.0)?;
    Some(match &a.1 {
        Some(e) => Shape::Dir(s, position(p, e)?),
        None => Shape::Point(s),
    })
}

fn live(model: &Model, anim: &Animation, c: &ParamController) -> Option<Live> {
    let t = anim.controllers.iter().find(|x| Some(&x.id) == c.target.as_ref())?;
    if t.id == c.id {
        return None;
    }
    let me = (
        resolve(model, &c.start)?,
        match &c.end {
            Some(e) => Some(resolve(model, e)?),
            None => None,
        },
    );
    let target = (
        resolve(model, &t.start)?,
        match &t.end {
            Some(e) => Some(resolve(model, e)?),
            None => None,
        },
    );
    Some(Live { me, target, extend: c.extend })
}

/// The units in solving order, as controller indices: the scene's own
/// list when it has one, else the automatic grouping.
fn unit_lists(anim: &Animation) -> Vec<(Vec<usize>, bool)> {
    if anim.controller_units.is_empty() {
        return super::groups(&anim.controllers).into_iter().map(|g| (g, true)).collect();
    }
    anim.controller_units
        .iter()
        .map(|u| {
            let idx = u
                .controllers
                .iter()
                .filter_map(|id| anim.controllers.iter().position(|c| &c.id == id))
                .collect();
            (idx, u.valid)
        })
        .collect()
}

/// Following, applied to `p` (already holding the plain parameter values)
/// for scene time `t`: each valid unit in order solves its followers
/// together, then each parameter moves by the largest weight among the
/// followers driving it. Returns every parameter following changed.
pub fn track(p: &mut Puppet, anim: &Animation, t: f32) -> Vec<(usize, f32)> {
    let n_params = p.model().parameters.len();
    let before: Vec<f32> = (0..n_params).map(|i| p.value(i)).collect();
    p.update();
    for (members, valid) in unit_lists(anim) {
        if !valid {
            continue;
        }
        let mut lives = Vec::new();
        let mut params: Vec<usize> = Vec::new();
        let mut weight_of: Vec<(usize, f32)> = Vec::new();
        for &ci in &members {
            let Some(c) = anim.controllers.get(ci) else { continue };
            let Some(l) = live(p.model(), anim, c) else { continue };
            let w = weight_at(anim, &c.id, t);
            for pi in param_indices(p.model(), c) {
                params.push(pi);
                match weight_of.iter_mut().find(|(q, _)| *q == pi) {
                    Some((_, x)) => *x = x.max(w),
                    None => weight_of.push((pi, w)),
                }
            }
            lives.push(l);
        }
        params.sort_unstable();
        params.dedup();
        if lives.is_empty() || params.is_empty() {
            continue;
        }
        let base: Vec<f32> = params.iter().map(|&pi| p.value(pi)).collect();
        let mut residual = |p: &Puppet, r: &mut Vec<f32>| -> bool {
            r.clear();
            for l in &lives {
                let (Some(me), Some(target)) = (shape(p, &l.me), shape(p, &l.target)) else {
                    return false;
                };
                match (follow(me, target, l.extend), me) {
                    (Follow::Move(which, to), Shape::Point(s) | Shape::Dir(s, _)) => {
                        let at = match (which, me) {
                            (1, Shape::Dir(_, e)) => e,
                            _ => s,
                        };
                        let off = sub(at, to);
                        r.push(off[0]);
                        r.push(off[1]);
                        r.push(0.0);
                    }
                    (Follow::Turn(a), Shape::Dir(s, e)) => {
                        r.push(0.0);
                        r.push(0.0);
                        r.push(len(sub(e, s)) * a);
                    }
                    _ => {
                        r.push(0.0);
                        r.push(0.0);
                        r.push(0.0);
                    }
                }
            }
            true
        };
        solve(p, &params, 30, &mut residual);
        for (&pi, &b) in params.iter().zip(&base) {
            let w = weight_of.iter().find(|(q, _)| *q == pi).map_or(1.0, |(_, w)| *w);
            let v = p.value(pi);
            p.set_value(pi, b + (v - b) * w);
        }
        p.update();
    }
    (0..n_params)
        .filter_map(|i| {
            let v = p.value(i);
            let b = before.get(i).copied().unwrap_or(v);
            (v != b).then_some((i, v))
        })
        .collect()
}

/// A scratch puppet kept for solving: rebuilt only when the live puppet's
/// model changes, so dragging and following do not reload every frame.
#[derive(Default)]
pub struct Scratch {
    puppet: Option<(u64, Puppet)>,
}

impl Scratch {
    /// The scratch copy of `live`'s model, with `live`'s parameter values.
    pub fn of(&mut self, live: &Puppet) -> &mut Puppet {
        if !matches!(&self.puppet, Some((id, _)) if *id == live.id()) {
            self.puppet = None;
        }
        let (_, p) =
            self.puppet.get_or_insert_with(|| (live.id(), Puppet::new(live.model().clone())));
        for i in 0..live.model().parameters.len() {
            p.set_value(i, live.value(i));
        }
        p
    }
}

/// The scene's parameter values at `t` as plain keys give them: defaults
/// where a parameter has no curve.
pub fn plain_values(model: &Model, anim: &Animation, t: f32) -> Vec<f32> {
    model
        .parameters
        .iter()
        .map(|p| {
            crate::anim::param_curve(anim, &p.id)
                .and_then(|c| crate::anim::sample(anim, c, t))
                .unwrap_or(p.default)
        })
        .collect()
}
