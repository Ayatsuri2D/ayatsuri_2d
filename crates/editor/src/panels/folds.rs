// Palette folds kept per model file (#90): put back when a model opens,
// written out whenever they change. See `crate::fold_state`.

use std::collections::HashSet;
use std::path::PathBuf;

use super::EditorUi;
use crate::fold_state::{Folds, Store, key};

/// What the editor keeps between frames to remember folds.
#[derive(Default)]
pub(super) struct FoldMemory {
    /// The model file the folds belong to; None for a model never saved.
    file: Option<PathBuf>,
    /// The folds as last written (or put back), to spot a change.
    last: Option<Folds>,
    store: Option<Store>,
}

impl EditorUi {
    /// The folds as the palettes show them now, by ID and name.
    fn current_folds(&self) -> Option<Folds> {
        let s = self.session.as_ref()?;
        let model = s.puppet.model();
        let ids = |set: &HashSet<usize>, id: &dyn Fn(usize) -> Option<String>| {
            let mut v: Vec<String> = set.iter().filter_map(|&i| id(i)).collect();
            v.sort();
            v
        };
        Some(Folds {
            deformers: ids(&self.def_collapsed, &|i| model.deformers.get(i).map(|d| d.id.clone())),
            parts: ids(&self.part_collapsed, &|i| model.parts.get(i).map(|p| p.id.clone())),
            param_folders: s.groups.iter().filter(|g| !g.open).map(|g| g.name.clone()).collect(),
            bone_folders: s
                .bone_folders
                .iter()
                .filter(|f| !f.open)
                .map(|f| f.name.clone())
                .collect(),
        })
    }

    /// A model has just opened from `opened`: fold its rows as they were
    /// left. A recovered copy has no file of its own and starts unfolded.
    pub(super) fn restore_folds(&mut self, opened: Option<PathBuf>) {
        self.def_collapsed.clear();
        self.part_collapsed.clear();
        let Some(s) = &mut self.session else { return };
        self.folds.file = s.aom_path.clone().or(opened);
        let store = self.folds.store.get_or_insert_with(Store::load);
        let saved = self.folds.file.as_deref().and_then(|f| store.get(&key(f))).cloned();
        if let Some(f) = &saved {
            let model = s.puppet.model();
            let has = |list: &[String], id: &str| list.iter().any(|x| x == id);
            self.def_collapsed = model
                .deformers
                .iter()
                .enumerate()
                .filter(|(_, d)| has(&f.deformers, &d.id))
                .map(|(i, _)| i)
                .collect();
            self.part_collapsed = model
                .parts
                .iter()
                .enumerate()
                .filter(|(_, p)| has(&f.parts, &p.id))
                .map(|(i, _)| i)
                .collect();
            for g in &mut s.groups {
                g.open = !has(&f.param_folders, &g.name);
            }
            for b in &mut s.bone_folders {
                b.open = !has(&f.bone_folders, &b.name);
            }
        }
        self.folds.last = self.current_folds();
    }

    /// Once a frame: write the folds out when they changed. A model saved
    /// under a new name takes its folds along.
    pub(super) fn keep_folds(&mut self) {
        let Some(s) = &self.session else {
            self.folds.file = None;
            self.folds.last = None;
            return;
        };
        if s.aom_path.is_some() && s.aom_path != self.folds.file {
            self.folds.file = s.aom_path.clone();
            self.folds.last = None;
        }
        let Some(file) = self.folds.file.clone() else { return };
        let now = self.current_folds();
        if now == self.folds.last {
            return;
        }
        if let Some(folds) = now.clone() {
            let store = self.folds.store.get_or_insert_with(Store::load);
            store.put(&key(&file), folds);
            if let Err(e) = store.save() {
                log::warn!("palette folds: {e}");
            }
        }
        self.folds.last = now;
    }
}
