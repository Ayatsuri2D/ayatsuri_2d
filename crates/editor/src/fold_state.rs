// Which rows are folded in the Deformer, Parts, Parameter and Bones
// palettes, per model file, so a big rig opens the way it was left (#90).
// Kept in the app (`fold-state.json` in the config folder), not in the
// .aom: folding is how one person looks at a model, not part of it.
// Rows are kept by ID or folder name, never by index, since deformer
// indices change whenever the tree re-sorts.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The folded rows of one model.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Folds {
    /// Folded deformers, by ID.
    pub deformers: Vec<String>,
    /// Folded parts, by ID.
    pub parts: Vec<String>,
    /// Closed parameter folders, by name.
    pub param_folders: Vec<String>,
    /// Closed bone folders, by name.
    pub bone_folders: Vec<String>,
}

/// Folds of the files opened most recently, newest first.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Store {
    pub files: Vec<Entry>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    pub file: String,
    pub folds: Folds,
}

/// Files remembered; the oldest drop off past this.
const KEEP: usize = 100;

/// The same file however it was reached (relative path, symlink).
pub fn key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

impl Store {
    pub fn get(&self, file: &str) -> Option<&Folds> {
        self.files.iter().find(|e| e.file == file).map(|e| &e.folds)
    }

    /// Keep `folds` for `file`, moving it to the front. A file with
    /// nothing folded is dropped instead.
    pub fn put(&mut self, file: &str, folds: Folds) {
        self.files.retain(|e| e.file != file);
        if folds != Folds::default() {
            self.files.insert(0, Entry { file: file.to_string(), folds });
            self.files.truncate(KEEP);
        }
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn load() -> Self {
        path().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&path().ok_or("no config folder")?)
    }
}

pub fn path() -> Option<PathBuf> {
    Some(ayatsuri_update::config_dir()?.join("fold-state.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folds(d: &str) -> Folds {
        Folds { deformers: vec![d.into()], ..Folds::default() }
    }

    #[test]
    fn folds_come_back_per_file_newest_first_and_nothing_folded_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("ayatsuri-folds-{}", std::process::id()));
        let file = dir.join("fold-state.json");
        let mut s = Store::default();
        s.put("a.aom", folds("Hair"));
        s.put("b.aom", folds("Face"));
        s.put("a.aom", folds("Body"));
        s.save_to(&file).unwrap();
        let back = Store::load_from(&file);
        assert_eq!(back.files[0].file, "a.aom");
        assert_eq!(back.get("a.aom"), Some(&folds("Body")));
        assert_eq!(back.get("b.aom"), Some(&folds("Face")));
        let mut back = back;
        back.put("b.aom", Folds::default());
        assert_eq!(back.get("b.aom"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_newest_files_are_kept() {
        let mut s = Store::default();
        for i in 0..KEEP + 5 {
            s.put(&format!("{i}.aom"), folds("W"));
        }
        assert_eq!(s.files.len(), KEEP);
        assert!(s.get("0.aom").is_none());
        assert!(s.get(&format!("{}.aom", KEEP + 4)).is_some());
    }
}
