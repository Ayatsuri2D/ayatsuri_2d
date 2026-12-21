//! IK: a chain of bones turned so it reaches a target bone's joint. One or
//! two bones are solved analytically each frame (aim for one bone, the law
//! of cosines for two); three or more by cyclic coordinate descent from
//! their keyed pose, which Auto IK in the editor uses too. The constraints
//! that check out are planned at load.

use ayatsuri_format::model::{DeformerKind, Model};

use crate::deform::Vec2;

/// One constraint that checks out, by deformer index.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub constraint: usize,
    pub root: usize,
    pub child: Option<usize>,
    /// Every bone of the chain, root first.
    pub chain: Vec<usize>,
    pub target: usize,
}

impl Plan {
    /// Whether `d` is one of the chain's bones.
    pub fn holds(&self, d: usize) -> bool {
        self.chain.contains(&d)
    }
}

/// Passes of cyclic coordinate descent. Each pass turns every bone once,
/// the last first; a fixed count keeps the solve the same every frame, which
/// the bake relies on.
pub(crate) const CCD_PASSES: usize = 24;

/// The constraints that can be solved: a chain of bones, each the child of
/// the one before, a bone target placed before the chain, keyforms that
/// match the binding. A bone already in an earlier chain is not taken
/// again.
pub(crate) fn plans(model: &Model) -> Vec<Plan> {
    let is_bone =
        |i: usize| model.deformers.get(i).is_some_and(|d| matches!(d.kind, DeformerKind::Bone(_)));
    let parent = |i: usize| model.deformers.get(i).and_then(|d| d.parent_deformer);
    let mut out: Vec<Plan> = Vec::new();
    for (ci, c) in model.ik.iter().enumerate() {
        let chain: Vec<usize> = c.bones.iter().map(|&b| b as usize).collect();
        let Some(&root) = chain.first() else { continue };
        let target = c.target as usize;
        let n = c.binding.keyform_count();
        let linked = chain.windows(2).all(|w| matches!(*w, [a, b] if parent(b) == Some(a as u32)));
        let ok = chain.iter().all(|&b| is_bone(b))
            && linked
            && is_bone(target)
            && target < root
            && c.mix.len() == n
            && c.bend_positive.len() == n
            && !out.iter().any(|p| chain.iter().any(|&b| p.holds(b)));
        if ok {
            out.push(Plan { constraint: ci, root, child: chain.get(1).copied(), chain, target });
        }
    }
    out
}

/// `a` wrapped to [-pi, pi].
fn wrap(a: f32) -> f32 {
    let tau = core::f32::consts::TAU;
    a - tau * (a / tau).round()
}

fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x)
}

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2 { x: a.x - b.x, y: a.y - b.y }
}

fn len(v: Vec2) -> f32 {
    v.x.hypot(v.y)
}

/// The turn (radians, counterclockwise) that points `dir`, from `joint`,
/// at `target`.
pub(crate) fn aim(joint: Vec2, dir: Vec2, target: Vec2) -> Option<f32> {
    let to = sub(target, joint);
    if len(to) < 1e-9 || len(dir) < 1e-9 {
        return None;
    }
    Some(wrap(angle(to) - angle(dir)))
}

/// The turns (radians, counterclockwise) of a two-bone chain, joints `j0`
/// and `j1`, tip `tip`, so the tip reaches `target`: the root's, then the
/// child's on top of it. Out of reach, both point at the target. The
/// child's turn counts the root's when `child_follows` (it inherits its
/// parent's turn).
pub(crate) fn two_bone(
    j0: Vec2,
    j1: Vec2,
    tip: Vec2,
    target: Vec2,
    bend_positive: bool,
    child_follows: bool,
) -> Option<(f32, f32)> {
    let (v1, v2, to) = (sub(j1, j0), sub(tip, j1), sub(target, j0));
    let (l1, l2, d) = (len(v1), len(v2), len(to));
    if l1 < 1e-9 || d < 1e-9 {
        return None;
    }
    let a1 = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0).acos();
    // the turn at the elbow, 0 when straight
    let bend = if l2 < 1e-9 {
        0.0
    } else {
        core::f32::consts::PI
            - ((l1 * l1 + l2 * l2 - d * d) / (2.0 * l1 * l2)).clamp(-1.0, 1.0).acos()
    };
    let s = if bend_positive { 1.0 } else { -1.0 };
    let first = angle(to) - s * a1;
    let second = first + s * bend;
    let root = wrap(first - angle(v1));
    let carried = if child_follows { root } else { 0.0 };
    let child = if l2 < 1e-9 { 0.0 } else { wrap(second - (angle(v2) + carried)) };
    Some((root, child))
}

/// Spine's softness: `target` pulled toward `joint` so a chain of `reach`
/// eases into full reach instead of snapping straight, starting `softness`
/// short of it. Unchanged when softness is 0 or the target is near.
pub(crate) fn soften(joint: Vec2, target: Vec2, reach: f32, softness: f32) -> Vec2 {
    if softness <= 0.0 || !softness.is_finite() {
        return target;
    }
    let to = sub(target, joint);
    let d = len(to);
    let over = d - reach + softness;
    if over <= 0.0 || d < 1e-9 {
        return target;
    }
    let p = (over / (softness * 2.0)).min(1.0) - 1.0;
    let back = (over - softness * (1.0 - p * p)) / d;
    Vec2 { x: target.x - back * to.x, y: target.y - back * to.y }
}

