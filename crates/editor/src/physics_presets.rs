// Physics presets of your own, as in Cubism's Physics Settings: an input
// preset keeps a group's inputs and their normalization, a pendulum preset
// keeps its chain (each node's place, mobility, delay, acceleration and
// radius). Both live in one file, `physics-presets.json` in the config
// folder, so they carry over to every model.

use std::path::{Path, PathBuf};

use ayatsuri_format::model::{PhysicsGroup, PhysicsInput, PhysicsNode, PhysicsRange};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Presets {
    pub inputs: Vec<InputPreset>,
    pub pendulums: Vec<PendulumPreset>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct InputPreset {
    pub name: String,
    pub inputs: Vec<PhysicsInput>,
    pub norm_position: PhysicsRange,
    pub norm_angle: PhysicsRange,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct PendulumPreset {
    pub name: String,
    pub nodes: Vec<PhysicsNode>,
}

/// Which list a preset belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Input,
    Pendulum,
}

/// Whether two values come out the same once written: the physics types
/// have no `PartialEq`, and a preset is kept as what it writes anyway.
pub fn same<T: Serialize>(a: &T, b: &T) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

impl InputPreset {
    /// Whether the group holds just what this preset would put on it.
    pub fn matches(&self, g: &PhysicsGroup) -> bool {
        same(&self.inputs, &g.inputs)
            && same(&self.norm_position, &g.norm_position)
            && same(&self.norm_angle, &g.norm_angle)
    }

    pub fn from_group(name: &str, g: &PhysicsGroup) -> Self {
        Self {
            name: name.to_string(),
            inputs: g.inputs.clone(),
            norm_position: g.norm_position,
            norm_angle: g.norm_angle,
        }
    }

    pub fn apply(&self, g: &mut PhysicsGroup) {
        g.inputs = self.inputs.clone();
        g.norm_position = self.norm_position;
        g.norm_angle = self.norm_angle;
    }
}

impl PendulumPreset {
    /// Whether the group's chain is just this preset's.
    pub fn matches(&self, g: &PhysicsGroup) -> bool {
        same(&self.nodes, &g.nodes)
    }

    pub fn from_group(name: &str, g: &PhysicsGroup) -> Self {
        Self { name: name.to_string(), nodes: g.nodes.clone() }
    }

    pub fn apply(&self, g: &mut PhysicsGroup) {
        if self.nodes.is_empty() {
            return;
        }
        g.nodes = self.nodes.clone();
        // outputs reading a node the shorter chain lacks move to its tip
        let last = (g.nodes.len() - 1) as u32;
        for o in &mut g.outputs {
            o.vertex = o.vertex.min(last);
        }
    }
}

impl Presets {
    pub fn names(&self, kind: Kind) -> Vec<String> {
        match kind {
            Kind::Input => self.inputs.iter().map(|p| p.name.clone()).collect(),
            Kind::Pendulum => self.pendulums.iter().map(|p| p.name.clone()).collect(),
        }
    }

    /// Save the group's settings under `name`, replacing a preset of the
    /// same name. Returns its index.
    pub fn put(&mut self, kind: Kind, name: &str, g: &PhysicsGroup) -> usize {
        match kind {
            Kind::Input => upsert(&mut self.inputs, InputPreset::from_group(name, g), |p| &p.name),
            Kind::Pendulum => {
                upsert(&mut self.pendulums, PendulumPreset::from_group(name, g), |p| &p.name)
            }
        }
    }

    pub fn rename(&mut self, kind: Kind, i: usize, name: &str) {
        match kind {
            Kind::Input => {
                if let Some(p) = self.inputs.get_mut(i) {
                    p.name = name.to_string();
                }
            }
            Kind::Pendulum => {
                if let Some(p) = self.pendulums.get_mut(i) {
                    p.name = name.to_string();
                }
            }
        }
    }

    pub fn remove(&mut self, kind: Kind, i: usize) {
        match kind {
            Kind::Input if i < self.inputs.len() => {
                self.inputs.remove(i);
            }
            Kind::Pendulum if i < self.pendulums.len() => {
                self.pendulums.remove(i);
            }
            _ => {}
        }
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("physics presets {}: {e}", path.display());
            Self::default()
        })
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn load() -> Self {
        path().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&path().ok_or("no config folder")?)
    }
}

