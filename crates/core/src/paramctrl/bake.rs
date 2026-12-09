//! Baking a scene's following into parameter keys.

use ayatsuri_format::paramctrl as pc;
use ayatsuri_format::{Animation, CurveTarget, Interp, Key};

use super::{plain_values, track};
use crate::Puppet;

/// Keys from `values` (one per frame), leaving out each key a straight
/// line between its neighbours already passes within `eps`.
fn thin_keys(values: &[f32], fps: f32, eps: f32) -> Vec<Key> {
    let key = |f: usize, v: f32| Key { time: f as f32 / fps, value: v, interp: Interp::Linear };
    let mut out: Vec<(usize, f32)> = Vec::new();
    let n = values.len();
    for (f, &v) in values.iter().enumerate() {
        let last = f + 1 == n;
        if let (Some(&(f0, v0)), Some(&v1)) = (out.last(), values.get(f + 1))
            && !last
        {
            let u = (f - f0) as f32 / (f + 1 - f0) as f32;
            let on_line = v0 + (v1 - v0) * u;
            // every frame skipped since the last key must stay on the line too
            let fits = (f0 + 1..=f).all(|k| {
                let uk = (k - f0) as f32 / (f + 1 - f0) as f32;
                values.get(k).is_some_and(|&vk| (vk - (v0 + (v1 - v0) * uk)).abs() <= eps)
            });
            if (v - on_line).abs() <= eps && fits {
                continue;
            }
        }
        out.push((f, v));
    }
    out.into_iter().map(|(f, v)| key(f, v)).collect()
}

/// Bake the scene's following into parameter keys: every frame is posed
/// from its keys, followed, and each parameter following moved gets keys
/// that play it back; then the controllers and their weight curves go.
pub fn bake(scratch: &mut Puppet, anim: &Animation) -> Animation {
    let fps = if anim.fps > 0.0 { anim.fps } else { 30.0 };
    let frames = (anim.duration.max(0.0) * fps).round() as usize + 1;
    let model = scratch.model().clone();
    let n = model.parameters.len();
    let mut per_param: Vec<Vec<f32>> = vec![Vec::with_capacity(frames); n];
    let mut moved = vec![false; n];
    for f in 0..frames {
        let t = f as f32 / fps;
        let plain = plain_values(&model, anim, t);
        for (i, v) in plain.iter().enumerate() {
            scratch.set_value(i, *v);
        }
        let changed = track(scratch, anim, t);
        for (i, col) in per_param.iter_mut().enumerate() {
            col.push(scratch.value(i));
        }
        for (i, _) in changed {
            if let Some(m) = moved.get_mut(i) {
                *m = true;
            }
        }
    }
    let mut out = anim.clone();
    for (i, p) in model.parameters.iter().enumerate() {
        if !moved.get(i).copied().unwrap_or(false) {
            continue;
        }
        let Some(values) = per_param.get(i) else { continue };
        let eps = 0.1f32.powi(p.decimals.clamp(0, 6)) * 0.5;
        let keys = thin_keys(values, fps, eps);
        if let Some(c) = crate::anim::curve_mut(&mut out, CurveTarget::Parameter, &p.id) {
            c.keys = keys;
        }
    }
    out.controllers.clear();
    out.controller_units.clear();
    out.curves.retain(|c| !pc::is_weight_curve(c));
    out
}
