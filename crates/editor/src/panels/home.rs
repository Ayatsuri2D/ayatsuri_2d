// The Home screen: recent projects, thumbnails, the logo.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn home(&mut self, ui: &mut Ui) {
        if self.prefs.extras_on() {
            self.doro.home_input(ui.ctx());
        }
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, theme::pal().chrome);
        // a Photoshop-style home: brand band, actions, recents with previews
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), 150.0));
        ui.painter().rect_filled(band, 0.0, theme::pal().header);
        // a quiet accent wash fading across the header, Adobe style. The
        // whole fade spans only a dozen 8-bit shades, so drawn directly each
        // shade shows as a flat stripe; baking it with per-pixel noise lets
        // the eye average neighbouring shades into a smooth ramp
        let ppp = ui.ctx().pixels_per_point();
        let key = WashKey {
            w: (band.width() * ppp).round().max(1.0) as u32,
            h: (band.height() * ppp).round().max(1.0) as u32,
            base: theme::pal().header.to_array(),
            accent: theme::pal().accent.to_array(),
        };
        if self.home_wash.as_ref().is_none_or(|(k, _)| *k != key) {
            let img = dithered_wash(&key);
            let tex = ui.ctx().load_texture("home-wash", img, egui::TextureOptions::NEAREST);
            self.home_wash = Some((key, tex));
        }
        if let Some((_, tex)) = &self.home_wash {
            ui.painter().image(
                tex.id(),
                band,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        ui.painter().line_segment(
            [band.left_bottom(), band.right_bottom()],
            Stroke::new(1.0, theme::pal().border),
        );
        match self.logo_texture(&ui.ctx().clone()) {
            Some(id) => {
                // the full wordmark, scaled to sit comfortably in the band
                let h = 64.0;
                let aspect = self
                    .logo
                    .as_ref()
                    .map(|c| {
                        let sz = c.handle.size_vec2();
                        if sz.y > 0.0 { sz.x / sz.y } else { 4.0 }
                    })
                    .unwrap_or(4.0);
                let draw = Rect::from_min_size(
                    pos2(band.min.x + 36.0, band.center().y - h * 0.5 - 10.0),
                    vec2(h * aspect, h),
                );
                ui.painter().image(
                    id,
                    draw,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                ui.painter().text(
                    pos2(band.min.x + 36.0, band.center().y - 10.0),
                    Align2::LEFT_CENTER,
                    "操り2D",
                    FontId::proportional(40.0),
                    theme::pal().accent,
                );
            }
        }
        ui.painter().text(
            pos2(band.min.x + 38.0, band.max.y - 24.0),
            Align2::LEFT_CENTER,
            crate::i18n::trf(
                "Ayatsuri2D {version} · open 2D puppet studio",
                &[("version", &env!("CARGO_PKG_VERSION"))],
            ),
            FontId::proportional(12.5),
            theme::pal().text_faint,
        );

        let body = Rect::from_min_max(pos2(rect.min.x + 36.0, band.max.y + 18.0), rect.max);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(body));
        ui.horizontal(|ui| {
            if ui.add_sized([150.0, 34.0], egui::Button::new(crate::i18n::tr("Open…"))).clicked()
            {
                self.import_dialog(&ui.ctx().clone());
            }
            if ui
                .add_sized([150.0, 34.0], egui::Button::new(crate::i18n::tr("New project…")))
                .clicked()
            {
                self.new_model = Some(ModelNew::default());
            }
            ui.add_space(10.0);
            ui.weak(crate::i18n::tr("or drop a .aom / .moc3 / .model3.json anywhere"));
        });
        if let Some(note) = &self.home_note {
            ui.add_space(6.0);
            ui.colored_label(theme::pal().rotation_red, note);
        }
        ui.add_space(16.0);

        if self.prefs.recents.is_empty() {
            ui.weak(crate::i18n::tr("Models you open appear here."));
            return;
        }
        ui.label(egui::RichText::new(crate::i18n::tr("Recent")).size(13.0).strong());
        ui.add_space(8.0);
        let recents: Vec<PathBuf> = self.prefs.recents.iter().take(8).cloned().collect();
        let mut open_this: Option<PathBuf> = None;
        let mut card_cmd: Option<HomeCmd> = None;
        ScrollArea::vertical().id_salt("home-recents").show(&mut ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for r in &recents {
                    let card_w = 150.0;
                    let card_h = 230.0;
                    let (card, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                    let exists = r.exists();
                    resp.context_menu(|ui| home_card_menu(ui, r, exists, &mut card_cmd));
                    let hovered = resp.hovered();
                    ui.painter().rect_filled(
                        card,
                        6.0,
                        if hovered { theme::pal().select } else { theme::pal().panel_bg },
                    );
                    ui.painter().rect_stroke(
                        card,
                        6.0,
                        Stroke::new(
                            1.0,
                            if hovered { theme::pal().accent } else { theme::pal().border },
                        ),
                        StrokeKind::Inside,
                    );
                    let thumb_rect = Rect::from_min_size(
                        card.min + vec2(7.0, 7.0),
                        vec2(card_w - 14.0, card_h - 44.0),
                    );
                    match self.home_thumb(&ui.ctx().clone(), r) {
                        Some((id, size)) => {
                            // fit, keep aspect
                            let s = (thumb_rect.width() / size.x).min(thumb_rect.height() / size.y);
                            let draw = Rect::from_center_size(
                                thumb_rect.center(),
                                vec2(size.x * s, size.y * s),
                            );
                            ui.painter().image(
                                id,
                                draw,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        None => {
                            ui.painter().text(
                                thumb_rect.center(),
                                Align2::CENTER_CENTER,
                                "操",
                                FontId::proportional(42.0),
                                theme::pal().text_faint,
                            );
                        }
                    }
                    let name = card_name(r);
                    ui.painter().text(
                        pos2(card.center().x, card.max.y - 20.0),
                        Align2::CENTER_CENTER,
                        truncate(&name, 16),
                        FontId::proportional(12.0),
                        theme::pal().text,
                    );
                    if !exists {
                        // moved or deleted since: say so, the menu offers removal
                        ui.painter().rect_filled(
                            card,
                            6.0,
                            theme::pal().chrome.gamma_multiply(0.7),
                        );
                        ui.painter().text(
                            card.center(),
                            Align2::CENTER_CENTER,
                            crate::i18n::tr("File not found"),
                            FontId::proportional(12.0),
                            theme::pal().text_faint,
                        );
                    }
                    let resp = resp.on_hover_text(r.display().to_string());
                    if resp.clicked() && exists {
                        open_this = Some(r.clone());
                    }
                }
            });
        });
        if let Some(path) = open_this {
            self.import(&ui.ctx().clone(), path);
        }
        if let Some(cmd) = card_cmd {
            self.run_home_cmd(&ui.ctx().clone(), cmd);
        }
        self.home_rename_window(&ui.ctx().clone());
    }

    pub(super) fn run_home_cmd(&mut self, ctx: &egui::Context, cmd: HomeCmd) {
        self.home_note = None;
        match cmd {
            HomeCmd::Open(p) => self.import(ctx, p),
            HomeCmd::OpenNewWindow(p) => {
                let spawned = std::env::current_exe()
                    .and_then(|exe| std::process::Command::new(exe).arg(&p).spawn());
                if let Err(e) = spawned {
                    self.home_note = Some(crate::i18n::trf(
                        "Could not open a new window: {error}",
                        &[("error", &e)],
                    ));
                }
            }
            HomeCmd::ShowInFolder(p) => {
                if let Err(e) = show_in_folder(&p) {
                    self.home_note = Some(crate::i18n::trf(
                        "Could not open the folder: {error}",
                        &[("error", &e)],
                    ));
                }
            }
            HomeCmd::CopyPath(p) => ctx.copy_text(p.display().to_string()),
            HomeCmd::Rename(p) => {
                let name = card_name(&p);
                self.home_rename = Some((p, name));
            }
            HomeCmd::Duplicate(p) => match duplicate_file(&p) {
                Ok(copy) => {
                    // a copy is new work: list it right after the original
                    let at = self.prefs.recents.iter().position(|r| r == &p).map_or(0, |i| i + 1);
                    self.prefs.recents.insert(at.min(self.prefs.recents.len()), copy);
                    self.prefs.recents.truncate(8);
                    self.prefs.save();
                }
                Err(e) => {
                    self.home_note =
                        Some(crate::i18n::trf("Could not duplicate: {error}", &[("error", &e)]))
                }
            },
            HomeCmd::Remove(p) => {
                self.prefs.recents.retain(|r| r != &p);
                self.home_thumbs.remove(&p);
                self.prefs.save();
            }
            HomeCmd::RemoveMissing => {
                self.prefs.recents.retain(|r| r.exists());
                self.prefs.save();
            }
            HomeCmd::ClearAll => {
                self.prefs.recents.clear();
                self.home_thumbs.clear();
                self.prefs.save();
            }
        }
    }

    /// Rename a recent file on disk, keeping its extension (all of it, so
    /// `.model3.json` stays whole), its place in the list and its preview.
    pub(super) fn home_rename_window(&mut self, ctx: &egui::Context) {
        let Some((path, mut name)) = self.home_rename.take() else { return };
        let mut keep = true;
        let mut commit = false;
        crate::windows::Dialog::new(crate::i18n::tr("Rename")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0));
                if !edit.has_focus() && !edit.lost_focus() {
                    edit.request_focus();
                }
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    commit = true;
                }
                ui.weak(full_extension(&path));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Rename")).clicked() {
                    commit = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    keep = false;
                }
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep = false;
        }
        if commit {
            match rename_file(&path, name.trim()) {
                Ok(new) => {
                    for r in &mut self.prefs.recents {
                        if *r == path {
                            *r = new.clone();
                        }
                    }
                    self.home_thumbs.remove(&path);
                    self.prefs.save();
                }
                Err(e) => {
                    self.home_note =
                        Some(crate::i18n::trf("Could not rename: {error}", &[("error", &e)]))
                }
            }
            keep = false;
        }
        if keep {
            self.home_rename = Some((path, name));
        }
    }

    /// Cached home-screen preview for a recent file, loaded lazily.
    pub(super) fn home_thumb(
        &mut self,
        ctx: &egui::Context,
        source: &PathBuf,
    ) -> Option<(egui::TextureId, Vec2)> {
        if let Some(entry) = self.home_thumbs.get(source) {
            return entry.as_ref().map(|t| (t.id(), t.size_vec2()));
        }
        let loaded = crate::thumb::cache_path(source)
            .filter(|p| p.exists())
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| image::load_from_memory(&b).ok())
            .map(|img| {
                let img = img.into_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                ctx.load_texture("home-thumb", color, egui::TextureOptions::LINEAR)
            });
        let out = loaded.as_ref().map(|t| (t.id(), t.size_vec2()));
        self.home_thumbs.insert(source.clone(), loaded);
        out
    }
    pub(crate) fn logo_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        let want_dark = theme::is_dark();
        if let Some(c) = &self.logo
            && c.dark == want_dark
        {
            return Some(c.handle.id());
        }
        let bytes: &[u8] = if want_dark {
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/logo-dark.png"))
        } else {
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/logo-light.png"))
        };
        let img = image::load_from_memory(bytes).ok()?.into_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        let handle = ctx.load_texture("logo", color, egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.logo = Some(TextureHandleCache { dark: want_dark, handle });
        Some(id)
    }
}