/// The scale a chain's root takes along its length so a chain of `reach`
/// from `joint` lands on `target`: above 1 past full reach with `stretch`,
/// below 1 short of it with `compress`, eased in by `mix`; else 1.
pub(crate) fn stretch_factor(
    joint: Vec2,
    target: Vec2,
    reach: f32,
    stretch: bool,
    compress: bool,
    mix: f32,
) -> f32 {
    if reach < 1e-9 || !reach.is_finite() {
        return 1.0;
    }
    let d = len(sub(target, joint));
    let want = if (stretch && d > reach) || (compress && d < reach) { d / reach } else { 1.0 };
    1.0 + (want - 1.0) * mix
}

/// Cyclic coordinate descent over a chain of any length. `pose` places the
/// chain with each bone turned `turns[i]` degrees (in its own parent's
/// frame) past its keyed state: it fills each bone's joint on the canvas
/// with the sign a turn there takes on the canvas (-1 where the bone's
/// frame reflects) and gives the last bone's tip. `turns` start as given
/// and come back solved so the tip lands on `target`, or points at it when
/// out of reach. None when the chain can't be placed.
pub(crate) fn ccd(
    turns: &mut [f32],
    joints: &mut Vec<(Vec2, f32)>,
    target: Vec2,
    mut pose: impl FnMut(&[f32], &mut Vec<(Vec2, f32)>) -> Option<Vec2>,
) -> Option<()> {
    let mut tip = pose(turns, joints)?;
    // stop once the tip is this close: a share of the chain's own length
    let mut reach = 0.0f32;
    for w in joints.windows(2) {
        if let [a, b] = w {
            reach += len(sub(b.0, a.0));
        }
    }
    reach += joints.last().map_or(0.0, |j| len(sub(tip, j.0)));
    let close = 1e-6 * (1.0 + reach);
    for _ in 0..CCD_PASSES {
        if len(sub(tip, target)) <= close {
            break;
        }
        for i in (0..turns.len()).rev() {
            let Some(&(joint, sign)) = joints.get(i) else { continue };
            // a pin at the end turns nothing: its tip is its joint
            if let Some(t) = aim(joint, sub(tip, joint), target)
                && let Some(slot) = turns.get_mut(i)
            {
                *slot += sign * t.to_degrees();
                tip = pose(turns, joints)?;
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deform::v2;

    /// A planar chain of `lens` from the origin, each bone's turn adding to
    /// its parent's, pointing up the y axis at no turn.
    fn place(lens: &[f32], turns: &[f32], joints: &mut Vec<(Vec2, f32)>) -> Option<Vec2> {
        joints.clear();
        let (mut at, mut a) = (v2(0.0, 0.0), 0.0f32);
        for (l, t) in lens.iter().zip(turns) {
            joints.push((at, 1.0));
            a += t.to_radians();
            at = v2(at.x - l * a.sin(), at.y + l * a.cos());
        }
        Some(at)
    }

    #[test]
    fn softness_eases_into_reach_and_stretch_scales_past_it() {
        let o = v2(0.0, 0.0);
        // far inside reach: untouched
        assert_eq!(soften(o, v2(0.0, 1.0), 2.0, 0.5).y, 1.0);
        // past reach: never pulled beyond it
        let t = soften(o, v2(0.0, 5.0), 2.0, 0.5);
        assert!((t.y - 2.0).abs() < 1e-5, "{t:?}");
        // in the soft band: short of the target, short of full reach
        let t = soften(o, v2(0.0, 1.9), 2.0, 0.5);
        assert!(t.y < 1.9 && t.y > 1.5, "{t:?}");
        assert_eq!(soften(o, v2(0.0, 5.0), 2.0, 0.0).y, 5.0);
        assert!((stretch_factor(o, v2(0.0, 3.0), 2.0, true, false, 1.0) - 1.5).abs() < 1e-6);
        assert!((stretch_factor(o, v2(0.0, 3.0), 2.0, true, false, 0.5) - 1.25).abs() < 1e-6);
        assert_eq!(stretch_factor(o, v2(0.0, 1.0), 2.0, true, false, 1.0), 1.0);
        assert!((stretch_factor(o, v2(0.0, 1.0), 2.0, false, true, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(stretch_factor(o, v2(0.0, 3.0), 2.0, false, true, 1.0), 1.0);
    }

    #[test]
    fn ccd_reaches_with_any_chain_length_and_pins() {
        let target = v2(1.2, 1.5);
        for lens in [&[1.0, 1.0, 1.0][..], &[0.7, 0.5, 0.6, 0.4, 0.3], &[1.0, 1.0, 0.8, 0.0]] {
            let mut turns = vec![5.0; lens.len()];
            let mut joints = Vec::new();
            ccd(&mut turns, &mut joints, target, |t, j| place(lens, t, j)).unwrap();
            let tip = place(lens, &turns, &mut joints).unwrap();
            assert!(len(sub(tip, target)) < 1e-3, "{lens:?}: {tip:?}");
            assert!(turns.iter().all(|t| t.is_finite()));
        }
        // out of reach: straight at it
        let lens = [0.5, 0.5, 0.5];
        let mut turns = vec![10.0, -20.0, 30.0];
        let mut joints = Vec::new();
        ccd(&mut turns, &mut joints, v2(0.0, 10.0), |t, j| place(&lens, t, j)).unwrap();
        let tip = place(&lens, &turns, &mut joints).unwrap();
        assert!((tip.x).abs() < 1e-2 && (tip.y - 1.5).abs() < 1e-2, "{tip:?}");
        // a chain of pins only: nothing to turn, nothing goes wrong
        let lens = [0.0, 0.0, 0.0];
        let mut turns = vec![0.0; 3];
        ccd(&mut turns, &mut joints, target, |t, j| place(&lens, t, j)).unwrap();
        assert_eq!(turns, vec![0.0; 3]);
    }
}
