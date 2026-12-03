//! Bake Animation from Physics: run the pendulum rig over a scene the way
//! playback does, then write the chosen physics outputs into the scene as
//! ordinary keys.
//!
//! The scene's own curves drive the inputs on every frame at its frame
//! rate, from its start. Before the first recorded frame the rig settles at
//! the scene's first pose, and a looping scene plays round once first, so
//! its start already carries the swing its end leaves (Cubism animates the
//! range twice for the same reason). The outputs then become either a key
//! on every frame or a few bezier keys fitted within a tolerance: one key
//! at each turn of a swing, more only where the curve strays.

use ayatsuri_format::model::Model;
use ayatsuri_format::{Animation, CurveTarget, Interp, Key};

use crate::anim;
use crate::physics::Physics;

/// Seconds the rig hangs at the scene's first pose before anything is
/// recorded, so the first frame does not start mid-drop.
pub const WARM_UP: f32 = 3.0;

/// The default fitting tolerance, as a fraction of a parameter's range.
pub const TOLERANCE: f32 = 0.005;

/// How the simulated values become keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyMode {
    /// Bezier keys at the turns of each swing and wherever else the curve
    /// would stray further than this fraction of the parameter's range.
    Curves { tolerance: f32 },
    /// One linear key per frame: exact, but heavy to edit afterwards.
    EveryFrame,
}

/// What to bake.
#[derive(Clone, Debug)]
pub struct BakeOptions {
    /// Output parameter ids to bake.
    pub params: Vec<String>,
    /// First and last frame to key, inclusive, at the scene's frame rate.
    pub frames: (u32, u32),
    pub keys: KeyMode,
}

/// The rig's output parameters, group by group, for the bake dialog:
/// each group's name and the parameter ids its outputs drive, in order and
/// without repeats. Ids the model does not have are left out.
pub fn outputs(model: &Model) -> Vec<(String, Vec<String>)> {
    let Some(rig) = &model.physics else { return Vec::new() };
    rig.groups
        .iter()
        .map(|g| {
            let mut ids: Vec<String> = Vec::new();
            for o in &g.outputs {
                if !ids.contains(&o.param) && model.parameters.iter().any(|p| p.id == o.param) {
                    ids.push(o.param.clone());
                }
            }
            let name = if g.name.is_empty() { g.id.clone() } else { g.name.clone() };
            (name, ids)
        })
        .filter(|(_, ids)| !ids.is_empty())
        .collect()
}

/// The last frame of a scene at its own rate.
pub fn last_frame(scene: &Animation) -> u32 {
    (scene.duration.max(0.0) * scene.fps.max(1.0)).round() as u32
}

/// Run the rig over `scene` and return, for each parameter index in
/// `params`, its value on every frame from `first` to `last` inclusive.
/// The baked parameters' own curves are not played (their keys are about
/// to be replaced); parameters baked into the scene before stay on their
/// keys, as they do in playback. Without a rig every list is empty.
pub fn simulate(
    model: &Model,
    scene: &Animation,
    params: &[usize],
    first: u32,
    last: u32,
) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); params.len()];
    let Some(mut ph) = Physics::new(model) else { return out };
    let index = |id: &str| model.parameters.iter().position(|p| p.id == id);
    let meta: Vec<(f32, f32, f32)> =
        model.parameters.iter().map(|p| (p.min, p.max, p.default)).collect();
    let meta_of = |k: usize| meta.get(k).copied().unwrap_or((0.0, 1.0, 0.0));
    let posed: Vec<(usize, &ayatsuri_format::Curve)> = scene
        .curves
        .iter()
        .filter(|c| c.target == CurveTarget::Parameter)
        .filter_map(|c| index(&c.id).map(|pi| (pi, c)))
        .filter(|(pi, _)| !params.contains(pi))
        .collect();
    let held: Vec<usize> = scene
        .physics_baked
        .iter()
        .filter_map(|id| index(id))
        .filter(|pi| !params.contains(pi))
        .collect();
    ph.hold(&held);
    let mut values: Vec<f32> = model.parameters.iter().map(|p| p.default).collect();
    let pose = |values: &mut [f32], t: f32| {
        for (pi, c) in &posed {
            if let (Some(v), Some(slot)) = (anim::sample(scene, c, t), values.get_mut(*pi)) {
                *slot = v;
            }
        }
    };
    let fps = scene.fps.max(1.0);
    let dt = 1.0 / fps;
    pose(&mut values, 0.0);
    for _ in 0..(WARM_UP * fps).ceil() as u32 {
        ph.step(dt, &mut values, meta_of);
    }
    if scene.looped {
        for f in 0..last_frame(scene) {
            pose(&mut values, f as f32 / fps);
            ph.step(dt, &mut values, meta_of);
        }
    }
    let first = first.min(last);
    for list in &mut out {
        list.reserve((last - first + 1) as usize);
    }
    for f in 0..=last {
        pose(&mut values, f as f32 / fps);
        ph.step(dt, &mut values, meta_of);
        if f >= first {
            for (list, pi) in out.iter_mut().zip(params) {
                list.push(values.get(*pi).copied().unwrap_or(0.0));
            }
        }
    }
    out
}

