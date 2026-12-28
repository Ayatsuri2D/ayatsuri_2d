//! Mutually exclusive part switching (`pose3.json`).
//!
//! Resolves part IDs once at load time so initialization and per-frame fading
//! allocate nothing.

use ayatsuri_format::model::Model;

const EPS: f32 = 0.001;
const MAX_DT: f32 = 0.25;

struct Entry {
    part: usize,
    links: Vec<usize>,
}

struct Group {
    entries: Vec<Entry>,
    /// Index into `entries` of the part most recently selected as active.
    last_active: usize,
    /// Snapshot of each entry's opacity after the last `init` or `step`, used
    /// to detect when an external caller (e.g. a motion) raises another part.
    last_opacity: Vec<f32>,
}

pub struct Pose {
    fade_in_time: f32,
    groups: Vec<Group>,
}

impl Pose {
    /// Resolve the model's pose rig into part indices. Unknown IDs and empty
    /// groups are dropped rather than failing the load.
    pub fn new(model: &Model) -> Option<Self> {
        let rig = model.pose.as_ref()?;
        let find = |id: &str| model.parts.iter().position(|p| p.id == id);
        let mut groups = Vec::with_capacity(rig.groups.len());
        for g in &rig.groups {
            let mut entries = Vec::with_capacity(g.parts.len());
            for p in &g.parts {
                let Some(part) = find(&p.id) else { continue };
                let links = p.link.iter().filter_map(|l| find(l)).collect();
                entries.push(Entry { part, links });
            }
            if !entries.is_empty() {
                let n = entries.len();
                groups.push(Group { entries, last_active: 0, last_opacity: vec![0.0; n] });
            }
        }
        if groups.is_empty() {
            return None;
        }
        let fade_in_time =
            if rig.fade_in_time.is_finite() { rig.fade_in_time.clamp(0.0, 60.0) } else { 0.5 };
        Some(Self { fade_in_time, groups })
    }

    /// Enforce mutual exclusion at load: pick the first visible part in each
    /// group (or entry 0 if all are hidden), set it to 1.0 and the rest to
    /// 0.0, and mirror each entry's opacity to its linked parts.
    pub fn init(&mut self, part_user_opacity: &mut [f32]) {
        for g in &mut self.groups {
            let active = g
                .entries
                .iter()
                .position(|e| part_user_opacity.get(e.part).copied().unwrap_or(0.0) > EPS)
                .unwrap_or(0);
            g.last_active = active;
            for (ei, e) in g.entries.iter().enumerate() {
                let opacity = if ei == active { 1.0 } else { 0.0 };
                if let Some(slot) = part_user_opacity.get_mut(e.part) {
                    *slot = opacity;
                }
                if let Some(prev) = g.last_opacity.get_mut(ei) {
                    *prev = opacity;
                }
                for &link in &e.links {
                    if let Some(slot) = part_user_opacity.get_mut(link) {
                        *slot = opacity;
                    }
                }
            }
        }
    }

    /// Advance pose cross-fading by `dt` seconds. Returns true if any part
    /// opacity changed (so the caller re-evaluates and requests a repaint).
    pub fn step(&mut self, dt: f32, part_user_opacity: &mut [f32]) -> bool {
        let dt = dt.clamp(0.0, MAX_DT);
        let mut any_changed = false;
        let fade = self.fade_in_time;

        for g in &mut self.groups {
            let mut active: Option<usize> = None;
            // Prefer a part other than `last_active` if an external caller just
            // raised it above EPS.
            for (ei, e) in g.entries.iter().enumerate() {
                let cur = part_user_opacity.get(e.part).copied().unwrap_or(0.0);
                let prev = g.last_opacity.get(ei).copied().unwrap_or(0.0);
                if ei != g.last_active && cur > EPS && cur > prev + EPS {
                    active = Some(ei);
                    break;
                }
            }
            // Otherwise keep `last_active` if it is still visible, or fall back
            // to the first visible part (or `last_active` if all are 0).
            if active.is_none() {
                if let Some(e) = g.entries.get(g.last_active)
                    && part_user_opacity.get(e.part).copied().unwrap_or(0.0) > EPS
                {
                    active = Some(g.last_active);
                } else {
                    active = g
                        .entries
                        .iter()
                        .position(|e| part_user_opacity.get(e.part).copied().unwrap_or(0.0) > EPS)
                        .or(Some(g.last_active.min(g.entries.len().saturating_sub(1))));
                }
            }
            let Some(active_idx) = active else { continue };
            g.last_active = active_idx;

            let Some(active_entry) = g.entries.get(active_idx) else { continue };
            let cur_active = part_user_opacity.get(active_entry.part).copied().unwrap_or(0.0);
            let next_active =
                if fade <= 1e-4 { 1.0 } else { (cur_active + dt / fade).clamp(0.0, 1.0) };

            // Cross-fade inactive parts out so composite opacity stays <= 0.99
            // (matching the published Cubism Pose fade behaviour).
            for (ei, e) in g.entries.iter().enumerate() {
                let cur = part_user_opacity.get(e.part).copied().unwrap_or(0.0);
                let next = if ei == active_idx {
                    next_active
                } else if next_active >= 1.0 || fade <= 1e-4 || cur <= 0.0 {
                    0.0
                } else {
                    // Keep 1 - (1 - next_active) * (1 - other) <= 0.99.
                    let denom = (1.0 - next_active).max(1e-6);
                    let max_other = (1.0 - (1.0 - 0.99) / denom).clamp(0.0, 1.0);
                    let faded = (cur - dt / fade).max(0.0).min(max_other);
                    if faded < EPS { 0.0 } else { faded }
                };
                if (next - cur).abs() > 1e-6 {
                    any_changed = true;
                }
                if let Some(slot) = part_user_opacity.get_mut(e.part) {
                    *slot = next;
                }
                if let Some(prev) = g.last_opacity.get_mut(ei) {
                    *prev = next;
                }
                for &link in &e.links {
                    let link_cur = part_user_opacity.get(link).copied().unwrap_or(0.0);
                    if (next - link_cur).abs() > 1e-6 {
                        any_changed = true;
                    }
                    if let Some(slot) = part_user_opacity.get_mut(link) {
                        *slot = next;
                    }
                }
            }
        }
        any_changed
    }
}

