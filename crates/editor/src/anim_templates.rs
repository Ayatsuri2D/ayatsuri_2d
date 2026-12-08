// Animation templates: a run of keys saved from the Timeline under a name
// and put back at the playhead with one click (a blink, a nod, a bounce).
// Keys go by parameter and part id, so a template made on one model plays
// on any other with the same ids. Each is a JSON file in the config
// folder's `anim-templates`; subfolders are read too and shown as groups,
// so a folder of them can be shared as it is. Parameter templates, a
// different thing, are in templates.rs.

use std::path::{Path, PathBuf};

use ayatsuri_format::{CurveTarget, Interp};
use egui::Ui;
use serde::{Deserialize, Serialize};

use crate::i18n::{tr, trf};
use crate::session::Session;
use crate::theme;
use crate::timeline::{Timeline, Transport};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct AnimTemplate {
    pub name: String,
    /// The frame rate of the scene it was saved from. Key times are in
    /// seconds, so a scene at another rate takes them as they are.
    pub fps: f32,
    pub keys: Vec<TemplateKey>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct TemplateKey {
    pub target: CurveTarget,
    pub id: String,
    /// Seconds after the template's earliest key.
    pub time: f32,
    pub value: f32,
    pub interp: Interp,
}

impl AnimTemplate {
    /// From the first key to the last, in seconds.
    pub fn duration(&self) -> f32 {
        self.keys.iter().map(|k| k.time).fold(0.0, f32::max)
    }

    /// How many curves it keys.
    pub fn rows(&self) -> usize {
        let mut seen: Vec<(CurveTarget, &str)> =
            self.keys.iter().map(|k| (k.target, k.id.as_str())).collect();
        seen.sort();
        seen.dedup();
        seen.len()
    }

    /// The keys that have somewhere to go on this model: a parameter or
    /// part it has, or the model's own curves.
    pub fn matching(&self, model: &ayatsuri_format::model::Model) -> usize {
        self.keys
            .iter()
            .filter(|k| match k.target {
                CurveTarget::Parameter => model.parameters.iter().any(|p| p.id == k.id),
                CurveTarget::PartOpacity => model.parts.iter().any(|p| p.id == k.id),
                CurveTarget::Model => true,
            })
            .count()
    }
}

/// A template file as listed: where it is, the subfolder it sits in ("" at
/// the top, "a/b" deeper) and its name, which is the file's.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub group: String,
    pub name: String,
    pub template: AnimTemplate,
}

/// Where animation templates are kept.
pub fn dir() -> Option<PathBuf> {
    Some(ayatsuri_update::config_dir()?.join("anim-templates"))
}

/// Folders nested deeper than this are not read, so a link back up the
/// tree cannot send the listing round forever.
const MAX_DEPTH: usize = 8;

/// The templates under `dir`, subfolders included, sorted by folder then
/// name. A file that won't read is logged and skipped.
pub fn list_in(dir: &Path) -> Vec<Entry> {
    fn walk(root: &Path, at: &Path, depth: usize, out: &mut Vec<Entry>) {
        let Ok(entries) = std::fs::read_dir(at) else { return };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                if depth < MAX_DEPTH {
                    walk(root, &path, depth + 1, out);
                }
                continue;
            }
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("json")) {
                continue;
            }
            let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            let read = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<AnimTemplate>(&t).map_err(|e| e.to_string()));
            let template = match read {
                Ok(t) => t,
                Err(e) => {
                    log::warn!("animation template {}: {e}", path.display());
                    continue;
                }
            };
            let group = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            out.push(Entry { path, group, name, template });
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort_by_key(|e| (e.group.to_lowercase(), e.name.to_lowercase()));
    out
}

/// A name as a file name, trimmed, or why it can't be one.
pub fn check_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the template a name.");
    }
    // the characters Windows refuses, so a shared folder opens everywhere
    if name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("A name cannot hold / \\ : * ? \" < > |");
    }
    if name.starts_with('.') || name.ends_with('.') {
        return Err("A name cannot start or end with a dot.");
    }
    Ok(name.to_string())
}