/// One linear key per value, the first on frame `first`.
pub fn every_frame(values: &[f32], first: u32, fps: f32) -> Vec<Key> {
    let fps = fps.max(1.0);
    values
        .iter()
        .enumerate()
        .map(|(i, &value)| Key {
            time: (first as usize + i) as f32 / fps,
            value,
            interp: Interp::Linear,
        })
        .collect()
}

/// Bezier keys through `values` (one per frame, the first on frame
/// `first`) that stay within `tolerance` of every one of them. Keys go on
/// the ends and on each turn of a swing bigger than the tolerance, with
/// flat handles there; a segment that still strays too far is split at
/// its worst frame until none does. Handles sit at a third of their
/// segment in time, so the keys also play right with restricted beziers.
pub fn fit_curve(values: &[f32], first: u32, fps: f32, tolerance: f32) -> Vec<Key> {
    let n = values.len();
    if n <= 2 {
        return every_frame(values, first, fps);
    }
    let fps = fps.max(1.0);
    let tol = tolerance.max(1e-6);
    let v = |i: usize| values.get(i).copied().unwrap_or(0.0);
    let time = |i: usize| (first as usize + i) as f32 / fps;
    let turns = |i: usize| {
        if i == 0 || i + 1 >= n {
            return false;
        }
        let (a, b) = (v(i) - v(i - 1), v(i + 1) - v(i));
        (a > 0.0 && b <= 0.0) || (a < 0.0 && b >= 0.0)
    };
    // the slope at a frame in value per second: flat at a turn, else the
    // central difference (one-sided at the ends)
    let slope = |i: usize| {
        if turns(i) {
            0.0
        } else if i == 0 {
            (v(1) - v(0)) * fps
        } else if i + 1 >= n {
            (v(i) - v(i - 1)) * fps
        } else {
            (v(i + 1) - v(i - 1)) * fps * 0.5
        }
    };
    let key = |a: usize, b: usize| {
        let span = (b - a) as f32 / fps;
        Key {
            time: time(a),
            value: v(a),
            interp: Interp::Bezier {
                out: (span / 3.0, slope(a) * span / 3.0),
                into: (-span / 3.0, -slope(b) * span / 3.0),
            },
        }
    };
    let mut at = vec![0usize];
    for i in 1..n - 1 {
        let last = at.last().copied().unwrap_or(0);
        if turns(i) && (v(i) - v(last)).abs() > tol {
            at.push(i);
        }
    }
    at.push(n - 1);
    // split any segment that strays, worst frame first
    let mut done = Vec::with_capacity(at.len());
    let mut todo: Vec<(usize, usize)> =
        at.iter().copied().zip(at.iter().copied().skip(1)).rev().collect();
    while let Some((a, b)) = todo.pop() {
        let (k0, k1) = (key(a, b), Key { time: time(b), value: v(b), interp: Interp::Linear });
        let mut worst = (0.0f32, a);
        for i in a + 1..b {
            let err = (anim::segment(&k0, &k1, time(i), false) - v(i)).abs();
            if err > worst.0 {
                worst = (err, i);
            }
        }
        if worst.0 > tol && worst.1 > a {
            todo.push((worst.1, b));
            todo.push((a, worst.1));
        } else {
            done.push(k0);
        }
    }
    done.push(Key { time: time(n - 1), value: v(n - 1), interp: Interp::Linear });
    done
}