#[cfg(test)]
mod tests {
    use ayatsuri_format::model::{Binding, Model, Part, PoseGroup, PosePart, PoseRig};

    fn make_part(id: &str) -> Part {
        Part {
            id: id.into(),
            parent_part: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            draw_orders: vec![500.0],
            offscreen: None,
            blend_shapes: Vec::new(),
        }
    }

    fn arm_model(fade_in_time: f32) -> Model {
        let mut m = Model::new();
        m.parts.push(make_part("PartArmA"));
        m.parts.push(make_part("PartArmB"));
        m.parts.push(make_part("PartHandA"));
        m.pose = Some(PoseRig {
            fade_in_time,
            groups: vec![PoseGroup {
                parts: vec![
                    PosePart { id: "PartArmA".into(), link: vec!["PartHandA".into()] },
                    PosePart { id: "PartArmB".into(), link: Vec::new() },
                ],
            }],
        });
        m
    }

    #[test]
    fn init_hides_second_arm_and_syncs_links() {
        let mut p = crate::Puppet::new(arm_model(0.5));
        p.update();
        assert_eq!(p.part_user_opacity(0), 1.0);
        assert_eq!(p.part_user_opacity(1), 0.0);
        assert_eq!(p.part_user_opacity(2), 1.0);
    }

    #[test]
    fn step_switches_arms_smoothly_and_updates_links() {
        let mut p = crate::Puppet::new(arm_model(0.2));
        // Motion turns PartArmB on; fade in over 0.2s.
        p.set_part_opacity(1, 0.2);
        assert!(p.step_pose(0.05));
        let a_mid = p.part_user_opacity(0);
        let b_mid = p.part_user_opacity(1);
        assert!(b_mid > 0.2 && b_mid < 1.0, "expected mid fade on B, got {b_mid}");
        assert!(a_mid < 1.0, "expected A fading down, got {a_mid}");
        assert_eq!(p.part_user_opacity(2), a_mid, "link follows A");

        for _ in 0..20 {
            p.step_pose(0.02);
        }
        assert_eq!(p.part_user_opacity(0), 0.0);
        assert_eq!(p.part_user_opacity(1), 1.0);
        assert_eq!(p.part_user_opacity(2), 0.0);
        assert!(!p.step_pose(1.0 / 60.0), "settled pose reports no change");
    }

    #[test]
    fn unknown_part_ids_and_empty_groups_are_ignored() {
        let mut m = Model::new();
        m.parts.push(make_part("Real"));
        m.pose = Some(PoseRig {
            fade_in_time: f32::NAN,
            groups: vec![
                PoseGroup { parts: Vec::new() },
                PoseGroup {
                    parts: vec![PosePart { id: "Ghost".into(), link: vec!["Nope".into()] }],
                },
                PoseGroup {
                    parts: vec![PosePart { id: "Real".into(), link: vec!["Missing".into()] }],
                },
            ],
        });
        let mut p = crate::Puppet::new(m);
        assert!(p.has_pose());
        assert_eq!(p.part_user_opacity(0), 1.0);
        let _ = p.step_pose(1.0 / 60.0);
    }
}
