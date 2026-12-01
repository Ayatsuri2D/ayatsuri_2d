// The Parts palette.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    // ---- Part palette ------------------------------------------------------

    pub(super) fn parts_panel(&mut self, ui: &mut Ui) {
        // Cubism greys the palette out while the temporary deform tool is bound
        if self.tdeform.is_some() {
            ui.disable();
        }
        if self.session.is_none() {
            ui.weak(crate::i18n::tr("No model loaded."));
            return;
        }
        let field =
            search_box(ui, &mut self.part_search, crate::i18n::tr("Search parts and meshes"));
        if std::mem::take(&mut self.focus_search)
            && let Some(f) = field
        {
            f.request_focus();
        }
        let mut take_new: Option<bool> = None;
        let mut delete_parts: Option<(Vec<usize>, bool)> = None;
        ui.horizontal(|ui| {
            let new = ui.small_button(egui_phosphor::regular::FOLDER_PLUS).on_hover_text(
                crate::i18n::tr("New Part. Shift+click puts the selected objects in it"),
            );
            if new.clicked() {
                let picked = self.part_pick.len() + self.multi_sel.len();
                take_new = Some(picked > 1 || ui.input(|i| i.modifiers.shift));
            }
            let lock = if self.parts_dnd_off {
                egui_phosphor::regular::LOCK_SIMPLE
            } else {
                egui_phosphor::regular::HAND_GRABBING
            };
            if ui
                .selectable_label(self.parts_dnd_off, lock)
                .on_hover_text(crate::i18n::tr("Prohibit drag and drop"))
                .clicked()
            {
                self.parts_dnd_off = !self.parts_dnd_off;
            }
        });
        if let Some(take) = take_new {
            self.open_new_part(take);
        }
        let rename_sc = self.sc("rename");
        let Some(s) = &mut self.session else { return };
        let query = self.part_search.trim().to_lowercase();
        let searching = !query.is_empty();
        let (part_shown_by_search, mesh_shown_by_search) = if searching {
            let model = s.puppet.model();
            let parents: Vec<Option<u32>> = model.parts.iter().map(|p| p.parent_part).collect();
            let hits: Vec<bool> = model
                .parts
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let name = s.part_names.get(i).cloned().unwrap_or_default();
                    matches_search(&query, &[&p.id, &name])
                })
                .collect();
            let leaf_parent: Vec<Option<u32>> =
                model.art_meshes.iter().map(|m| m.parent_part).collect();
            let leaf_hit: Vec<bool> = model
                .art_meshes
                .iter()
                .enumerate()
                .map(|(mi, m)| matches_search(&query, &[&m.id, &s.mesh_name(mi)]))
                .collect();
            search_keep(&parents, &hits, &leaf_parent, &leaf_hit)
        } else {
            (
                vec![true; s.puppet.model().parts.len()],
                vec![true; s.puppet.model().art_meshes.len()],
            )
        };
        // the real tree: children render under their parent, depth-indented
        let n = s.puppet.model().parts.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, part) in s.puppet.model().parts.iter().enumerate() {
            if let Some(p) = part.parent_part
                && let Some(c) = children.get_mut(p as usize)
            {
                c.push(i);
            }
        }
        // the palette's rows as Cubism orders them (front-most first), less
        // what a search hides and what sits in a folded folder
        let mut visible: Vec<(PRow, usize)> = Vec::new();
        let mut folded_at: Option<usize> = None;
        for (row, depth) in ayatsuri_core::palette::rows(s.puppet.model()) {
            if folded_at.is_some_and(|d| depth > d) {
                continue;
            }
            folded_at = None;
            let keep = match row {
                PRow::Part(i) => part_shown_by_search.get(i).copied().unwrap_or(true),
                PRow::Mesh(mi) => mesh_shown_by_search.get(mi).copied().unwrap_or(true),
            };
            if !keep {
                continue;
            }
            if let PRow::Part(i) = row
                && !searching
                && self.part_collapsed.contains(&i)
            {
                folded_at = Some(depth);
            }
            visible.push((row, depth));
        }
        // a folder can fold when it holds sub-folders or meshes
        let has_mesh: std::collections::HashSet<u32> =
            s.puppet.model().art_meshes.iter().filter_map(|m| m.parent_part).collect();

        // live stack positions, front-most last, for the right-hand column
        let stack: std::collections::HashMap<usize, usize> =
            s.puppet.drawables().enumerate().map(|(pos, d)| (d.mesh, pos + 1)).collect();
        let mut mesh_cmd: Option<MeshRowCmd> = None;
        // which part each mesh belongs to, up the whole chain, for previews
        let part_parent: Vec<Option<u32>> =
            s.puppet.model().parts.iter().map(|p| p.parent_part).collect();
        let mesh_part: Vec<Option<u32>> =
            s.puppet.model().art_meshes.iter().map(|m| m.parent_part).collect();
        let under = |mesh: usize, part: usize| -> bool {
            let mut cur = mesh_part.get(mesh).copied().flatten();
            let mut hops = 0;
            while let Some(p) = cur {
                if p as usize == part {
                    return true;
                }
                cur = part_parent.get(p as usize).copied().flatten();
                hops += 1;
                if hops > 256 {
                    break;
                }
            }
            false
        };
        // a couple of renders per frame keeps the palette responsive
        let mut budget = 2usize;
        let ctx = ui.ctx().clone();
        let part_rows: Vec<usize> = visible
            .iter()
            .filter_map(|(r, _)| match r {
                PRow::Part(i) => Some(*i),
                PRow::Mesh(_) => None,
            })
            .collect();
        let mesh_rows: Vec<usize> = visible
            .iter()
            .filter_map(|(r, _)| match r {
                PRow::Mesh(mi) => Some(*mi),
                PRow::Part(_) => None,
            })
            .collect();
        let dnd = !self.parts_dnd_off && self.mesh_edit.is_none();
        let mut drop_cmd: Option<(Dragged, PDrop)> = None;
        let mut part_click: Option<usize> = None;
        let mut group_part: Option<usize> = None;
        let mut rename_part: Option<usize> = None;
        let mut part_double = false;
        ScrollArea::vertical().id_salt("parts").show(ui, |ui| {
            for (row, depth) in visible {
                let i = match row {
                    PRow::Part(i) => i,
                    PRow::Mesh(mi) => {
                        let x_off =
                            if depth == 0 { 30.0 } else { 66.0 + (depth - 1) as f32 * 14.0 };
                        let parent =
                            s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_part);
                        let effective = ancestors_shown(s, parent);
                        let mid = s.mesh_name(mi);
                        let resp = parts_mesh_row(
                            ui,
                            s,
                            &mut self.selected,
                            mi,
                            &mid,
                            x_off,
                            effective,
                            &stack,
                            &mut mesh_cmd,
                            &self.multi_sel,
                            &mut self.palette_hover,
                            dnd,
                            &rename_sc,
                        );
                        if dnd {
                            palette_drop_target(ui, &resp, row, false, &mut drop_cmd);
                        }
                        continue;
                    }
                };
                let Some((id, parent)) =
                    s.puppet.model().parts.get(i).map(|p| (p.id.clone(), p.parent_part))
                else {
                    continue;
                };
                let name = s.part_names.get(i).cloned().unwrap_or(id);
                let shown = s.part_shown.get(i).copied().unwrap_or(true);
                let row_w = ui.available_width();
                let sense = if dnd { Sense::click_and_drag() } else { Sense::click() };
                let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 18.0), sense);
                if dnd && resp.drag_started() {
                    let parts =
                        if self.part_pick.contains(&i) { self.part_pick.clone() } else { vec![i] };
                    resp.dnd_set_drag_payload(Dragged::Parts(parts));
                }
                if self.selected == Some(Sel::Part(i)) || self.part_pick.contains(&i) {
                    paint_picked_row(ui, rect);
                }
                let effective = shown && ancestors_shown(s, parent);
                let eye = Rect::from_min_size(rect.min, vec2(18.0, 18.0));
                paint_eye(ui, eye, shown, effective);
                let eresp = ui.interact(eye, egui::Id::new(("part-eye", i)), Sense::click());
                if eresp.clicked() {
                    let now = !shown;
                    if let Some(f) = s.part_shown.get_mut(i) {
                        *f = now;
                    }
                    s.puppet.set_part_opacity(i, if now { 1.0 } else { 0.0 });
                    s.dirty = true;
                }
                let ring = pos2(rect.min.x + 27.0, rect.center().y);
                ui.painter().circle_stroke(ring, 4.0, Stroke::new(1.2, theme::pal().key_ring));
                let label_x = rect.min.x + 48.0 + depth as f32 * 14.0;
                let foldable = children.get(i).is_some_and(|k| !k.is_empty())
                    || has_mesh.contains(&(i as u32));
                if foldable {
                    let caret = Rect::from_center_size(
                        pos2(label_x - 8.0, rect.center().y),
                        vec2(12.0, 16.0),
                    );
                    let open_now = !self.part_collapsed.contains(&i);
                    ui.painter().text(
                        caret.center(),
                        Align2::CENTER_CENTER,
                        if open_now { "⏷" } else { "⏵" },
                        FontId::proportional(9.0),
                        theme::pal().text_faint,
                    );
                    let cresp =
                        ui.interact(caret, egui::Id::new(("part-caret", i)), Sense::click());
                    if cresp.clicked() {
                        if open_now {
                            self.part_collapsed.insert(i);
                        } else {
                            self.part_collapsed.remove(&i);
                        }
                    }
                }
                paint_folder(ui, pos2(label_x, rect.center().y));
                // the part's own preview, like the reference palette shows
                let thumb =
                    Rect::from_min_size(pos2(label_x + 14.0, rect.min.y + 1.0), vec2(16.0, 16.0));
                if !s.part_previews.contains_key(&i) && budget > 0 && ui.is_rect_visible(thumb) {
                    budget -= 1;
                    let handle = crate::thumb::render_filtered(
                        &s.puppet,
                        &s.preview_tex,
                        &|m| under(m, i),
                        96,
                    )
                    .map(|(w, h, px)| {
                        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                        ctx.load_texture(
                            format!("part-prev-{i}"),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    s.part_previews.insert(i, handle);
                }
                // another frame only for a row on screen still waiting for its
                // preview (a few are made per frame); rows scrolled out of
                // view wait until they are shown, or the editor never rests
                if !s.part_previews.contains_key(&i) && ui.is_rect_visible(thumb) {
                    ctx.request_repaint();
                }
                ui.painter().rect_filled(thumb, 2.0, theme::pal().canvas_bg);
                let preview = s.part_previews.get(&i).and_then(|h| h.clone());
                if let Some(h) = &preview {
                    let sz = h.size_vec2();
                    let k = (thumb.width() / sz.x).min(thumb.height() / sz.y);
                    let draw = Rect::from_center_size(thumb.center(), sz * k);
                    ui.painter().image(
                        h.id(),
                        draw,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.painter().text(
                    pos2(label_x + 36.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    truncate(&name, 20),
                    FontId::proportional(11.5),
                    theme::pal().text,
                );
                // hovering shows it big, Cubism style
                if let Some(h) = preview
                    && resp.hovered()
                {
                    resp.clone().on_hover_ui(|ui| {
                        let sz = h.size_vec2();
                        let k = (160.0 / sz.x).min(200.0 / sz.y);
                        ui.image((h.id(), sz * k));
                    });
                }
                if resp.double_clicked() {
                    part_double = true;
                } else if resp.clicked() {
                    part_click = Some(i);
                }
                if resp.hovered() {
                    self.palette_hover = Some(Sel::Part(i));
                }
                // a menu on a picked part acts on the whole pick
                let targets: Vec<usize> =
                    if self.part_pick.contains(&i) { self.part_pick.clone() } else { vec![i] };
                resp.context_menu(|ui| {
                    let label = match (shown, targets.len()) {
                        (true, 1) => crate::i18n::tr("Hide").to_string(),
                        (false, 1) => crate::i18n::tr("Show").to_string(),
                        (true, n) => crate::i18n::trf("Hide {count} Parts", &[("count", &n)]),
                        (false, n) => crate::i18n::trf("Show {count} Parts", &[("count", &n)]),
                    };
                    if ui.button(label).clicked() {
                        for &t in &targets {
                            if let Some(f) = s.part_shown.get_mut(t) {
                                *f = !shown;
                            }
                            s.puppet.set_part_opacity(t, if shown { 0.0 } else { 1.0 });
                        }
                        s.dirty = true;
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Select")).clicked() {
                        self.selected = Some(Sel::Part(i));
                        ui.close();
                    }
                    ui.separator();
                    let picked = self.part_pick.contains(&i);
                    let n = if picked { self.part_pick.len() + self.multi_sel.len() } else { 1 };
                    let label = if n > 1 {
                        crate::i18n::trf("Group {count} Objects into New Part…", &[("count", &n)])
                    } else {
                        crate::i18n::tr("Group into New Part…").to_string()
                    };
                    if ui.button(label).clicked() {
                        group_part = Some(i);
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new(crate::i18n::tr("Rename…")).shortcut_text(&rename_sc),
                        )
                        .clicked()
                    {
                        rename_part = Some(i);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new(crate::i18n::tr("Delete")).shortcut_text("Del"))
                        .clicked()
                    {
                        delete_parts = Some((targets.clone(), false));
                        ui.close();
                    }
                    if ui
                        .button(crate::i18n::tr("Delete Part (Child objects will remain)"))
                        .clicked()
                    {
                        delete_parts = Some((targets.clone(), true));
                        ui.close();
                    }
                });

                if dnd {
                    let open = !self.part_collapsed.contains(&i);
                    palette_drop_target(ui, &resp, row, open, &mut drop_cmd);
                }
            }
            // glue objects, as the reference palette lists them
            let glues: Vec<(usize, String, String, String)> = s
                .puppet
                .model()
                .glues
                .iter()
                .enumerate()
                .map(|(gi, g)| {
                    let name = |i: u32| s.mesh_name(i as usize);
                    (gi, g.id.clone(), name(g.art_mesh_a), name(g.art_mesh_b))
                })
                .collect();
            let mut delete: Option<usize> = None;
            for (gi, id, a, b) in glues {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click());
                if self.selected_glue == Some(gi) {
                    ui.painter().rect_filled(rect, 0.0, theme::pal().select);
                }
                let tag = Rect::from_min_size(
                    pos2(rect.min.x + 22.0, rect.min.y + 3.0),
                    vec2(30.0, 12.0),
                );
                ui.painter().rect_filled(tag, 3.0, Color32::from_rgb(0xE8, 0xC6, 0x3B));
                ui.painter().text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    crate::i18n::tr("Glue"),
                    FontId::proportional(9.0),
                    Color32::BLACK,
                );
                ui.painter().text(
                    pos2(tag.max.x + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("{id}  {} ↔ {}", truncate(&a, 10), truncate(&b, 10)),
                    FontId::proportional(10.5),
                    theme::pal().text,
                );
                if resp.clicked() {
                    self.selected_glue = Some(gi);
                    self.tool = Tool::Glue;
                }
                resp.context_menu(|ui| {
                    if ui.button(crate::i18n::tr("Delete glue")).clicked() {
                        delete = Some(gi);
                        ui.close();
                    }
                });
            }
            if let Some(gi) = delete
                && s.edit(|m| ayatsuri_core::edit::unbind_glue(m, gi))
            {
                log::info!("glue {gi} deleted");
                self.selected_glue = None;
            }
        });
        if let Some((what, to)) = drop_cmd {
            self.palette_move(what, to);
        }
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        if part_double {
            self.deselect_all();
        } else if let Some(i) = part_click {
            self.pick_rows(i, shift, ctrl, &part_rows, true);
            self.selected = Some(Sel::Part(i));
            if !ctrl && !shift {
                self.multi_sel.clear();
            }
        }
        match mesh_cmd {
            Some(MeshRowCmd::Click(mi)) => {
                self.pick_rows(mi, shift, ctrl, &mesh_rows, false);
                self.after_mesh_pick(mi, ctrl, shift);
                if !ctrl && !shift {
                    self.part_pick.clear();
                }
            }
            Some(MeshRowCmd::Delete(mi)) => {
                let meshes = self.mesh_pick_with(mi);
                self.delete_meshes(meshes);
            }
            Some(MeshRowCmd::ClipBy(mi)) => self.start_clip_pick(mi),
            Some(MeshRowCmd::Rename(mi)) => self.open_mesh_rename(mi),
            Some(MeshRowCmd::Flip(mi, h)) => self.flip_mesh_row(mi, h),
            Some(MeshRowCmd::Group(mi)) => {
                // a mesh outside the pick groups alone
                if !self.multi_sel.contains(&mi) {
                    self.multi_sel = vec![mi];
                    self.part_pick.clear();
                }
                self.selected = Some(Sel::Mesh(mi));
                self.open_new_part(true);
            }
            None => {}
        }
        if let Some(i) = rename_part {
            self.open_part_rename(i);
        }
        if let Some((parts, keep)) = delete_parts {
            self.delete_parts(parts, keep);
        }
        if let Some(i) = group_part {
            if !self.part_pick.contains(&i) {
                self.part_pick = vec![i];
                self.multi_sel.clear();
            }
            self.selected = Some(Sel::Part(i));
            self.open_new_part(true);
        }
    }
}