/// A subfolder as typed ("a/b", either slash, "" for none), each part
/// checked as a name, or why it can't be one.
pub fn check_folder(folder: &str) -> Result<String, &'static str> {
    let parts: Vec<&str> =
        folder.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() >= MAX_DEPTH {
        return Err("That folder is nested too deep.");
    }
    let mut out = Vec::with_capacity(parts.len());
    for p in parts {
        out.push(
            check_name(p).map_err(
                |_| "A folder name cannot hold : * ? \" < > | or start or end with a dot.",
            )?,
        );
    }
    Ok(out.join("/"))
}

/// The file a template of this name is saved as in `dir`.
pub fn path_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

/// Write a template into `dir` under its name, replacing a file of that
/// name.
pub fn save_in(dir: &Path, t: &AnimTemplate) -> Result<PathBuf, String> {
    let name = check_name(&t.name).map_err(|e| tr(e).to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = path_in(dir, &name);
    let text = serde_json::to_string_pretty(t).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Keys picked on the Timeline, waiting for a name.
struct SaveAsk {
    template: AnimTemplate,
    name: String,
    /// The subfolder it goes in, "" for the top.
    folder: String,
    /// A file of that name is there and Save was pressed once: the next
    /// press replaces it.
    overwrite: bool,
    error: Option<String>,
    /// The name field has had the keyboard once; after that it is left
    /// alone so the buttons can take Tab.
    focused: bool,
}

/// The Templates palette: one button per template, and its dialogs.
#[derive(Default)]
pub struct Palette {
    /// None until read, and again after Refresh or a save or delete.
    list: Option<Vec<Entry>>,
    delete_ask: Option<Entry>,
    save: Option<SaveAsk>,
}

impl Palette {
    /// Ask for a name for keys saved from the Timeline.
    pub fn ask_save(&mut self, template: AnimTemplate) {
        self.save = Some(SaveAsk {
            template,
            name: String::new(),
            folder: String::new(),
            overwrite: false,
            error: None,
            focused: false,
        });
    }

    /// Draw the palette. Returns a notice for the canvas when a click
    /// could not do what it asked.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        s: &mut Session,
        tl: &mut Timeline,
        tp: &mut Transport,
    ) -> Option<String> {
        let mut notice = None;
        let folder = dir();
        ui.horizontal(|ui| {
            if ui
                .button(tr("Refresh"))
                .on_hover_text(tr("Read the templates folder again"))
                .clicked()
            {
                self.list = None;
            }
            if ui
                .add_enabled(folder.is_some(), egui::Button::new(tr("Open folder")))
                .on_hover_text(tr("Templates are JSON files; copy them in or out to share them"))
                .clicked()
                && let Some(d) = &folder
            {
                if let Err(e) = std::fs::create_dir_all(d) {
                    log::warn!("could not make {}: {e}", d.display());
                }
                open_folder(d);
            }
        });
        ui.separator();
        let list =
            self.list.get_or_insert_with(|| folder.as_deref().map(list_in).unwrap_or_default());
        if list.is_empty() {
            ui.weak(tr(
                "No templates yet. Select keys on the Timeline, right-click one and choose Save \
                 keys as template.",
            ));
            return None;
        }
        let mut insert: Option<&Entry> = None;
        let mut delete: Option<&Entry> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut group: Option<&str> = None;
            for e in list.iter() {
                if group != Some(e.group.as_str()) {
                    group = Some(e.group.as_str());
                    if !e.group.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(&e.group).size(11.0).color(theme::pal().text_faint),
                        );
                    }
                }
                let t = &e.template;
                let resp = ui
                    .add_sized([ui.available_width(), 22.0], egui::Button::new(&e.name))
                    .on_hover_text(trf(
                        "{keys} keys on {rows} rows, {secs} s. Click to insert at the playhead; \
                         right-click to delete.",
                        &[
                            ("keys", &t.keys.len()),
                            ("rows", &t.rows()),
                            ("secs", &format!("{:.2}", t.duration())),
                        ],
                    ));
                if resp.clicked() {
                    insert = Some(e);
                }
                resp.context_menu(|ui| {
                    if ui.button(tr("Delete…")).clicked() {
                        delete = Some(e);
                        ui.close();
                    }
                });
            }
        });
        if let Some(e) = delete {
            self.delete_ask = Some(e.clone());
        }
        if let Some(e) = insert {
            let found = e.template.matching(s.puppet.model());
            notice = if found == 0 {
                Some(trf(
                    "None of {name}'s parameters or parts are in this model.",
                    &[("name", &e.name)],
                ))
            } else {
                match tl.insert_template(s, &e.template, tp) {
                    None => {
                        Some(tr("Open a scene, or a layer's keys, to insert a template.").into())
                    }
                    Some(n) => {
                        let skipped = e.template.keys.len().saturating_sub(found);
                        log::info!(
                            "inserted template {} at the playhead: {n} key(s), {skipped} skipped \
                             for ids the model lacks",
                            e.name
                        );
                        None
                    }
                }
            };
        }
        notice
    }

    /// The name dialog and the delete question. Returns a notice.
    pub fn windows(&mut self, ctx: &egui::Context) -> Option<String> {
        let mut notice = None;
        if let Some(e) = &self.delete_ask {
            let mut open = true;
            let mut go = false;
            let mut cancel = false;
            crate::windows::Dialog::new(tr("Delete Template")).open(&mut open).width(340.0).show(
                ctx,
                |ui| {
                    ui.label(trf("Delete the template {name}?", &[("name", &e.name)]));
                    ui.weak(e.path.display().to_string());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr("Delete")).clicked() {
                            go = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                },
            );
            if go {
                match std::fs::remove_file(&e.path) {
                    Ok(()) => log::info!("deleted animation template {}", e.path.display()),
                    Err(err) => {
                        log::warn!("could not delete {}: {err}", e.path.display());
                        notice = Some(trf("Could not delete {name}.", &[("name", &e.name)]));
                    }
                }
                self.delete_ask = None;
                self.list = None;
            } else if cancel || !open {
                self.delete_ask = None;
            }
        }
        // the folders the listing found, for the save dialog's picker
        let folders: Vec<String> = {
            let mut f: Vec<String> = self
                .list
                .iter()
                .flatten()
                .map(|e| e.group.clone())
                .filter(|g| !g.is_empty())
                .collect();
            f.dedup();
            f
        };
        if let Some(ask) = &mut self.save {
            let mut open = true;
            let mut go = false;
            let mut cancel = false;
            crate::windows::Dialog::new(tr("Save Keys as Template"))
                .open(&mut open)
                .width(340.0)
                .show(ctx, |ui| {
                    let t = &ask.template;
                    ui.weak(trf(
                        "{keys} keys on {rows} rows, {secs} s",
                        &[
                            ("keys", &t.keys.len()),
                            ("rows", &t.rows()),
                            ("secs", &format!("{:.2}", t.duration())),
                        ],
                    ));
                    ui.add_space(4.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut ask.name)
                            .hint_text(tr("Name, e.g. blink"))
                            .desired_width(f32::INFINITY),
                    );
                    if edit.changed() {
                        ask.overwrite = false;
                        ask.error = None;
                    }
                    if !ask.focused {
                        ask.focused = true;
                        edit.request_focus();
                    }
                    go |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        let f = ui.add(
                            egui::TextEdit::singleline(&mut ask.folder)
                                .hint_text(tr("Folder (optional), e.g. eyes"))
                                .desired_width(ui.available_width() - 30.0),
                        );
                        if f.changed() {
                            ask.overwrite = false;
                            ask.error = None;
                        }
                        go |= f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if !folders.is_empty() {
                            ui.menu_button(egui_phosphor::regular::FOLDER, |ui| {
                                for g in &folders {
                                    if ui.button(g).clicked() {
                                        ask.folder = g.clone();
                                        ask.overwrite = false;
                                        ask.error = None;
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_text(tr("Pick a folder that has templates"));
                        }
                    });
                    if let Some(err) = &ask.error {
                        ui.colored_label(theme::pal().rotation_red, err);
                    } else if ask.overwrite {
                        ui.colored_label(
                            theme::pal().accent,
                            tr("A template of that name is there already. Overwrite it?"),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let label = if ask.overwrite { tr("Overwrite") } else { tr("Save") };
                        go |= ui.button(label).clicked();
                        cancel |= ui.button(tr("Cancel")).clicked();
                    });
                });
            if go {
                let named = check_name(&ask.name).and_then(|n| Ok((n, check_folder(&ask.folder)?)));
                match (named, dir()) {
                    (Err(e), _) => ask.error = Some(tr(e).into()),
                    (Ok(_), None) => {
                        ask.error = Some(tr("There is no config folder to save in.").into())
                    }
                    (Ok((name, folder)), Some(d)) => {
                        let d = if folder.is_empty() { d } else { d.join(&folder) };
                        if path_in(&d, &name).exists() && !ask.overwrite {
                            ask.overwrite = true;
                        } else {
                            ask.template.name = name.clone();
                            match save_in(&d, &ask.template) {
                                Ok(path) => {
                                    log::info!("saved animation template {}", path.display());
                                    notice =
                                        Some(trf("Saved template {name}.", &[("name", &name)]));
                                    self.save = None;
                                    self.list = None;
                                }
                                Err(e) => ask.error = Some(e),
                            }
                        }
                    }
                }
            } else if cancel || !open {
                self.save = None;
            }
        }
        notice
    }
}

