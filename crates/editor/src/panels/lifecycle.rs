// Start-up, crash handling, import and save, file picks and workspaces.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub fn new() -> Self {
        Self::default()
    }

    /// Before egui reads this frame's input: a pen taken through the
    /// Wayland tablet protocol joins it as pointer events (see `pen`), and
    /// Ctrl+Shift+C and the like get their key press back (see `clip_keys`).
    pub fn pen_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.pen.feed(ctx, raw);
        self.clip_keys.feed(raw, ctx.egui_wants_keyboard_input());
    }

    /// The app shell calls this after catching a panic out of `ui`: the
    /// work gets rescued to a recovery file and the next frames show what
    /// happened instead of the editor vanishing.
    /// The app is closing normally: anything unsaved was saved or knowingly
    /// discarded at the Unsaved Changes prompt, so the safety copies go.
    pub fn clean_exit(&mut self) {
        if let Some(s) = &self.session {
            s.discard_autosave();
        }
        for p in crate::take_crash_copies() {
            if let Err(e) = std::fs::remove_file(&p) {
                log::warn!("could not remove the crash copy {}: {e}", p.display());
            }
        }
        log::info!("closing normally");
        crate::update::finish(&self.update);
    }

    /// Last line of defence: the app is going down past every guard (eframe
    /// itself panicked). Keep any unsaved work in a recovery file the
    /// relaunch can open.
    pub fn emergency_save(&mut self) {
        if let Some(s) = &self.session
            && s.modified
            && let Some(p) = s.write_recovery()
        {
            log::error!("unsaved work kept in {}", p.display());
            crate::remember_recovery(p);
        }
    }

    pub fn on_crash(&mut self) {
        let info = logging::take_crash();
        // stop whatever was mid-flight; it is the likeliest culprit
        self.mesh_drag = None;
        self.pts.clear();
        self.rot_drag = None;
        self.anim_playing = false;
        // undo what the crashed frame did to the model before saving a copy,
        // so the recovery holds the last good state; the rollback itself is
        // guarded, a second failure is logged and the model left as it is
        let depth = self.frame_undo_depth;
        if let Some(s) = &mut self.session {
            let rolled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                s.crash_rollback(depth);
            }));
            if rolled.is_err() {
                log::error!("the rollback after the crash failed too; keeping the model as is");
            }
        }
        let recovery = self.session.as_ref().and_then(|s| s.write_recovery());
        if let Some(p) = &recovery {
            crate::remember_recovery(p.clone());
            crate::note_crash_copy(p.clone());
        }
        match &recovery {
            Some(p) => log::error!("work saved to {} after the crash", p.display()),
            None if self.session.is_some() => log::error!("could not write a recovery copy"),
            None => {}
        }
        let count = self.crash.as_ref().map_or(0, |c| c.count) + 1;
        self.crash = Some(CrashShown {
            message: info
                .as_ref()
                .map(|c| c.message.clone())
                .unwrap_or_else(|| crate::i18n::tr("unknown error").into()),
            location: info.map(|c| c.location).unwrap_or_default(),
            recovery,
            count,
        });
    }

    pub(super) fn crash_window(&mut self, ui: &mut Ui) {
        let Some(c) = &self.crash else { return };
        let mut keep = true;
        let mut copy = false;
        let mut open_dir = false;
        crate::windows::Dialog::new(crate::i18n::tr("Something went wrong")).show(ui.ctx(), |ui| {
                ui.set_width(440.0);
                ui.label(
                    egui::RichText::new(format!("{} {}", egui_phosphor::regular::WARNING, c.message))
                        .color(theme::pal().accent)
                        .strong(),
                );
                if !c.location.is_empty() {
                    ui.weak(crate::i18n::trf("at {location}", &[("location", &c.location)]));
                }
                ui.add_space(6.0);
                ui.label(crate::i18n::tr("The editor caught the error and kept running. The step that failed was undone where possible."));
                match &c.recovery {
                    Some(p) => {
                        ui.label(crate::i18n::trf(
                            "Your model was saved to {path}",
                            &[("path", &p.display())],
                        ));
                    }
                    None => {
                        ui.weak(crate::i18n::tr("No model was open, nothing needed rescuing."));
                    }
                }
                if let Some(p) = logging::log_path() {
                    ui.weak(crate::i18n::trf(
                        "Full details, with a backtrace, are in {path}",
                        &[("path", &p.display())],
                    ));
                }
                if c.count > 1 {
                    ui.weak(crate::i18n::trf(
                        "This has happened {count} times this session.",
                        &[("count", &c.count)],
                    ));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Copy details")).clicked() {
                        copy = true;
                    }
                    if ui.button(crate::i18n::tr("Open log folder")).clicked() {
                        open_dir = true;
                    }
                    if ui.button(egui::RichText::new(crate::i18n::tr("Keep working")).strong()).clicked() {
                        keep = false;
                    }
                });
            });
        if copy {
            let tail = logging::lines(log::Level::Trace);
            let start = tail.len().saturating_sub(80);
            let report = format!(
                "Ayatsuri2D {} on {} {}\n{} at {}\n\n{}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                c.message,
                c.location,
                tail.get(start..).unwrap_or(&[]).join("\n")
            );
            ui.ctx().copy_text(report);
        }
        if open_dir
            && let Some(dir) = logging::log_path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            // the platform's file browser; failure here is harmless
            let opener = if cfg!(target_os = "macos") {
                "open"
            } else if cfg!(target_os = "windows") {
                "explorer"
            } else {
                "xdg-open"
            };
            if let Err(e) = std::process::Command::new(opener).arg(&dir).spawn() {
                log::warn!("could not open the log folder with {opener}: {e}");
            }
        }
        if !keep {
            log::debug!("crash dialog dismissed, editing continues");
            self.crash = None;
        }
    }

    /// Import this model on the first frame (the CLI's `ayatsuri model.moc3`).
    pub fn open_on_start(&mut self, path: PathBuf) {
        self.pending_import = Some(path);
    }

    /// The app flips this on when a wgpu renderer is registered; the view
    /// then draws through it (with clipping masks) instead of egui meshes.
    pub fn set_gpu_available(&mut self, on: bool) {
        self.gpu = on;
    }

    /// Open a model or artwork on a worker thread. Decoding a PSD and its
    /// texture pages takes seconds; on the UI thread that froze the window
    /// long enough for the desktop to call it "not responding". The window
    /// keeps drawing (a loading overlay) and picks the result up when ready.
    pub(crate) fn import(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.loading.is_some() {
            log::warn!("still opening the previous file");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        let p2 = path.clone();
        let spawned = std::thread::Builder::new().name("model-load".into()).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Session::load(&ctx2, &p2)
            }))
            .unwrap_or_else(|_| Err("the loader crashed on this file".into()));
            let _ = tx.send(BgJob::Loaded(p2, Box::new(result)));
            ctx2.request_repaint();
        });
        match spawned {
            Ok(_) => {
                log::info!("opening {}", path.display());
                self.loading = Some((path, rx));
            }
            Err(e) => log::error!("open failed: could not start the loader ({e})"),
        }
    }

    /// The Open dialog runs on its own thread too: the system file picker
    /// blocks until closed, and on the UI thread that stalls the window.
    pub(super) fn import_dialog(&mut self, ctx: &egui::Context) {
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        let art = self.prefs.art_exts();
        let art_label = if self.prefs.extras_on() {
            crate::i18n::tr("Artwork (Photoshop, Krita, Clip Studio)")
        } else {
            crate::i18n::tr("Artwork")
        };
        let spawned = std::thread::Builder::new().name("file-picker".into()).spawn(move || {
            let mut all = vec!["aom", "moc3", "cmo3", "json"];
            all.extend_from_slice(art);
            all.extend_from_slice(&["png", "jpg", "jpeg"]);
            let picked = rfd::FileDialog::new()
                .add_filter(crate::i18n::tr("All supported"), &all)
                .add_filter(
                    crate::i18n::tr("Ayatsuri / Live2D model"),
                    &["aom", "moc3", "cmo3", "json"],
                )
                .add_filter(art_label, art)
                .add_filter(crate::i18n::tr("Image (PNG, JPEG)"), &["png", "jpg", "jpeg"])
                .set_title(crate::i18n::tr("Open model or artwork"))
                .pick_file();
            let _ = tx.send(BgJob::Picked(picked));
            ctx2.request_repaint();
        });
        match spawned {
            Ok(_) => self.picking = Some(rx),
            Err(e) => log::error!("could not open the file picker: {e}"),
        }
    }

    /// Collect finished background work: a picked file starts loading, a
    /// loaded model becomes the session.
    pub(super) fn poll_background(&mut self, ctx: &egui::Context) {
        self.keep_folds();
        self.poll_export(ctx);
        let answered = match &self.dialog_pick {
            Some((_, rx)) => match rx.try_recv() {
                Ok(path) => Some(path),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(None),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    // keep drawing while the dialog is up, so the answer is
                    // picked up promptly and the window never looks hung
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    None
                }
            },
            None => None,
        };
        if let Some(path) = answered
            && let Some((why, _)) = self.dialog_pick.take()
        {
            self.finish_pick(ctx, why, path);
        }
        if let Some(rx) = &self.picking {
            match rx.try_recv() {
                Ok(BgJob::Picked(Some(path))) => {
                    self.picking = None;
                    self.import(ctx, path);
                }
                Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let done = match &self.loading {
            Some((_, rx)) => match rx.try_recv() {
                Ok(BgJob::Loaded(path, result)) => Some(Some((path, *result))),
                Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(None),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        match done {
            Some(Some((path, Ok(mut s)))) => {
                self.loading = None;
                let from_art = path.extension().is_some_and(|e| {
                    matches!(
                        e.to_string_lossy().to_lowercase().as_str(),
                        "psd" | "kra" | "clip" | "png" | "jpg" | "jpeg"
                    )
                });
                // a recovery copy is not the model's file: its folds are not kept
                let opened = (self.recovering.as_ref() != Some(&path)).then(|| path.clone());
                if self.recovering.as_ref() == Some(&path) {
                    // recovered work is unsaved work: no file of its own, not
                    // a recent; its autosave takes over from the copy
                    self.recovering = None;
                    s.aom_path = None;
                    s.modified = true;
                    if let Err(e) = std::fs::remove_file(&path) {
                        log::warn!(
                            "recovered, but the recovery copy {} stays: {e}",
                            path.display()
                        );
                    }
                    log::info!("recovered {}", s.name);
                } else {
                    self.prefs.remember(path);
                }
                {
                    let m = s.puppet.model();
                    log::info!(
                        "opened {}: {} meshes, {} deformers, {} parameters, {} parts, {} texture page(s), {} animation(s)",
                        s.name,
                        m.art_meshes.len(),
                        m.deformers.len(),
                        m.parameters.len(),
                        m.parts.len(),
                        s.texture_pngs.len(),
                        s.animations.len()
                    );
                }
                // a model straight from artwork has no parameters yet:
                // offer a template to start from
                let fresh =
                    s.puppet.model().parameters.is_empty() && s.aom_path.is_none() && from_art;
                self.session = Some(s);
                self.selected = None;
                self.view_zoom = 1.0;
                self.view_pan = Vec2::ZERO;
                self.restore_folds(opened);
                if fresh {
                    self.template_dlg = Some(TemplateDlg::apply(true));
                }
            }
            Some(Some((_, Err(e)))) => {
                self.loading = None;
                log::error!("open failed: {e}");
            }
            Some(None) => {
                self.loading = None;
                log::error!("open failed: the loader stopped");
            }
            None => {}
        }
    }

    /// While a model loads, a small card over everything says so and the
    /// window keeps redrawing.
    pub(super) fn loading_overlay(&mut self, ui: &mut Ui) {
        let Some((path, _)) = &self.loading else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        egui::Area::new(egui::Id::new("loading-card"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(16)).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(18.0));
                            ui.label(crate::i18n::trf("Opening {name}…", &[("name", &name)]));
                        });
                    },
                );
            });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// Log the windows, dialogs and modes that opened or closed since last
    /// frame. One comparison a frame and a line only on a change, so the
    /// log says what the user did without a line per frame.
    pub(super) fn log_state_changes(&mut self) {
        let states: [(&str, bool); 35] = [
            ("Settings", self.show_settings),
            ("API window", self.show_api_window),
            ("Model Statistics", self.show_stats),
            ("Timelapse", self.timelapse_view.is_some()),
            ("Render", self.render_win.is_some()),
            ("Texture Atlas", self.atlas_win.is_some()),
            ("Skinning", self.skin_dlg.is_some()),
            ("Sphere Warp", self.sphere_dlg.is_some()),
            ("3D Rotation Expression", self.rotate3d_dlg.is_some()),
            ("Physics Settings", self.show_physics),
            ("New Animation", self.new_anim.is_some()),
            ("Animation Details", self.anim_details.is_some()),
            ("Export Model", self.export_dlg.is_some()),
            ("New Parameter", self.new_param.is_some()),
            ("New Folder", self.new_folder.is_some()),
            ("New Part", self.new_part.is_some()),
            ("Model Template", self.template_dlg.is_some()),
            ("New Project", self.new_model.is_some()),
            ("Project", self.show_model_info),
            ("Random Pose", self.random_pose.show),
            ("Blend Form", self.blend_dlg.is_some()),
            ("Work Time", self.show_work_time),
            ("Save Workspace", self.show_ws_save),
            ("Manage Workspaces", self.show_ws_manage),
            ("Guide Line Settings", self.show_guide_settings),
            ("Guide Images", self.show_guide_image_settings),
            ("New Deformer", self.deformer_dialog.is_some()),
            ("Edit Parameter", self.param_edit.is_some()),
            ("Mesh Edit", self.mesh_edit.is_some()),
            ("Physics", self.physics_on),
            ("Follow", self.follow_cursor),
            ("Breath", self.breath_on),
            ("Temporary Deform Tool", self.tdeform.is_some()),
            ("Playlist playback", self.phys_page.pl_playing),
            ("Mirror Edit", self.mirror_edit),
        ];
        let mut now = 0u64;
        for (i, &(_, on)) in states.iter().enumerate() {
            if on {
                now |= 1 << i;
            }
        }
        let changed = now ^ self.logged_open;
        if changed == 0 {
            return;
        }
        // the last six are modes turned on and off, the rest windows
        let modes = states.len() - 6;
        for (i, &(name, on)) in states.iter().enumerate() {
            if changed & (1 << i) == 0 {
                continue;
            }
            match (i >= modes, on) {
                (true, true) => log::info!("{name}: on"),
                (true, false) => log::info!("{name}: off"),
                (false, true) => log::info!("{name}: opened"),
                (false, false) => log::debug!("{name}: closed"),
            }
        }
        self.logged_open = now;
    }

    pub(super) fn save_session(&mut self, save_as: bool) {
        self.save_session_then(save_as, None);
    }

    /// Save to the known path, or ask for one on the picker thread first.
    /// `then_close` finishes an Unsaved Changes close after a picked save.
    pub(super) fn save_session_then(&mut self, save_as: bool, then_close: Option<u8>) {
        let Some(s) = &self.session else { return };
        match s.aom_path.clone().filter(|_| !save_as) {
            Some(path) => {
                self.save_session_to(path);
            }
            None => {
                let file = format!("{}.aom", s.name);
                self.pick_async(PickFor::SaveAs { then_close }, move || {
                    rfd::FileDialog::new()
                        .add_filter(crate::i18n::tr("Ayatsuri Open Model"), &["aom"])
                        .set_file_name(file)
                        .set_title(crate::i18n::tr("Save model"))
                        .save_file()
                });
            }
        }
    }

    /// True when the model was written.
    pub(super) fn save_session_to(&mut self, path: PathBuf) -> bool {
        let Some(s) = &mut self.session else { return false };
        match s.save_aom(&path) {
            Ok(()) => {
                log::info!("saved {}", path.display());
                // saved, so the safety copy is stale
                s.discard_autosave();
                self.prefs.remember(path);
                true
            }
            Err(e) => {
                log::error!("save failed: {e}");
                false
            }
        }
    }

    /// Run a native file dialog on its own thread. The system picker blocks
    /// until it closes, and on the UI thread the desktop calls the window
    /// "not responding"; this way the editor keeps drawing underneath.
    pub(crate) fn pick_async(
        &mut self,
        why: PickFor,
        dialog: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        if self.dialog_pick.is_some() || self.picking.is_some() {
            log::info!("a file dialog is already open");
            if let PickFor::ExportMoc3(dlg) | PickFor::ExportCmo3(dlg) = why {
                self.export_dlg = Some(*dlg);
            }
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("file-dialog".into()).spawn(move || {
            let _ = tx.send(dialog());
        });
        match spawned {
            Ok(_) => self.dialog_pick = Some((why, rx)),
            Err(e) => log::error!("could not open the file dialog: {e}"),
        }
    }

    /// A background file dialog answered: finish what it was opened for.
    pub(super) fn finish_pick(&mut self, ctx: &egui::Context, why: PickFor, path: Option<PathBuf>) {
        match (why, path) {
            (PickFor::SaveAs { then_close }, Some(path)) => {
                if self.save_session_to(path)
                    && let Some(action) = then_close
                {
                    self.finish_close(ctx, action);
                }
            }
            // cancelled out of an Unsaved Changes save: ask again
            (PickFor::SaveAs { then_close: Some(action) }, None) => {
                self.confirm_close = Some(action);
            }
            (PickFor::ExportImage(w, j, t), Some(path)) => self.export_image_to(path, w, j, t),
            (PickFor::RenderFolder, Some(dir)) => {
                if let Some(w) = &mut self.render_win {
                    w.set_folder(dir.clone());
                }
                self.prefs.render.folder = Some(dir);
                self.prefs.save();
            }
            (PickFor::ExportMoc3(dlg), Some(dir)) => self.export_moc3_to(&dlg, &dir),
            // a cancelled folder pick leaves the export dialog as it was
            (PickFor::ExportMoc3(dlg), None) => self.export_dlg = Some(*dlg),
            (PickFor::ExportCmo3(dlg), Some(path)) => self.export_cmo3_to(&dlg, &path),
            (PickFor::ExportCmo3(dlg), None) => self.export_dlg = Some(*dlg),
            (PickFor::WorkspaceExport, Some(path)) => {
                match serde_json::to_vec_pretty(&self.layout) {
                    Ok(bytes) => match std::fs::write(&path, bytes) {
                        Ok(()) => log::info!("workspace exported to {}", path.display()),
                        Err(e) => log::error!("workspace export: {e}"),
                    },
                    Err(e) => log::error!("workspace export: {e}"),
                }
            }
            (PickFor::ImportMotion, Some(path)) => self.import_motion(&path),
            (PickFor::ImportAudio, Some(path)) => self.import_audio(&path),
            (PickFor::ReimportPaint, Some(path)) => {
                if self.mesh_edit.is_some() {
                    log::warn!("leave Mesh Edit before re-importing artwork");
                } else if let Some(s) = &mut self.session {
                    match s.reimport_paint(ctx, &path) {
                        Ok(r) => {
                            log::info!("re-imported {}: new art on {} mesh(es)", r.file, r.updated);
                            if !r.new_layers.is_empty() {
                                log::warn!(
                                    "{} layer(s) match no mesh (use Import PSD to add them): {}",
                                    r.new_layers.len(),
                                    r.new_layers.join(", ")
                                );
                            }
                            if !r.missing.is_empty() {
                                log::warn!(
                                    "{} mesh(es) found no layer and kept their old art: {}",
                                    r.missing.len(),
                                    r.missing.join(", ")
                                );
                            }
                            self.mesh_art = None;
                        }
                        Err(e) => log::error!("re-import artwork: {e}"),
                    }
                }
            }
            (PickFor::ImportPaint, Some(path)) => {
                if self.mesh_edit.is_some() {
                    log::warn!("leave Mesh Edit before importing artwork");
                } else if let Some(s) = &mut self.session {
                    match s.import_paint(ctx, &path) {
                        Ok(file) => {
                            log::info!("imported artwork from {file}");
                            self.mesh_drag = None;
                            self.mesh_art = None;
                        }
                        Err(e) => log::error!("import artwork: {e}"),
                    }
                }
            }
            (PickFor::ImportImage, Some(path)) => {
                if self.mesh_edit.is_some() {
                    log::warn!("leave Mesh Edit before importing an image");
                } else if let Some(s) = &mut self.session {
                    match s.import_image(ctx, &path) {
                        Ok(file) => {
                            log::info!("imported {file} as a layer");
                            self.mesh_drag = None;
                            self.mesh_art = None;
                        }
                        Err(e) => log::error!("import image: {e}"),
                    }
                }
            }
            (PickFor::ExportControllers, Some(path)) => self.pc_export_to(&path),
            (PickFor::ImportControllers, Some(path)) => self.pc_import_from(&path),
            (PickFor::ImportGuideImage, Some(path)) => {
                if let Some(s) = &mut self.session {
                    match s.add_guide_image(&path) {
                        Ok(file) => {
                            log::info!("added {file} as a guide image");
                            self.show_guide_images = true;
                        }
                        Err(e) => log::error!("guide image: {e}"),
                    }
                }
            }
            (PickFor::WorkspaceImport, Some(path)) => {
                match std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| serde_json::from_slice::<DockNode>(&b).map_err(|e| e.to_string()))
                {
                    Ok(layout) => {
                        self.layout = layout;
                        self.save_layout();
                        log::info!("workspace imported from {}", path.display());
                    }
                    Err(e) => log::error!("workspace import: {e}"),
                }
            }
            _ => {}
        }
    }

    /// Add a sound file as a layer of the current composition, at the
    /// playhead; with no composition open, a new one named after the file,
    /// as long as the sound, takes it.
    pub(super) fn import_audio(&mut self, path: &Path) {
        let Some(s) = &mut self.session else { return };
        let rel = s.audio_rel(path);
        if let Err(e) = s.load_audio(&rel) {
            log::error!("import audio {}: {e}", path.display());
            return;
        }
        let len = s.audio.get(&rel).map_or(1.0, |c| c.len()).max(1.0 / 30.0);
        let stem = path.file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let ci = match s.current_comp.filter(|ci| *ci < s.compositions.len()) {
            Some(ci) => ci,
            None => {
                let fps = s.current_anim.and_then(|i| s.animations.get(i)).map_or(30.0, |a| a.fps);
                s.compositions.push(ayatsuri_format::Composition {
                    name: if stem.is_empty() { "comp".into() } else { stem.clone() },
                    fps,
                    duration: len,
                    looped: false,
                    ..ayatsuri_format::Composition::default()
                });
                let ci = s.compositions.len() - 1;
                s.current_comp = Some(ci);
                self.anim_time = 0.0;
                ci
            }
        };
        let at = self.anim_time.max(0.0);
        if let Some(c) = s.compositions.get(ci).cloned() {
            self.timeline.remember_comp(ci, &c, None);
        }
        if let Some(c) = s.compositions.get_mut(ci) {
            c.layers.insert(
                0,
                ayatsuri_format::Layer {
                    source: ayatsuri_format::LayerSource::Audio(rel.clone()),
                    start: at.min(c.duration),
                    out_point: len,
                    ..ayatsuri_format::Layer::default()
                },
            );
            if c.duration < at + len {
                c.duration = at + len;
            }
        }
        s.modified = true;
        self.anim_applied = f32::NAN;
        if !self.layout.contains(PanelKind::Timeline) {
            self.layout.open_near(PanelKind::Timeline, PanelKind::Viewport);
        }
        log::info!("audio {rel} added to the composition");
    }

    /// Add a motion3.json to the open model as a new scene.
    pub(super) fn import_motion(&mut self, path: &Path) {
        let Some(s) = &mut self.session else { return };
        let name = crate::session::motion_name(path);
        match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| ayatsuri_import::from_motion3(&b, &name).map_err(|e| e.to_string()))
        {
            Ok(a) => {
                log::info!("imported motion {} ({} curves)", a.name, a.curves.len());
                s.animations.push(a);
                s.current_anim = Some(s.animations.len().saturating_sub(1));
                s.current_comp = None;
                s.modified = true;
                self.anim_time = 0.0;
                self.anim_applied = f32::NAN;
            }
            Err(e) => log::error!("import motion {}: {e}", path.display()),
        }
    }

    /// Close the model (0) or the window (1) after Unsaved Changes.
    pub(super) fn finish_close(&mut self, ctx: &egui::Context, action: u8) {
        self.confirm_close = None;
        if action == 1 {
            self.force_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.close_session();
        }
    }

    pub(super) fn set_workspace(&mut self, w: Workspace) {
        match &w {
            Workspace::Modeling => log::info!("workspace: Modeling"),
            Workspace::Animation => log::info!("workspace: Animation"),
            Workspace::Custom(i) => match self.prefs.custom_workspaces.get(*i) {
                Some((name, _)) => log::info!("workspace: {name}"),
                None => log::warn!("workspace {i} is gone; using the default layout"),
            },
        }
        self.save_layout();
        self.layout = match &w {
            Workspace::Modeling => {
                self.prefs.workspace_modeling.clone().unwrap_or_else(dock::default_workspace)
            }
            Workspace::Animation => {
                self.prefs.workspace_animation.clone().unwrap_or_else(dock::animation_workspace)
            }
            Workspace::Custom(i) => self
                .prefs
                .custom_workspaces
                .get(*i)
                .map(|(_, l)| l.clone())
                .unwrap_or_else(dock::default_workspace),
        };
        // the Animation workspace opens on the first composition, the
        // whole piece, and falls back to the first scene when there is none
        if w == Workspace::Animation
            && let Some(s) = &mut self.session
            && s.current_comp.is_none()
            && !s.compositions.is_empty()
        {
            s.current_comp = Some(0);
            self.anim_time = 0.0;
            self.anim_applied = f32::NAN;
        }
        self.workspace = w;
        self.last_layout = self.layout.clone();
    }

    pub(super) fn reset_workspace(&mut self) {
        log::info!("workspace layout reset");
        self.layout = match self.workspace {
            Workspace::Modeling | Workspace::Custom(_) => dock::default_workspace(),
            Workspace::Animation => dock::animation_workspace(),
        };
        self.save_layout();
    }

    pub(super) fn save_layout(&mut self) {
        match self.workspace {
            Workspace::Modeling => self.prefs.workspace_modeling = Some(self.layout.clone()),
            Workspace::Animation => self.prefs.workspace_animation = Some(self.layout.clone()),
            Workspace::Custom(i) => {
                if let Some((_, l)) = self.prefs.custom_workspaces.get_mut(i) {
                    *l = self.layout.clone();
                }
            }
        }
        self.prefs.save();
        self.last_layout = self.layout.clone();
    }

    /// Hand the GPU the full texture pages residency let go this frame.
    /// The app calls it after every frame, painted or not, so a minimised
    /// or idle window gives its video memory back.
    pub fn apply_gpu_drops(&mut self, render: Option<&egui_wgpu::RenderState>) {
        let Some(s) = &mut self.session else { return };
        if s.gpu_drop.is_empty() {
            return;
        }
        let Some(render) = render else { return };
        let pages = std::mem::take(&mut s.gpu_drop);
        let mut r = render.renderer.write();
        if let Some(gpu) = r.callback_resources.get_mut::<ayatsuri_render::GpuRenderer>() {
            gpu.drop_full_pages(&pages);
            log::debug!("{} full texture page(s) given back", pages.len());
        }
    }
}
