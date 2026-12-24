// File > Export Model: moc3 (version and bundle), a Cubism Editor project
// (cmo3) and a still image, on tabs.

use crate::panels::EditorUi;
use crate::theme;
use egui::Ui;

impl EditorUi {
    pub(crate) fn export_window(&mut self, ui: &mut Ui) {
        // meshes that grew past their art in Mesh Edit: the export is where
        // the atlas gets laid out for them (it waits until then)
        let outgrown = if self.export_dlg.is_some() { self.outgrown_meshes().len() } else { 0 };
        let mut lay_out = false;
        // layers still on textures of their own: a moc3 takes its art from
        // atlas pages, so the atlas is made first, as Cubism asks
        let pending = self.session.as_ref().is_some_and(|s| s.atlas_pending());
        let mut make_atlas = false;
        let Some(dlg) = &mut self.export_dlg else { return };
        let mut open = true;
        let mut go_moc3 = false;
        let mut go_cmo3 = false;
        let mut go_image: Option<(u32, bool, bool)> = None;
        let canvas = self.session.as_ref().map(|s| s.puppet.model().canvas);
        crate::windows::Dialog::new(crate::i18n::tr("Export Model"))
            .open(&mut open)
            .width(400.0)
            .show(ui.ctx(), |ui| {
                // the same size on every tab, so switching doesn't jump
                ui.set_min_size(egui::vec2(380.0, 300.0));
                ui.horizontal(|ui| {
                    for (i, label) in ["moc3", "cmo3", "Image"].iter().enumerate() {
                        ui.selectable_value(&mut dlg.tab, i, crate::i18n::tr(label));
                    }
                });
                ui.separator();
                match dlg.tab {
                    1 => {
                        crate::windows::form(ui, "export-cmo3", |ui| {
                            ui.label(crate::i18n::tr("Name"));
                            ui.text_edit_singleline(&mut dlg.name);
                            ui.end_row();
                            use ayatsuri_import::Cmo3Editor;
                            let label = |e: Cmo3Editor| match e {
                                Cmo3Editor::Latest => crate::i18n::tr("Cubism 5.3 and later"),
                                Cmo3Editor::V52 => crate::i18n::tr("Cubism 5.2"),
                            };
                            ui.label(crate::i18n::tr("For"));
                            egui::ComboBox::from_id_salt("cmo3-editor")
                                .selected_text(label(dlg.cmo3_editor))
                                .show_ui(ui, |ui| {
                                    for e in [Cmo3Editor::Latest, Cmo3Editor::V52] {
                                        ui.selectable_value(&mut dlg.cmo3_editor, e, label(e));
                                    }
                                });
                            ui.end_row();
                        });
                        if dlg.cmo3_editor == ayatsuri_import::Cmo3Editor::V52 {
                            ui.weak(crate::i18n::tr(
                                "Cubism 5.2 has no 5.3 blend modes: meshes using one are written \
                                 with the closest older mode, and the log lists them.",
                            ));
                        }
                        ui.weak(crate::i18n::tr(
                            "Writes <name>.cmo3, a Cubism Editor project: the art as layers, \
                             the meshes, deformers, parameters in their folders, every keyform, \
                             clipping and physics. Animations and sound are not part of a \
                             project; the moc3 tab exports those as motions.",
                        ));
                        ui.weak(crate::i18n::tr(
                            "Written from project files alone, without Cubism Editor to check \
                             against. If the Editor refuses one, please report it.",
                        ));
                        ui.add_space(6.0);
                        if ui
                            .button(egui::RichText::new(crate::i18n::tr("Export…")).strong())
                            .clicked()
                        {
                            go_cmo3 = true;
                        }
                    }
                    2 => {
                        crate::windows::form(ui, "export-image", |ui| {
                            ui.label(crate::i18n::tr("Format"));
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut dlg.jpeg, false, "PNG");
                                ui.selectable_value(&mut dlg.jpeg, true, "JPEG");
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Width"));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut dlg.image_width)
                                        .range(16..=16384)
                                        .suffix(" px"),
                                );
                                if let Some(c) = canvas {
                                    let h = (dlg.image_width as f32 * c.height / c.width.max(1.0))
                                        .round() as u32;
                                    ui.weak(crate::i18n::trf("× {height} px", &[("height", &h)]));
                                    if ui.small_button(crate::i18n::tr("Canvas size")).clicked() {
                                        dlg.image_width = c.width.max(1.0) as u32;
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Background"));
                            ui.add_enabled(
                                !dlg.jpeg,
                                egui::Checkbox::new(
                                    &mut dlg.transparent,
                                    crate::i18n::tr("Transparent"),
                                ),
                            );
                            ui.end_row();
                        });
                        ui.weak(crate::i18n::tr(
                            "The model as it stands now: the parameters, parts and physics \
                             pose on the canvas. JPEG and opaque PNG sit on white.",
                        ));
                        ui.add_space(6.0);
                        if ui
                            .button(egui::RichText::new(crate::i18n::tr("Export…")).strong())
                            .clicked()
                        {
                            go_image =
                                Some((dlg.image_width, dlg.jpeg, dlg.transparent && !dlg.jpeg));
                        }
                    }
                    _ => {
                        crate::windows::form(ui, "export", |ui| {
                            ui.label(crate::i18n::tr("Name"));
                            ui.text_edit_singleline(&mut dlg.name);
                            ui.end_row();
                            ui.label(crate::i18n::tr("moc3 version"));
                            egui::ComboBox::from_id_salt("moc-ver")
                                .selected_text(
                                    ayatsuri_import::ExportVersion::ALL
                                        .get(dlg.version)
                                        .map(|v| v.label())
                                        .unwrap_or("4.2"),
                                )
                                .show_ui(ui, |ui| {
                                    for (i, v) in
                                        ayatsuri_import::ExportVersion::ALL.iter().enumerate()
                                    {
                                        let item =
                                            ui.selectable_value(&mut dlg.version, i, v.label());
                                        if *v == ayatsuri_import::ExportVersion::V5_03 {
                                            item.on_hover_text(ayatsuri_import::VTS_NOTE);
                                        }
                                    }
                                });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Include"));
                            ui.vertical(|ui| {
                                ui.checkbox(&mut dlg.physics, crate::i18n::tr("physics3.json"));
                                ui.checkbox(
                                    &mut dlg.motions,
                                    crate::i18n::tr("motion3.json for each animation"),
                                );
                                ui.checkbox(
                                    &mut dlg.expressions,
                                    crate::i18n::tr("exp3.json for each expression"),
                                );
                            });
                            ui.end_row();
                            // only the written files: the model's pages, and
                            // what the editor shows, keep their size
                            ui.label(crate::i18n::tr("Texture size"));
                            ui.horizontal(|ui| {
                                let mut resize = dlg.texture_size.is_some();
                                if ui
                                    .checkbox(&mut resize, crate::i18n::tr("Resize on export"))
                                    .on_hover_text(crate::i18n::tr(
                                        "Writes each texture page with its longer side this size. The model and the editor keep their own pages.",
                                    ))
                                    .changed()
                                {
                                    dlg.texture_size = resize.then_some(8192);
                                }
                                if let Some(side) = &mut dlg.texture_size {
                                    ui.add(
                                        egui::DragValue::new(side)
                                            .range(1024..=crate::export::MAX_EXPORT_TEXTURE)
                                            .speed(64.0)
                                            .suffix(" px"),
                                    );
                                }
                            });
                            ui.end_row();
                        });
                        if let Some(side) = dlg.texture_size
                            && side > 16384
                        {
                            // decoded RGBA while it is resized and written
                            let gb = (side as f64).powi(2) * 4.0 / (1024.0 * 1024.0 * 1024.0);
                            ui.colored_label(
                                crate::theme::pal().rotation_red,
                                crate::i18n::trf(
                                    "About {gb} GB of memory per page while exporting, and few apps load pages this large.",
                                    &[("gb", &format!("{gb:.1}"))],
                                ),
                            );
                        }
                        ui.weak(crate::i18n::tr(
                            "Writes <name>.moc3, .model3.json, .cdi3.json and the textures.",
                        ));
                        if let (Some(s), Some(v)) =
                            (&self.session, ayatsuri_import::ExportVersion::ALL.get(dlg.version))
                        {
                            if dlg.warnings.as_ref().is_none_or(|(at, _)| *at != dlg.version) {
                                let w = ayatsuri_import::export_warnings(s.puppet.model(), *v);
                                dlg.warnings = Some((dlg.version, w));
                            }
                            let warnings = dlg.warnings.as_ref().map(|w| w.1.clone());
                            for w in warnings.unwrap_or_default() {
                                let lossy = !w.starts_with("physics");
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {w}",
                                        if lossy {
                                            egui_phosphor::regular::WARNING
                                        } else {
                                            egui_phosphor::regular::INFO
                                        }
                                    ))
                                    .size(11.0)
                                    .color(if lossy {
                                        theme::pal().accent
                                    } else {
                                        theme::pal().text_faint
                                    }),
                                );
                            }
                        }
                        if pending {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        egui_phosphor::regular::WARNING,
                                        crate::i18n::tr(
                                            "The texture atlas has not been made yet: each layer is still on a texture of its own",
                                        )
                                    ))
                                    .size(11.0)
                                    .color(theme::pal().accent),
                                );
                                make_atlas = ui
                                    .button(crate::i18n::tr("Make Texture Atlas…"))
                                    .on_hover_text(crate::i18n::tr(
                                        "Open the Texture Atlas to lay the layers out on pages",
                                    ))
                                    .clicked();
                            });
                        } else if outgrown > 0 {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        egui_phosphor::regular::WARNING,
                                        crate::i18n::trf(
                                            "{count} mesh(es) reach past their art on the texture atlas, so they would show a neighbour's pixels",
                                            &[("count", &outgrown)],
                                        )
                                    ))
                                    .size(11.0)
                                    .color(theme::pal().accent),
                                );
                                lay_out = ui
                                    .button(crate::i18n::tr("Lay out the atlas"))
                                    .on_hover_text(crate::i18n::tr(
                                        "Pack each mesh's own art again (one undo step), then export",
                                    ))
                                    .clicked();
                            });
                        }
                        if ui
                            .add_enabled(
                                !pending,
                                egui::Button::new(
                                    egui::RichText::new(crate::i18n::tr("Export…")).strong(),
                                ),
                            )
                            .clicked()
                        {
                            go_moc3 = true;
                        }
                    }
                }
            });
        if lay_out {
            self.repack_if_outgrown(&ui.ctx().clone());
        }
        if make_atlas {
            self.open_atlas();
        }
        if go_moc3 {
            let Some(dlg) = self.export_dlg.take() else { return };
            let start = self.prefs.export_folder.clone().filter(|d| d.is_dir());
            self.pick_async(crate::panels::PickFor::ExportMoc3(Box::new(dlg)), move || {
                let mut d = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("Export as moc3: choose a folder"));
                if let Some(s) = start {
                    d = d.set_directory(s);
                }
                d.pick_folder()
            });
        } else if go_cmo3 {
            let Some(dlg) = self.export_dlg.take() else { return };
            let start = self.prefs.export_folder.clone().filter(|d| d.is_dir());
            let file = format!("{}.cmo3", dlg.name);
            self.pick_async(crate::panels::PickFor::ExportCmo3(Box::new(dlg)), move || {
                let mut d = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("Export as cmo3"))
                    .add_filter(crate::i18n::tr("Cubism Editor project"), &["cmo3"]);
                if let Some(s) = start {
                    d = d.set_directory(s);
                }
                d.set_file_name(file).save_file()
            });
        } else if let Some((w, jpeg, transparent)) = go_image {
            self.export_image(w, jpeg, transparent);
        } else if !open {
            self.export_dlg = None;
        }
    }

    /// Write the Cubism bundle into the picked folder.
    /// Export to a folder, asking first when it already holds a model.
    pub(crate) fn export_moc3_to(&mut self, dlg: &crate::panels::ExportDlg, dir: &std::path::Path) {
        self.prefs.export_folder = Some(dir.to_path_buf());
        self.prefs.save();
        let found = crate::export::existing_models(dir);
        if found.is_empty() {
            self.export_moc3_now(dlg, dir);
        } else {
            let names = found
                .iter()
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect();
            self.export_overwrite = Some((dlg.clone(), dir.to_path_buf(), names));
        }
    }

    /// The overwrite question for an export folder that already has a model.
    pub(crate) fn export_overwrite_window(&mut self, ui: &mut Ui) {
        let Some((_, dir, names)) = &self.export_overwrite else { return };
        let (dir, names) = (dir.clone(), names.clone());
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        crate::windows::Dialog::new(crate::i18n::tr("Overwrite Export"))
            .open(&mut open)
            .width(380.0)
            .show(ui.ctx(), |ui| {
                ui.label(crate::i18n::trf(
                    "{folder} already has a model: {names}.",
                    &[("folder", &dir.display()), ("names", &names.join(", "))],
                ));
                ui.weak(crate::i18n::tr(
                    "Overwrite it with a fresh export? The files that model lists (moc3, \
                     textures, physics, motions, expressions...) are replaced; anything else \
                     in the folder, like VTube Studio's settings, stays as it is.",
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Overwrite")).clicked() {
                        go = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if go && let Some((dlg, dir, _)) = self.export_overwrite.take() {
            match crate::export::clear_previous(&dir) {
                Ok(n) => {
                    log::info!("removed {n} file(s) of the previous export in {}", dir.display());
                    self.export_moc3_now(&dlg, &dir);
                }
                Err(e) => log::error!("could not clear the previous export: {e}"),
            }
        } else if cancel || !open {
            self.export_overwrite = None;
            log::info!("export cancelled: the folder already had a model");
        }
    }

    /// Write the model as a Cubism Editor project at the picked path.
    pub(crate) fn export_cmo3_to(
        &mut self,
        dlg: &crate::panels::ExportDlg,
        path: &std::path::Path,
    ) {
        if let Some(dir) = path.parent() {
            self.prefs.export_folder = Some(dir.to_path_buf());
            self.prefs.save();
        }
        let Some(s) = &self.session else { return };
        let name = if dlg.name.trim().is_empty() { s.name.as_str() } else { dlg.name.trim() };
        let param_groups: Vec<(String, Vec<u32>)> = s
            .groups
            .iter()
            .filter(|g| !g.name.is_empty())
            .map(|g| (g.name.clone(), g.params.iter().map(|&p| p as u32).collect()))
            .collect();
        let started = std::time::Instant::now();
        let off = |shown: &[bool]| -> Vec<u32> {
            shown.iter().enumerate().filter(|(_, on)| !**on).map(|(i, _)| i as u32).collect()
        };
        let hidden = [off(&s.mesh_shown), off(&s.part_shown), off(&s.deformer_shown)];
        let combined: Vec<(u32, u32)> =
            s.combined.iter().map(|&(px, py)| (px as u32, py as u32)).collect();
        let export = ayatsuri_import::Cmo3Export {
            name,
            model: s.puppet.model(),
            textures: &s.texture_pngs,
            param_names: &s.param_names,
            part_names: &s.part_names,
            deformer_names: &s.deformer_names,
            mesh_names: &s.mesh_names,
            param_groups: &param_groups,
            editing: ayatsuri_import::Cmo3Editing {
                keep: Some(&s.cubism_keep),
                hidden_meshes: &hidden[0],
                hidden_parts: &hidden[1],
                hidden_deformers: &hidden[2],
                combined: &combined,
            },
        };
        // the project this model came from, when it is still there as it
        // was: the export starts from it, and what was not changed here
        // goes out as it came in
        let source = s.cmo3_source.as_ref().and_then(|(from, len, hash)| {
            let bytes = std::fs::read(from).ok()?;
            let same = bytes.len() as u64 == *len && ayatsuri_import::cmo3_hash(&bytes) == *hash;
            if !same {
                log::warn!(
                    "cmo3: {} changed since it was imported; the project is written from the model",
                    from.display()
                );
            }
            same.then_some(bytes)
        });
        let onto = source.and_then(|bytes| {
            match ayatsuri_import::to_cmo3_onto(&export, dlg.cmo3_editor, &bytes) {
                Ok(ayatsuri_import::Patched::Done { bytes, changed: 0 }) => {
                    log::info!("cmo3: nothing changed; the project goes out as it came in");
                    Some(bytes)
                }
                Ok(ayatsuri_import::Patched::Done { bytes, changed }) => {
                    log::info!("cmo3: {changed} changed objects written onto the project");
                    Some(bytes)
                }
                Ok(ayatsuri_import::Patched::Rebuild(why)) => {
                    log::warn!(
                        "cmo3: {why}, so the project is written from the model; layers, edit points and other Cubism Editor data are not kept"
                    );
                    None
                }
                Err(e) => {
                    log::warn!("cmo3: writing onto the project failed ({e}); written from the model");
                    None
                }
            }
        });
        let out = match onto {
            Some(bytes) => Ok(bytes),
            None => {
                // Cubism Editor hides a triangle wound against its art on a
                // mesh that culls its back faces; this editor draws both
                // sides, so such a mesh goes out double-sided
                let mut model = s.puppet.model().clone();
                for i in ayatsuri_core::edit::part_culled_meshes(&model) {
                    if let Some(m) = model.art_meshes.get_mut(i) {
                        m.flags |= ayatsuri_format::model::flags::DOUBLE_SIDED;
                    }
                }
                let export = ayatsuri_import::Cmo3Export { model: &model, ..export };
                ayatsuri_import::to_cmo3_for(&export, dlg.cmo3_editor)
            }
        };
        match out.and_then(|bytes| {
            std::fs::write(path, &bytes).map(|()| bytes).map_err(|e| {
                ayatsuri_import::ImportError::Export(format!("{}: {e}", path.display()))
            })
        }) {
            Ok(bytes) => {
                log::info!(
                    "exported {} ({:.1} MB) in {:.1} s",
                    path.display(),
                    bytes.len() as f64 / 1e6,
                    started.elapsed().as_secs_f32()
                );
            }
            Err(e) => log::error!("cmo3 export failed: {e}"),
        }
    }

    fn export_moc3_now(&mut self, dlg: &crate::panels::ExportDlg, dir: &std::path::Path) {
        let version = ayatsuri_import::ExportVersion::ALL
            .get(dlg.version)
            .copied()
            .unwrap_or(ayatsuri_import::ExportVersion::DEFAULT);
        if self.exporting.is_some() {
            log::warn!("an export is still running; try again when it is done");
            return;
        }
        let Some(s) = &self.session else { return };
        let opt = crate::export::Options {
            name: dlg.name.clone(),
            version,
            physics: dlg.physics,
            motions: dlg.motions,
            expressions: dlg.expressions,
            texture_size: dlg.texture_size,
        };
        // what reads the session happens now; the pages and the writing go
        // to a thread of their own, so the editor keeps drawing
        let job = match crate::export::prepare(s, dir, &opt) {
            Ok(job) => job,
            Err(e) => {
                log::error!("export failed: {e}");
                return;
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job.run());
        });
        self.exporting = Some(Exporting {
            dir: dir.to_path_buf(),
            version: version.label(),
            model_file: s.aom_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            started: std::time::Instant::now(),
            rx,
        });
    }

    /// Pick up a finished export: say so, and tell apps watching for one.
    pub(crate) fn poll_export(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.exporting else { return };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the export stopped".into()),
        };
        let Some(job) = self.exporting.take() else { return };
        match result {
            Ok(files) => {
                log::info!(
                    "exported {} files (moc3 {}) to {} in {:.1} s",
                    files.len(),
                    job.version,
                    job.dir.display(),
                    job.started.elapsed().as_secs_f32()
                );
                // apps watching for exports (VTube Studio) pick it up
                let moc = files.iter().find(|f| f.extension().is_some_and(|e| e == "moc3"));
                self.api_notify(
                    "NotifyMocFileExported",
                    serde_json::json!({
                        "Path": moc.map(|p| p.display().to_string()).unwrap_or_default(),
                        "ModelFilePath": job.model_file,
                        "Files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(),
                    }),
                );
            }
            Err(e) => log::error!("export failed: {e}"),
        }
    }

    /// While an export writes, a small card says so; the editor stays usable.
    pub(crate) fn export_overlay(&mut self, ui: &mut Ui) {
        let Some(job) = &self.exporting else { return };
        let secs = job.started.elapsed().as_secs();
        egui::Area::new(egui::Id::new("export-card"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(12)).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(16.0));
                            ui.label(crate::i18n::trf(
                                "Exporting model… {secs} s",
                                &[("secs", &secs)],
                            ));
                        });
                    },
                );
            });
    }
}

/// A moc3 export running on its own thread (see `export_moc3_now`).
pub(crate) struct Exporting {
    dir: std::path::PathBuf,
    version: &'static str,
    model_file: String,
    started: std::time::Instant,
    rx: std::sync::mpsc::Receiver<Result<Vec<std::path::PathBuf>, String>>,
}