/// The scene with the chosen physics outputs baked in: their keys inside
/// the frame range replaced by the simulated motion, keys outside it kept,
/// and each baked id added to the scene's `physics_baked` so playback
/// leaves it to its keys.
pub fn bake(model: &Model, scene: &Animation, opts: &BakeOptions) -> Animation {
    let fps = scene.fps.max(1.0);
    let last = opts.frames.1.min(last_frame(scene));
    let first = opts.frames.0.min(last);
    let ids: Vec<(usize, &str)> = opts
        .params
        .iter()
        .filter_map(|id| {
            model.parameters.iter().position(|p| p.id == *id).map(|pi| (pi, id.as_str()))
        })
        .collect();
    let indices: Vec<usize> = ids.iter().map(|(pi, _)| *pi).collect();
    let sims = simulate(model, scene, &indices, first, last);
    let mut out = scene.clone();
    let (lo, hi) = ((first as f32 - 0.5) / fps, (last as f32 + 0.5) / fps);
    for ((pi, id), values) in ids.into_iter().zip(sims) {
        if values.is_empty() {
            continue;
        }
        let range = model.parameters.get(pi).map_or(1.0, |p| (p.max - p.min).abs()).max(1e-6);
        let keys = match opts.keys {
            KeyMode::Curves { tolerance } => fit_curve(&values, first, fps, tolerance * range),
            KeyMode::EveryFrame => every_frame(&values, first, fps),
        };
        if let Some(c) = anim::curve_mut(&mut out, CurveTarget::Parameter, id) {
            c.keys.retain(|k| k.time < lo || k.time > hi);
            let at = c.keys.partition_point(|k| k.time < lo);
            c.keys.splice(at..at, keys);
        }
        if !out.physics_baked.iter().any(|b| b == id) {
            out.physics_baked.push(id.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::Curve;
    use ayatsuri_format::model::{
        Parameter, PhysicsGroup, PhysicsInput, PhysicsIo, PhysicsNode, PhysicsOutput, PhysicsRange,
        PhysicsRig,
    };

    /// A one-strand pendulum: head tilt in, hair swing out.
    fn rig() -> Model {
        let mut m = Model::new();
        for (id, lim) in [("ParamAngleZ", 30.0), ("ParamHair", 1.0)] {
            m.parameters.push(Parameter {
                id: id.into(),
                min: -lim,
                max: lim,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape: false,
            });
        }
        let node = |y: f32| PhysicsNode {
            x: 0.0,
            y,
            mobility: 0.95,
            delay: 0.9,
            acceleration: 1.5,
            radius: 0.0,
        };
        m.physics = Some(PhysicsRig {
            fps: 0.0,
            gravity_x: 0.0,
            gravity_y: -1.0,
            wind_x: 0.0,
            wind_y: 0.0,
            groups: vec![PhysicsGroup {
                id: "PhysicsSetting1".into(),
                name: "Hair".into(),
                inputs: vec![PhysicsInput {
                    param: "ParamAngleZ".into(),
                    weight: 100.0,
                    kind: PhysicsIo::Angle,
                    reflect: false,
                }],
                outputs: vec![PhysicsOutput {
                    param: "ParamHair".into(),
                    vertex: 1,
                    scale: 1.0,
                    weight: 100.0,
                    kind: PhysicsIo::Angle,
                    reflect: false,
                }],
                nodes: vec![node(0.0), node(10.0)],
                norm_position: PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
                norm_angle: PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
            }],
        });
        m
    }

    /// Four seconds at 30 fps: the head snaps one way, the other, and back,
    /// then holds while the hair swings out.
    fn scene() -> Animation {
        let k = |time: f32, value: f32| Key { time, value, interp: Interp::Linear };
        Animation {
            name: "shake".into(),
            fps: 30.0,
            duration: 4.0,
            curves: vec![Curve {
                target: CurveTarget::Parameter,
                id: "ParamAngleZ".into(),
                keys: vec![k(0.0, 0.0), k(0.3, 30.0), k(0.6, -30.0), k(0.9, 0.0)],
                ..Curve::default()
            }],
            ..Animation::default()
        }
    }

    fn opts(keys: KeyMode) -> BakeOptions {
        BakeOptions { params: vec!["ParamHair".into()], frames: (0, 120), keys }
    }

    fn hair(a: &Animation) -> &Curve {
        anim::param_curve(a, "ParamHair").expect("a hair curve")
    }

    #[test]
    fn the_dialog_lists_each_groups_outputs() {
        assert_eq!(outputs(&rig()), vec![("Hair".to_string(), vec!["ParamHair".to_string()])]);
        assert!(outputs(&Model::new()).is_empty());
    }

    #[test]
    fn fitted_curves_replay_the_swing_within_tolerance_on_far_fewer_keys() {
        let (m, s) = (rig(), scene());
        let sim = simulate(&m, &s, &[1], 0, 120).remove(0);
        assert_eq!(sim.len(), 121);
        let swing = sim.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(swing > 0.05, "the hair barely moved: {swing}");
        let baked = bake(&m, &s, &opts(KeyMode::Curves { tolerance: TOLERANCE }));
        let c = hair(&baked);
        // the tolerance is a fraction of the range, which is 2 here
        let tol = TOLERANCE * 2.0;
        for (f, want) in sim.iter().enumerate() {
            let got = anim::sample(&baked, c, f as f32 / 30.0).unwrap();
            assert!((got - want).abs() <= tol + 1e-5, "frame {f}: {got} vs {want}");
        }
        assert!(c.keys.len() * 4 < sim.len(), "{} keys for {} frames", c.keys.len(), sim.len());
        assert!(c.keys.len() >= 3, "a swing needs its turns keyed");
        assert_eq!(baked.physics_baked, vec!["ParamHair".to_string()]);
        // the head's own keys are untouched
        assert_eq!(anim::param_curve(&baked, "ParamAngleZ"), anim::param_curve(&s, "ParamAngleZ"));
        // restricted beziers play the same keys the same way
        let restricted = Animation { restricted_beziers: true, ..baked.clone() };
        for f in 0..=120 {
            let t = f as f32 / 30.0;
            let a = anim::sample(&baked, c, t).unwrap();
            let b = anim::sample(&restricted, hair(&restricted), t).unwrap();
            assert!((a - b).abs() < 1e-4, "frame {f}");
        }
    }

    #[test]
    fn every_frame_mode_keys_each_frame_exactly() {
        let (m, s) = (rig(), scene());
        let sim = simulate(&m, &s, &[1], 0, 120).remove(0);
        let baked = bake(&m, &s, &opts(KeyMode::EveryFrame));
        let c = hair(&baked);
        assert_eq!(c.keys.len(), 121);
        for (f, (k, want)) in c.keys.iter().zip(&sim).enumerate() {
            assert!((k.time - f as f32 / 30.0).abs() < 1e-6);
            assert_eq!(k.value, *want);
            assert_eq!(k.interp, Interp::Linear);
        }
    }

    #[test]
    fn keys_in_the_range_are_replaced_and_the_rest_kept() {
        let (m, mut s) = (rig(), scene());
        let k = |time: f32, value: f32| Key { time, value, interp: Interp::Auto };
        s.curves.push(Curve {
            target: CurveTarget::Parameter,
            id: "ParamHair".into(),
            keys: vec![k(0.1, 0.5), k(1.5, 0.9), k(3.9, -0.5)],
            ..Curve::default()
        });
        let o = BakeOptions { frames: (30, 90), ..opts(KeyMode::EveryFrame) };
        let baked = bake(&m, &s, &o);
        let c = hair(&baked);
        assert_eq!(c.keys.len(), 2 + 61);
        assert_eq!(c.keys.first().map(|k| k.value), Some(0.5));
        assert_eq!(c.keys.last().map(|k| k.value), Some(-0.5));
        assert!(c.keys.windows(2).all(|w| w[0].time < w[1].time), "keys stay sorted");
        assert!(!c.keys.iter().any(|k| k.value == 0.9), "the key inside the range went");
        // baking again does not list the parameter twice
        let again = bake(&m, &baked, &o);
        assert_eq!(again.physics_baked.len(), 1);
    }

    #[test]
    fn the_first_frame_is_settled() {
        // a scene that starts tilted: without the warm-up the hair would
        // still be falling toward its tilted rest on the first frames
        let (m, mut s) = (rig(), scene());
        if let Some(k) = s.curves[0].keys.first_mut() {
            k.value = 30.0;
        }
        let sim = simulate(&m, &s, &[1], 0, 3).remove(0);
        assert!((sim[0] - sim[3]).abs() < 1e-3, "{sim:?}");
    }
}