fn upsert<T>(list: &mut Vec<T>, item: T, name: impl Fn(&T) -> &String) -> usize {
    if let Some(i) = list.iter().position(|p| name(p) == name(&item))
        && let Some(slot) = list.get_mut(i)
    {
        *slot = item;
        i
    } else {
        list.push(item);
        list.len() - 1
    }
}

pub fn path() -> Option<PathBuf> {
    Some(ayatsuri_update::config_dir()?.join("physics-presets.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::model::{PhysicsIo, PhysicsOutput};

    fn group(nodes: usize) -> PhysicsGroup {
        let node = |y: f32| PhysicsNode {
            x: 0.0,
            y,
            mobility: 0.9,
            delay: 0.8,
            acceleration: 1.5,
            radius: 3.0,
        };
        let range = |a: f32| PhysicsRange { min: -a, default: 0.0, max: a };
        PhysicsGroup {
            id: "PhysicsSetting1".into(),
            name: "Hair".into(),
            inputs: vec![PhysicsInput {
                param: "ParamAngleX".into(),
                weight: 60.0,
                kind: PhysicsIo::X,
                reflect: false,
            }],
            outputs: vec![PhysicsOutput {
                param: "ParamHair".into(),
                vertex: (nodes - 1) as u32,
                scale: 1.0,
                weight: 100.0,
                kind: PhysicsIo::Angle,
                reflect: false,
            }],
            nodes: (0..nodes).map(|i| node(i as f32 * 5.0)).collect(),
            norm_position: range(10.0),
            norm_angle: range(10.0),
        }
    }

    #[test]
    fn presets_round_trip_through_the_file() {
        let dir =
            std::env::temp_dir().join(format!("ayatsuri-phys-presets-{}", std::process::id()));
        let file = dir.join("physics-presets.json");
        let mut p = Presets::default();
        let g = group(3);
        assert_eq!(p.put(Kind::Pendulum, "Long hair", &g), 0);
        assert_eq!(p.put(Kind::Input, "Head", &g), 0);
        // the same name overwrites
        assert_eq!(p.put(Kind::Pendulum, "Long hair", &group(4)), 0);
        assert_eq!(p.pendulums[0].nodes.len(), 4);
        p.rename(Kind::Input, 0, "Head sway");
        p.save_to(&file).unwrap();
        let back = Presets::load_from(&file);
        assert_eq!(back.names(Kind::Input), vec!["Head sway"]);
        assert_eq!(back.names(Kind::Pendulum), vec!["Long hair"]);
        assert_eq!(back.inputs[0].norm_position.max, 10.0);
        let mut back = back;
        back.remove(Kind::Pendulum, 0);
        assert!(back.pendulums.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shorter_chain_keeps_outputs_on_a_node() {
        let mut g = group(4);
        PendulumPreset::from_group("short", &group(2)).apply(&mut g);
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.outputs[0].vertex, 1);
        let mut h = group(2);
        h.inputs.clear();
        InputPreset::from_group("in", &group(2)).apply(&mut h);
        assert_eq!(h.inputs.len(), 1);
    }

    #[test]
    fn a_preset_matches_the_group_it_came_from_until_the_group_changes() {
        let mut g = group(3);
        let pend = PendulumPreset::from_group("hair", &g);
        let input = InputPreset::from_group("head", &g);
        assert!(pend.matches(&g));
        assert!(input.matches(&g));
        g.nodes[1].delay = 0.5;
        assert!(!pend.matches(&g));
        assert!(input.matches(&g));
    }
}
