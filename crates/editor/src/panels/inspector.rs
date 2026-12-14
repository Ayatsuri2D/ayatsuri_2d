// The Inspector and Textures panels.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn inspector_panel(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("props").show(ui, |ui| self.inspector_contents(ui));
    }

    pub(super) fn inspector_contents(&mut self, ui: &mut Ui) {
        // a picked parameter controller shows first in the Animation workspace
        if self.pc_inspector(ui) {
            return;
        }
        let Some(s) = &mut self.session else {
            ui.weak(crate::i18n::tr("Nothing selected."));
            return;
        };
        // a glue being edited shows first, the way the reference inspector
        // switches to glue display
        if let Some(gi) = self.selected_glue
            && let Some(g) = s.puppet.model().glues.get(gi).cloned()
        {
            let mesh = |i: u32| s.mesh_name(i as usize);
            let (name_a, name_b) = (mesh(g.art_mesh_a), mesh(g.art_mesh_b));
            crate::windows::form(ui, "glue-props", |ui| {
                ui.weak(crate::i18n::tr("Glue"));
                ui.label(&g.id);
                ui.end_row();
                ui.weak(crate::i18n::tr("Mesh A (red)"));
                ui.label(&name_a);
                ui.end_row();
                ui.weak(crate::i18n::tr("Mesh B (green)"));
                ui.label(&name_b);
                ui.end_row();
                ui.weak(crate::i18n::tr("Bound pairs"));
                ui.label((g.indices.len() / 2).to_string());
                ui.end_row();
                ui.weak(crate::i18n::tr("Compatibility"));
                let current = g.intensities.first().copied().unwrap_or(1.0);
                let mut v = self.glue_compat.unwrap_or(current);
                let r = ui.add(
                    egui::Slider::new(&mut v, 0.0..=1.0)
                        .custom_formatter(|x, _| format!("{:.0}%", x * 100.0)),
                );
                if r.changed() {
                    self.glue_compat = Some(v);
                }
                if (r.drag_stopped() || r.lost_focus())
                    && let Some(v) = self.glue_compat.take()
                    && s.edit(|m| ayatsuri_core::edit::set_glue_compatibility(m, gi, v))
                {
                    log::debug!("glue {gi}: compatibility {:.0}%", v * 100.0);
                }
                ui.end_row();
            });
            ui.weak(crate::i18n::tr(
                "Lower compatibility weakens the glue; key it per parameter for blends.",
            ));
            ui.separator();
        }
        let row = |ui: &mut Ui, k: &str, v: String| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [74.0, 16.0],
                    egui::Label::new(
                        egui::RichText::new(k).color(theme::pal().text_faint).size(11.0),
                    ),
                );
                ui.label(egui::RichText::new(v).size(11.5));
            });
        };
        match self.selected {
            Some(Sel::Mesh(i)) => {
                let Some(m) = s.puppet.model().art_meshes.get(i).cloned() else { return };
                row(ui, crate::i18n::tr("Name"), s.mesh_name(i));
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [74.0, 16.0],
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::tr("ID"))
                                .color(theme::pal().text_faint)
                                .size(11.0),
                        ),
                    );
                    ui.label(egui::RichText::new(&m.id).size(11.5));
                    if ui
                        .small_button(egui_phosphor::regular::COPY)
                        .on_hover_text(crate::i18n::tr(
                            "Copy this ID, to paste into another mesh's Clip by",
                        ))
                        .clicked()
                    {
                        ui.ctx().copy_text(m.id.clone());
                    }
                });
                row(
                    ui,
                    crate::i18n::tr("Part"),
                    m.parent_part
                        .and_then(|p| s.part_names.get(p as usize).cloned())
                        .unwrap_or_else(|| "-".into()),
                );
                row(
                    ui,
                    crate::i18n::tr("Deformer"),
                    m.parent_deformer
                        .and_then(|d| s.puppet.model().deformers.get(d as usize))
                        .map_or("-".into(), |d| d.id.clone()),
                );
                row(ui, crate::i18n::tr("Texture"), format!("{}", m.texture));
                row(ui, crate::i18n::tr("Vertices"), format!("{}", m.vertex_count));
                let stack = s.puppet.drawables().position(|d| d.mesh == i);
                row(
                    ui,
                    crate::i18n::tr("Render #"),
                    stack.map_or(crate::i18n::tr("hidden").into(), |n| format!("{n}")),
                );
                ui.separator();

                // the editable half, like Cubism's inspector
                // with several meshes picked, opacity sets them all
                let mut picked: Vec<usize> = self.multi_sel.clone();
                if !picked.contains(&i) {
                    picked = vec![i];
                }
                picked.sort_unstable();
                picked.dedup();
                if picked.len() > 1 {
                    ui.weak(crate::i18n::trf(
                        "{count} meshes selected: opacity and keys apply to all",
                        &[("count", &picked.len())],
                    ));
                }
                let targets: Vec<ayatsuri_core::edit::Target> =
                    picked.iter().map(|&m| ayatsuri_core::edit::Target::ArtMesh(m)).collect();
                opacity_row(ui, s, &targets, self.sel_param);
                color_rows(
                    ui,
                    s,
                    &targets,
                    self.sel_param,
                    &mut self.color_pick,
                    &mut self.color_picked,
                );
                use ayatsuri_format::model::{Blend, flags};
                let blend = Blend::of(m.blend, m.flags);
                let mut new_blend = blend;
                blend_rows(ui, ("mesh", i), &mut new_blend);
                if !new_blend.legacy_bits().1 {
                    ui.horizontal(|ui| {
                        ui.add_space(78.0);
                        // wraps inside the panel, under the controls
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(crate::i18n::tr(
                                    "Kept by moc3 5.3; older versions draw the nearest of Normal, Add and Multiply",
                                ))
                                .weak(),
                            )
                            .wrap(),
                        );
                    });
                }
                let mut double_sided = m.flags & flags::DOUBLE_SIDED != 0;
                let mut inverted = m.flags & flags::INVERTED_MASK != 0;
                ui.horizontal(|ui| {
                    ui.add_space(78.0);
                    ui.checkbox(&mut double_sided, crate::i18n::tr("Double-sided"));
                });
                ui.horizontal(|ui| {
                    ui.add_space(78.0);
                    ui.checkbox(&mut inverted, crate::i18n::tr("Invert mask"));
                });
                let draw_order =
                    DrawOrderEdit::read(s, ayatsuri_core::edit::Target::ArtMesh(i), self.sel_param);
                let order = draw_order.row(ui, "");

                let mut new_flags = m.flags
                    & !(flags::BLEND_ADDITIVE
                        | flags::BLEND_MULTIPLICATIVE
                        | flags::DOUBLE_SIDED
                        | flags::INVERTED_MASK);
                new_flags |= new_blend.legacy_bits().0;
                if double_sided {
                    new_flags |= flags::DOUBLE_SIDED;
                }
                if inverted {
                    new_flags |= flags::INVERTED_MASK;
                }
                // clipping in one row, like Cubism's field: the masks as chips
                // (x takes one off), a field to type or paste IDs into with
                // suggestions, and picking on the canvas
                let mut masks = m.masks.clone();
                let picking = self.clip_pick == Some(i);
                let row = clip_by_row(ui, s, i, &masks, &mut self.clip_ids, picking);
                // with several meshes selected the field edits all of them
                let others: Vec<usize> = if self.multi_sel.contains(&i) {
                    self.multi_sel.iter().copied().filter(|&m| m != i).collect()
                } else {
                    Vec::new()
                };
                if row.toggle_pick {
                    self.clip_pick = if picking { None } else { Some(i) };
                    self.clip_also = others.clone();
                    self.tool = Tool::Arrow;
                }
                if let Some(next) = row.masks {
                    let (added, removed): (Vec<u32>, Vec<u32>) = (
                        next.iter().copied().filter(|x| !masks.contains(x)).collect(),
                        masks.iter().copied().filter(|x| !next.contains(x)).collect(),
                    );
                    masks = next;
                    let changed = s.edit(|model| {
                        let mut changed = ayatsuri_core::edit::set_masks(model, i, &masks);
                        for &o in &others {
                            let Some(mut list) = model.art_meshes.get(o).map(|m| m.masks.clone())
                            else {
                                continue;
                            };
                            list.retain(|x| !removed.contains(x));
                            for &a in &added {
                                if a as usize != o && !list.contains(&a) {
                                    list.push(a);
                                }
                            }
                            changed |= ayatsuri_core::edit::set_masks(model, o, &list);
                        }
                        changed
                    });
                    if changed {
                        log::info!(
                            "{} mesh(es) clip by {} mesh(es)",
                            others.len() + 1,
                            masks.len()
                        );
                    }
                }
                clip_rows(
                    ui,
                    s,
                    i,
                    &mut self.clip_group_name,
                    self.prefs.clip_groups_on(),
                    self.prefs.inherit_clip_on(),
                );

                if new_flags != m.flags || new_blend != blend || order.is_some() {
                    let changed = s.edit(|model| {
                        let Some(am) = model.art_meshes.get_mut(i) else { return false };
                        am.flags = new_flags;
                        am.blend = new_blend;
                        if let Some(order) = order {
                            draw_order.apply(model, order);
                        }
                        true
                    });
                    if changed {
                        log::debug!("mesh {i} properties changed");
                    }
                }
                ui.separator();
                original::inspector_rows(ui, s, ayatsuri_core::edit::Target::ArtMesh(i));
                if self.prefs.bones_on() {
                    bones::weight_rows(ui, s, i);
                }
            }
            Some(Sel::Deformer(i)) => {
                let name = s.deformer_names.get(i).cloned().unwrap_or_default();
                let Some(d) = s.puppet.model().deformers.get(i) else { return };
                row(ui, crate::i18n::tr("Name"), if name.is_empty() { "-".into() } else { name });
                row(ui, crate::i18n::tr("ID"), d.id.clone());
                row(
                    ui,
                    crate::i18n::tr("Part"),
                    d.parent_part
                        .and_then(|p| s.part_names.get(p as usize).cloned())
                        .unwrap_or_else(|| "-".into()),
                );
                row(
                    ui,
                    crate::i18n::tr("Deformer"),
                    d.parent_deformer
                        .and_then(|p| s.puppet.model().deformers.get(p as usize))
                        .map_or("-".into(), |p| p.id.clone()),
                );
                match &d.kind {
                    DeformerKind::Warp(w) => {
                        row(ui, crate::i18n::tr("Type"), crate::i18n::tr("Warp").into());
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [74.0, 16.0],
                                egui::Label::new(
                                    egui::RichText::new(crate::i18n::tr("Divisions"))
                                        .color(theme::pal().text_faint)
                                        .size(11.0),
                                ),
                            );
                            if ui
                                .small_button(format!("{} x {}", w.cols, w.rows))
                                .on_hover_text(crate::i18n::tr(
                                    "Change its conversion divisions; its shape is kept",
                                ))
                                .clicked()
                            {
                                self.def_division = Some((i, w.cols, w.rows));
                            }
                        });
                        row(ui, crate::i18n::tr("Keyforms"), format!("{}", w.opacities.len()));
                    }
                    DeformerKind::Rotation(r)
                    | DeformerKind::Bone(ayatsuri_format::model::BoneData {
                        rotation: r, ..
                    }) => {
                        let kind = if d.kind.is_bone() { "Bone" } else { "Rotation" };
                        row(ui, crate::i18n::tr("Type"), crate::i18n::tr(kind).into());
                        row(ui, crate::i18n::tr("Base angle"), format!("{:.1}", r.base_angle));
                        row(ui, crate::i18n::tr("Keyforms"), format!("{}", r.opacities.len()));
                    }
                }
                let bone_rows = d.kind.is_bone() && self.prefs.bones_on();
                let kids = s
                    .puppet
                    .model()
                    .art_meshes
                    .iter()
                    .filter(|m| m.parent_deformer == Some(i as u32))
                    .count();
                row(
                    ui,
                    crate::i18n::tr("Children"),
                    crate::i18n::trf("{count} meshes", &[("count", &kids)]),
                );
                ui.separator();
                opacity_row(ui, s, &[ayatsuri_core::edit::Target::Deformer(i)], self.sel_param);
                color_rows(
                    ui,
                    s,
                    &[ayatsuri_core::edit::Target::Deformer(i)],
                    self.sel_param,
                    &mut self.color_pick,
                    &mut self.color_picked,
                );
                // several bones picked: only what is simple to set on all
                let many: Vec<usize> = def_group(self.selected, &self.def_pick)
                    .into_iter()
                    .filter(|&b| {
                        s.puppet.model().deformers.get(b).is_some_and(|x| x.kind.is_bone())
                    })
                    .collect();
                if bone_rows && many.len() > 1 {
                    ui.separator();
                    bones::multi_rows(ui, s, &many);
                } else if bone_rows {
                    ui.separator();
                    bones::bone_rows(ui, s, i);
                    let chain = self.tool_opts.bones.ik_chain;
                    bones::target_row(ui, s, i, chain, &mut self.notice);
                    bones::ik_rows(ui, s, i, self.sel_param);
                    bones::switch_rows(ui, s, i);
                }
                ui.separator();
                original::inspector_rows(ui, s, ayatsuri_core::edit::Target::Deformer(i));
            }
            Some(Sel::Part(i)) => {
                let Some(p) = s.puppet.model().parts.get(i) else { return };
                row(ui, crate::i18n::tr("Name"), s.part_names.get(i).cloned().unwrap_or_default());
                row(ui, crate::i18n::tr("ID"), p.id.clone());
                row(
                    ui,
                    crate::i18n::tr("Parent"),
                    p.parent_part
                        .and_then(|q| s.part_names.get(q as usize).cloned())
                        .unwrap_or_else(|| "-".into()),
                );
                ui.separator();
                let mut opacity = s.puppet.part_user_opacity(i) * 100.0;
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [74.0, 16.0],
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::tr("View opacity"))
                                .color(theme::pal().text_faint)
                                .size(11.0),
                        ),
                    );
                    let slider =
                        egui::Slider::new(&mut opacity, 0.0..=100.0).suffix("%").fixed_decimals(0);
                    if ui
                        .add(slider)
                        .on_hover_text(crate::i18n::tr(
                            "Only changes what you see while editing; it is not saved or \
                             exported. To fade a part by a parameter, turn on Offscreen drawing \
                             and key its Opacity, or put its meshes under a deformer and key \
                             that deformer's Opacity.",
                        ))
                        .changed()
                    {
                        s.puppet.set_part_opacity(i, opacity / 100.0);
                        if let Some(f) = s.part_shown.get_mut(i) {
                            *f = opacity > 0.0;
                        }
                        s.dirty = true;
                    }
                });
                self.offscreen_rows(ui, i);
            }
            Some(Sel::Parameter(i)) => {
                let Some(p) = s.puppet.model().parameters.get(i) else { return };
                row(ui, crate::i18n::tr("Name"), s.param_names.get(i).cloned().unwrap_or_default());
                row(ui, crate::i18n::tr("ID"), p.id.clone());
                row(
                    ui,
                    crate::i18n::tr("Range"),
                    crate::i18n::trf("{from} to {to}", &[("from", &p.min), ("to", &p.max)]),
                );
                row(ui, crate::i18n::tr("Default"), format!("{}", p.default));
                row(
                    ui,
                    crate::i18n::tr("Keys"),
                    format!("{}", s.param_keys.get(i).map_or(0, Vec::len)),
                );
                row(
                    ui,
                    crate::i18n::tr("Repeat"),
                    if p.repeat {
                        crate::i18n::tr("yes").into()
                    } else {
                        crate::i18n::tr("no").into()
                    },
                );
            }
            None => {
                if self.multi_sel.len() > 1 {
                    ui.weak(crate::i18n::trf(
                        "{count} meshes selected",
                        &[("count", &self.multi_sel.len())],
                    ));
                } else {
                    ui.weak(crate::i18n::tr("Nothing selected."));
                }
            }
        }
    }
    /// Cubism 5.3's offscreen drawing on a part: the switch, then what the
    /// layer lands with (opacity keyed like any opacity, blend, mask).
    pub(super) fn offscreen_rows(&mut self, ui: &mut Ui, part: usize) {
        use ayatsuri_core::edit::Target;
        let sel_param = self.sel_param;
        let Some(s) = &mut self.session else { return };
        let Some(current) = s.puppet.model().parts.get(part).map(|p| p.offscreen.clone()) else {
            return;
        };
        ui.separator();
        let mut on = current.is_some();
        ui.horizontal(|ui| {
            ui.add_space(78.0);
            ui.checkbox(&mut on, crate::i18n::tr("Offscreen drawing")).on_hover_text(
                crate::i18n::tr(
                    "Draws the part's contents as one layer first, so its opacity, clipping \
                     and blend mode apply to the group as a whole. Its contents keep together \
                     in the draw order. Exports as moc3 5.3.",
                ),
            );
        });
        if on != current.is_some() && s.edit(|m| ayatsuri_core::edit::set_offscreen(m, part, on)) {
            log::info!("part {part}: offscreen drawing {}", if on { "on" } else { "off" });
            return;
        }
        let Some(o) = current else { return };
        opacity_row(ui, s, &[Target::Part(part)], sel_param);
        // the group sorts as one item at the part's own draw order
        let draw_order = DrawOrderEdit::read(s, Target::Part(part), sel_param);
        if let Some(order) = draw_order.row(
            ui,
            "Where the whole group draws among its neighbours; its contents keep their own order inside it",
        ) && s.edit(|m| draw_order.apply(m, order))
        {
            log::info!("part {part}: draw order {order:.0}");
        }
        let mut blend = o.blend;
        blend_rows(ui, ("part", part), &mut blend);
        let mut inverted = o.inverted;
        ui.horizontal(|ui| {
            ui.add_space(78.0);
            ui.checkbox(&mut inverted, crate::i18n::tr("Reverse mask"));
        });
        let mut masks = o.masks.clone();
        ui.horizontal_wrapped(|ui| {
            ui.add_sized(
                [74.0, 16.0],
                egui::Label::new(
                    egui::RichText::new(crate::i18n::tr("Clip by"))
                        .color(theme::pal().text_faint)
                        .size(11.0),
                ),
            );
            if masks.is_empty() {
                ui.weak(crate::i18n::tr("none"));
            }
            let mut drop: Option<usize> = None;
            for (at, &x) in masks.iter().enumerate() {
                let chip = egui::Button::new(
                    egui::RichText::new(format!("{}  ×", truncate(&s.mesh_name(x as usize), 18)))
                        .size(10.5),
                )
                .corner_radius(8.0)
                .small();
                if ui
                    .add(chip)
                    .on_hover_text(crate::i18n::tr("Stop clipping by this mesh"))
                    .clicked()
                {
                    drop = Some(at);
                }
            }
            if let Some(at) = drop {
                masks.remove(at);
            }
            search_menu(ui, "+", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.clip_search)
                        .hint_text(crate::i18n::tr("Search meshes"))
                        .desired_width(180.0),
                );
                let needle = self.clip_search.to_lowercase();
                let n = s.puppet.model().art_meshes.len();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    let free: Vec<usize> =
                        (0..n).filter(|&mi| !masks.contains(&(mi as u32))).collect();
                    for mi in free {
                        let name = s.mesh_name(mi);
                        if (needle.is_empty() || name.to_lowercase().contains(&needle))
                            && ui.button(name).clicked()
                        {
                            masks.push(mi as u32);
                            ui.close();
                        }
                    }
                });
            })
            .on_hover_text(crate::i18n::tr("Add a clipping mask from the list"));
        });
        if (blend != o.blend || inverted != o.inverted || masks != o.masks)
            && s.edit(|m| {
                let Some(off) = m.parts.get_mut(part).and_then(|p| p.offscreen.as_mut()) else {
                    return false;
                };
                off.blend = blend;
                off.inverted = inverted;
                off.masks = masks;
                true
            })
        {
            log::info!("part {part}: offscreen layer settings changed");
        }
    }

    pub(super) fn textures_panel(&mut self, ui: &mut Ui) {
        let mut open_atlas = false;
        let Some(s) = &self.session else {
            ui.weak(crate::i18n::tr("No textures."));
            return;
        };
        // only atlas pages meshes draw from: pages holding one paint layer
        // wait for the atlas, and old pages stay only for undo
        let model = s.puppet.model();
        let shown: Vec<usize> = (0..s.textures.len())
            .filter(|&i| !s.layer_pages.get(i).copied().unwrap_or(false))
            .filter(|&i| {
                model.art_meshes.iter().any(|m| m.texture as usize == i)
                    || (!model.art_paths.is_empty() && model.art_path_page == Some(i as u32))
            })
            .collect();
        let pending = s.atlas_pending();
        if pending {
            ui.weak(crate::i18n::tr(
                "The texture atlas has not been made yet: each layer is still on a texture of its own",
            ));
            if ui.button(crate::i18n::tr("Make Texture Atlas…")).clicked() {
                open_atlas = true;
            }
        } else if ui.button(crate::i18n::tr("Edit atlas…")).clicked() {
            open_atlas = true;
        }
        if shown.is_empty() && !pending {
            ui.weak(crate::i18n::tr("No textures."));
        }
        ScrollArea::vertical().id_salt("textures").show(ui, |ui| {
            // numbered as the export will write them
            for (n, &i) in shown.iter().enumerate() {
                let Some(t) = s.textures.get(i) else { continue };
                match t {
                    Some(t) => {
                        ui.weak(format!("{n}: texture_{n:02}"));
                        let size = t.size_vec2();
                        let w = ui.available_width().min(160.0);
                        ui.image((t.id(), vec2(w, w * size.y / size.x.max(1.0))));
                    }
                    None => {
                        ui.weak(crate::i18n::trf("{index}: failed to load", &[("index", &n)]));
                    }
                }
            }
        });
        if open_atlas {
            self.open_atlas();
        }
    }
}
