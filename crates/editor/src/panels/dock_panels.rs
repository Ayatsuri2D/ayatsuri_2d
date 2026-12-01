// Dock panel dispatch and the Animation palette windows.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn panel_contents(&mut self, ui: &mut Ui, p: PanelKind, content: Rect) {
        if p == PanelKind::Viewport {
            let mut view = content;
            if self.prefs.toolbar_docked && self.session.is_some() {
                let bar = Rect::from_min_size(content.min, vec2(content.width(), 34.0));
                view = Rect::from_min_max(pos2(content.min.x, bar.max.y), content.max);
                // the whole bar, blank space included, takes the right-click
                ui.interact(bar, ui.id().with("tools-docked-bar"), Sense::click())
                    .context_menu(|ui| self.toolbar_menu(ui));
                ui.painter().rect_filled(bar, 0.0, theme::pal().panel_bg);
                ui.painter().line_segment(
                    [bar.left_bottom(), bar.right_bottom()],
                    Stroke::new(1.0, theme::pal().border),
                );
                let mut strip =
                    ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 4.0))));
                strip.spacing_mut().item_spacing = vec2(3.0, 0.0);
                strip.horizontal_centered(|ui| {
                    self.tool_strip(ui);
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::tr(self.tool.label()))
                            .size(11.0)
                            .color(theme::pal().text_faint),
                    );
                });
            }
            self.viewport(ui, view);
            return;
        }
        let inner = content.shrink(4.0);
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        let ui = &mut child;
        ui.set_clip_rect(inner);
        match p {
            PanelKind::Parameters => self.parameters_panel(ui),
            PanelKind::Parts => self.parts_panel(ui),
            PanelKind::Deformers => self.deformers_panel(ui),
            PanelKind::Bones => self.bones_panel(ui),
            PanelKind::Textures => self.textures_panel(ui),
            PanelKind::Inspector => self.inspector_panel(ui),
            PanelKind::ToolDetails => self.tool_details_panel(ui),
            PanelKind::Timeline => self.timeline_panel(ui),
            PanelKind::Expressions => {
                if let Some(s) = &mut self.session {
                    self.expressions.show(ui, s);
                } else {
                    ui.weak(crate::i18n::tr("No model loaded."));
                }
            }
            PanelKind::Mixer => {
                if let Some(s) = &mut self.session {
                    let mut vol = self.prefs.audio_volume.unwrap_or(100);
                    let route = self
                        .audio_out
                        .as_ref()
                        .map(|o| o.describe.clone())
                        .or_else(|| self.prefs.audio_device.clone())
                        .unwrap_or_else(|| crate::i18n::tr("System default").to_string());
                    let levels =
                        self.audio_out.as_ref().map(|o| o.take_levels()).unwrap_or_default();
                    let changed =
                        self.mixer.show(ui, s, &mut self.timeline, &mut vol, levels, &route);
                    if self.anim_playing {
                        ui.ctx().request_repaint();
                    }
                    if changed.master {
                        self.prefs.audio_volume = Some(vol);
                        self.prefs.save();
                        if let Some(out) = &self.audio_out {
                            out.set_volume(vol as f32 / 100.0);
                        }
                    }
                } else {
                    ui.weak(crate::i18n::tr("No model loaded."));
                }
            }
            PanelKind::Log => {
                ui.horizontal(|ui| {
                    ui.weak(crate::i18n::tr("Show:"));
                    for (name, lv) in [
                        ("Error", log::Level::Error),
                        ("Warn", log::Level::Warn),
                        ("Info", log::Level::Info),
                        ("Debug", log::Level::Debug),
                    ] {
                        if ui.selectable_label(self.log_view == lv, crate::i18n::tr(name)).clicked()
                        {
                            self.log_view = lv;
                        }
                    }
                    if let Some(p) = logging::log_path() {
                        ui.weak(format!("· {}", p.display()));
                    }
                });
                ui.separator();
                ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in logging::lines(self.log_view) {
                        ui.label(
                            egui::RichText::new(line)
                                .size(10.5)
                                .family(egui::FontFamily::Monospace),
                        );
                    }
                });
            }
            PanelKind::Viewport => {}
        }
    }

    // ---- Timeline ------------------------------------------------------------

    pub(super) fn timeline_panel(&mut self, ui: &mut Ui) {
        let Some(s) = &mut self.session else {
            ui.weak(crate::i18n::tr("No model loaded."));
            return;
        };
        let mut tp = crate::timeline::Transport {
            time: &mut self.anim_time,
            playing: &mut self.anim_playing,
            autokey: &mut self.anim_autokey,
            applied: &mut self.anim_applied,
            sel_param: &mut self.sel_param,
        };
        match self.timeline.show(ui, s, &mut tp) {
            Some(crate::timeline::Request::NewScene) => {
                self.new_anim = Some(AnimNew {
                    name: "idle".into(),
                    fps: 30.0,
                    duration: 3.0,
                    looped: true,
                    comp: false,
                });
            }
            Some(crate::timeline::Request::NewComp) => {
                self.new_anim = Some(AnimNew {
                    name: "comp".into(),
                    fps: 30.0,
                    duration: 5.0,
                    looped: false,
                    comp: true,
                });
            }
            Some(crate::timeline::Request::ImportAudio) => self.pick_audio(),
            Some(crate::timeline::Request::EditDetails) => self.open_anim_details(),
            None => {}
        }
    }

    /// File > Import Audio: pick a sound file for the current composition.
    pub(super) fn pick_audio(&mut self) {
        self.pick_async(PickFor::ImportAudio, || {
            rfd::FileDialog::new()
                .add_filter("Audio", &["wav", "mp3", "flac", "ogg", "oga"])
                .set_title(crate::i18n::tr("Import Audio…"))
                .pick_file()
        });
    }

    /// Animation > Edit Animation Details, for the composition on show,
    /// else the scene.
    pub(super) fn open_anim_details(&mut self) {
        let current = self.session.as_ref().and_then(|s| {
            if let Some(c) = s.current_comp.and_then(|i| s.compositions.get(i)) {
                Some((c.name.clone(), c.fps, c.duration, c.looped))
            } else {
                s.current_anim
                    .and_then(|i| s.animations.get(i))
                    .map(|a| (a.name.clone(), a.fps, a.duration, a.looped))
            }
        });
        if let Some((name, fps, duration, looped)) = current {
            self.anim_details = Some(AnimDetails { name, fps, duration, looped, frames: 1 });
        }
    }

    /// Animation > Edit Animation Details: the current scene's or
    /// composition's name, rate, length and loop, applied as one undo step
    /// of the Timeline; frames open up or come out at the playhead.
    pub(super) fn anim_details_window(&mut self, ui: &mut Ui) {
        let Some(d) = &mut self.anim_details else { return };
        let mut open = true;
        let mut apply = false;
        let mut ripple = 0i64;
        crate::windows::Dialog::new(crate::i18n::tr("Animation details")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                crate::windows::form(ui, "adetails", |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.text_edit_singleline(&mut d.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("FPS"));
                    ui.add(egui::DragValue::new(&mut d.fps).range(1.0..=120.0));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Length"));
                    ui.add(
                        egui::DragValue::new(&mut d.duration)
                            .range(0.1..=600.0)
                            .speed(0.05)
                            .suffix(" s"),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Loop"));
                    ui.checkbox(&mut d.looped, "");
                    ui.end_row();
                    ui.label(crate::i18n::tr("Frames at the playhead"));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut d.frames).range(1..=600));
                        if ui
                            .button(crate::i18n::tr("Insert"))
                            .on_hover_text(crate::i18n::tr(
                                "Open up frames at the playhead; later keys move on.",
                            ))
                            .clicked()
                        {
                            ripple = d.frames;
                        }
                        if ui
                            .button(crate::i18n::tr("Remove"))
                            .on_hover_text(crate::i18n::tr(
                                "Take frames out at the playhead; later keys move back.",
                            ))
                            .clicked()
                        {
                            ripple = -d.frames;
                        }
                    });
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Apply")).clicked() {
                        apply = true;
                    }
                });
            },
        );
        if ripple != 0 {
            self.timeline.ripple(ripple);
            if let Some(s) = &self.session {
                // the dialog's length follows the ripple
                let fps = s
                    .current_comp
                    .and_then(|i| s.compositions.get(i))
                    .map(|c| c.fps)
                    .or_else(|| s.current_anim.and_then(|i| s.animations.get(i)).map(|a| a.fps))
                    .unwrap_or(30.0)
                    .max(1.0);
                if let Some(d) = &mut self.anim_details {
                    d.duration = (d.duration + ripple as f32 / fps).max(1.0 / fps);
                }
            }
        }
        if apply && let (Some(d), Some(s)) = (self.anim_details.take(), &mut self.session) {
            let name = if d.name.trim().is_empty() { "motion".to_string() } else { d.name.clone() };
            log::info!("{name}: {} fps, {:.2} s, looped {}", d.fps, d.duration, d.looped);
            if let Some(ci) = s.current_comp {
                if let Some(c) = s.compositions.get(ci).cloned() {
                    self.timeline.remember_comp(ci, &c, None);
                    let old = c.name.clone();
                    if let Some(c) = s.compositions.get_mut(ci) {
                        c.name = name.clone();
                        c.fps = d.fps.max(1.0);
                        c.duration = d.duration.max(1.0 / c.fps);
                        c.looped = d.looped;
                    }
                    if old != name {
                        rename_source(s, &old, &name, true);
                    }
                }
            } else if let Some(ai) = s.current_anim
                && let Some(a) = s.animations.get(ai).cloned()
            {
                self.timeline.remember(ai, &a, None);
                let old = a.name.clone();
                if let Some(a) = s.animations.get_mut(ai) {
                    a.name = name.clone();
                    a.fps = d.fps.max(1.0);
                    a.duration = d.duration.max(1.0 / a.fps);
                    a.looped = d.looped;
                    if let Some((w0, w1)) = a.work_area {
                        a.work_area = Some((w0.min(a.duration), w1.min(a.duration)));
                    }
                }
                if old != name {
                    rename_source(s, &old, &name, false);
                }
            }
            s.modified = true;
            self.anim_applied = f32::NAN;
        } else if !open {
            self.anim_details = None;
        }
    }

    pub(super) fn new_anim_window(&mut self, ui: &mut Ui) {
        let Some(new) = &mut self.new_anim else { return };
        let mut open = true;
        let mut create = false;
        let title = if new.comp { "New Composition" } else { "New Animation" };
        crate::windows::Dialog::new(crate::i18n::tr(title)).open(&mut open).show(ui.ctx(), |ui| {
            crate::windows::form(ui, "anew", |ui| {
                ui.label(crate::i18n::tr("Name"));
                ui.text_edit_singleline(&mut new.name);
                ui.end_row();
                ui.label(crate::i18n::tr("FPS"));
                ui.add(egui::DragValue::new(&mut new.fps).range(1.0..=120.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Length"));
                ui.add(
                    egui::DragValue::new(&mut new.duration)
                        .range(0.1..=600.0)
                        .speed(0.05)
                        .suffix(" s"),
                );
                ui.end_row();
                ui.label(crate::i18n::tr("Loop"));
                ui.checkbox(&mut new.looped, "");
                ui.end_row();
            });
            ui.weak(crate::i18n::tr(if new.comp {
                "Saved inside the .aom; exported baked as motions/<name>.motion3.json."
            } else {
                "Saved inside the .aom; exported as motions/<name>.motion3.json."
            }));
            if ui.button(crate::i18n::tr("Create")).clicked() {
                create = true;
            }
        });
        if create {
            if let (Some(n), Some(s)) = (self.new_anim.take(), &mut self.session) {
                let name = if n.name.trim().is_empty() {
                    if n.comp { "comp".into() } else { "motion".into() }
                } else {
                    n.name
                };
                if n.comp {
                    s.compositions.push(ayatsuri_format::Composition {
                        name: name.clone(),
                        fps: n.fps,
                        duration: n.duration,
                        looped: n.looped,
                        ..ayatsuri_format::Composition::default()
                    });
                    s.current_comp = Some(s.compositions.len() - 1);
                } else {
                    s.animations.push(ayatsuri_format::Animation {
                        name: name.clone(),
                        fps: n.fps,
                        duration: n.duration,
                        looped: n.looped,
                        ..ayatsuri_format::Animation::default()
                    });
                    s.current_anim = Some(s.animations.len() - 1);
                    s.current_comp = None;
                }
                s.modified = true;
                self.anim_time = 0.0;
                self.anim_applied = f32::NAN;
                if !self.layout.contains(PanelKind::Timeline) {
                    self.layout.open_near(PanelKind::Timeline, PanelKind::Viewport);
                }
                log::info!("animation {name} created");
            }
        } else if !open {
            self.new_anim = None;
        }
    }
}