/// Show a folder in the system's file browser.
fn open_folder(path: &Path) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(cmd).arg(path).spawn() {
        log::warn!("could not open {} with {cmd}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blink() -> AnimTemplate {
        AnimTemplate {
            name: "blink".into(),
            fps: 30.0,
            keys: vec![
                TemplateKey {
                    target: CurveTarget::Parameter,
                    id: "ParamEyeLOpen".into(),
                    time: 0.0,
                    value: 1.0,
                    interp: Interp::Auto,
                },
                TemplateKey {
                    target: CurveTarget::Parameter,
                    id: "ParamEyeLOpen".into(),
                    time: 0.1,
                    value: 0.0,
                    interp: Interp::Bezier { out: (0.03, 0.0), into: (-0.03, 0.0) },
                },
                TemplateKey {
                    target: CurveTarget::PartOpacity,
                    id: "PartTear".into(),
                    time: 0.2,
                    value: 0.5,
                    interp: Interp::Stepped,
                },
            ],
        }
    }

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ay-anim-tpl-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_template_reads_back_as_written() {
        let t = blink();
        let text = serde_json::to_string_pretty(&t).unwrap();
        assert!(text.contains("\"Target\": \"PartOpacity\""));
        assert_eq!(serde_json::from_str::<AnimTemplate>(&text).unwrap(), t);
        assert_eq!(t.rows(), 2);
        assert!((t.duration() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn listing_reads_subfolders_as_groups() {
        let d = temp("list");
        save_in(&d, &blink()).unwrap();
        let sub = d.join("Emotes").join("Eyes");
        save_in(&sub, &AnimTemplate { name: "wink".into(), ..blink() }).unwrap();
        std::fs::write(d.join("broken.json"), "not json").unwrap();
        std::fs::write(d.join("notes.txt"), "skip me").unwrap();
        let list = list_in(&d);
        let got: Vec<(&str, &str)> =
            list.iter().map(|e| (e.group.as_str(), e.name.as_str())).collect();
        assert_eq!(got, vec![("", "blink"), ("Emotes/Eyes", "wink")]);
        assert_eq!(list[1].template.keys.len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_must_make_file_names() {
        assert_eq!(check_name("  blink "), Ok("blink".into()));
        assert!(check_name("   ").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a:b").is_err());
        assert!(check_name("..").is_err());
        assert!(check_name("きらきら").is_ok());
    }

    #[test]
    fn folders_are_checked_part_by_part_and_stay_inside() {
        assert_eq!(check_folder(""), Ok(String::new()));
        assert_eq!(check_folder(" eyes / left\\ "), Ok("eyes/left".into()));
        assert!(check_folder("eyes/..").is_err());
        assert!(check_folder("a:b").is_err());
        assert!(check_folder(&"a/".repeat(MAX_DEPTH)).is_err());
    }
}
