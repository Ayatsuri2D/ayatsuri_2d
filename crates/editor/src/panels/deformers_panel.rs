// The Deformer palette and deformer commands.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn deformers_panel(&mut self, ui: &mut Ui) {
        if self.tdeform.is_some() {
            ui.disable();
        }
        let mut def_cmd: Option<DefCmd> = None;
        let rename_sc = self.sc("rename");
        let picked_defs = def_group(self.selected, &self.def_pick);
        let mut def_rows: Vec<usize> = Vec::new();
        let mut def_click: Option<usize> = None;
        let mut def_mesh_rows: Vec<usize> = Vec::new();
        let mut def_mesh_click: Option<usize> = None;
        // every row top to bottom, deformers (true) and meshes
        let mut all_rows: Vec<(bool, usize)> = Vec::new();
        let ptr = eye_paint::EyePointer::read(ui);
        self.def_eyes.begin(ptr);
        let Some(s) = &mut self.session else {
            ui.weak(crate::i18n::tr("No model loaded."));
            return;
        };
        // with Bones on, bones can stay in the Bones palette only
        let bones_on = self.prefs.bones_on();
        ui.horizontal(|ui| {
            if bones_on {
                let shown = !self.prefs.def_bones_off;
                if ui
                    .selectable_label(shown, egui_phosphor::regular::BONE)
                    .on_hover_text(crate::i18n::tr("Show bones in this palette"))
                    .clicked()
                {
                    self.prefs.def_bones_off = shown;
                    self.prefs.save();
                }
            }
            search_box(ui, &mut self.def_search, crate::i18n::tr("Search deformers and meshes"));
        });
        let hide_bones = bones_on && self.prefs.def_bones_off;
        let query = self.def_search.trim().to_lowercase();
        let searching = !query.is_empty();
        // with Bones on, the bone folders show as armature rows; the bone
        // toggle leaves them out with the bones
        let armatures = bones_on && !hide_bones;
        if armatures {
            bone_palette::tidy(&mut s.bone_folders, s.puppet.model());
        }
        let filed = if armatures {
            bone_palette::filed(&s.bone_folders)
        } else {
            std::collections::HashMap::new()
        };
        let folder_open: Vec<bool> = s.bone_folders.iter().map(|f| f.open).collect();
        // hierarchy: deformers under their parents, meshes under deformers
        let model = s.puppet.model();
        let nd = model.deformers.len();
        let (def_shown, mesh_shown_by_search) = if searching {
            let parents: Vec<Option<u32>> =
                model.deformers.iter().map(|d| d.parent_deformer).collect();
            // a folder's name finds every bone filed in it
            let folder_hit: Vec<bool> =
                s.bone_folders.iter().map(|f| matches_search(&query, &[&f.name])).collect();
            let hits: Vec<bool> = model
                .deformers
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    matches_search(&query, &[&d.id])
                        || filed
                            .get(&bone_palette::chain_root(model, i))
                            .is_some_and(|&fi| folder_hit.get(fi).copied().unwrap_or(false))
                })
                .collect();
            let leaf_parent: Vec<Option<u32>> =
                model.art_meshes.iter().map(|m| m.parent_deformer).collect();
            let leaf_hit: Vec<bool> = model
                .art_meshes
                .iter()
                .enumerate()
                .map(|(mi, m)| matches_search(&query, &[&m.id, &s.mesh_name(mi)]))
                .collect();
            search_keep(&parents, &hits, &leaf_parent, &leaf_hit)
        } else {
            (vec![true; nd], vec![true; model.art_meshes.len()])
        };
        // bones hidden: those with only bones under them (and no meshes)
        let mut holds_more = vec![false; nd];
        if hide_bones {
            let mut mark = |mut at: Option<u32>| {
                let mut hops = 0;
                while let Some(p) = at.map(|p| p as usize) {
                    let Some(h) = holds_more.get_mut(p) else { break };
                    *h = true;
                    at = model.deformers.get(p).and_then(|d| d.parent_deformer);
                    hops += 1;
                    if hops > nd {
                        break;
                    }
                }
            };
            for m in &model.art_meshes {
                mark(m.parent_deformer);
            }
            for d in model.deformers.iter().filter(|d| !d.kind.is_bone()) {
                mark(d.parent_deformer);
            }
        }
        let bone_hidden = |i: usize| {
            hide_bones
                && model.deformers.get(i).is_some_and(|d| d.kind.is_bone())
                && !holds_more.get(i).copied().unwrap_or(true)
        };
        let rows = deformer_tree(
            model,
            &filed,
            &folder_open,
            &bone_hidden,
            &def_shown,
            &self.def_collapsed,
            searching,
        );

        // which deformer each mesh hangs from, and each deformer's parent,
        // so a row can find everything it moves for its preview
        let def_parent: Vec<Option<u32>> =
            s.puppet.model().deformers.iter().map(|d| d.parent_deformer).collect();
        let mesh_def: Vec<Option<u32>> =
            s.puppet.model().art_meshes.iter().map(|m| m.parent_deformer).collect();
        let moved_by = |mesh: usize, def: usize| -> bool {
            let mut cur = mesh_def.get(mesh).copied().flatten();
            let mut hops = 0;
            while let Some(d) = cur {
                if d as usize == def {
                    return true;
                }
                cur = def_parent.get(d as usize).copied().flatten();
                hops += 1;
                if hops > 256 {
                    break;
                }
            }
            false
        };
        let mut budget = 2usize;
        let ctx = ui.ctx().clone();
        let mut def_double = false;
        ScrollArea::vertical().id_salt("deformers").show(ui, |ui| {
            if egui::DragAndDrop::has_payload_of_type::<Child>(ui.ctx())
                && let Some(p) = ui.ctx().pointer_latest_pos()
            {
                let clip = ui.clip_rect();
                let edge = 28.0;
                let speed = if p.y < clip.min.y + edge && p.y > clip.min.y - edge {
                    (clip.min.y + edge - p.y) / edge * 14.0
                } else if p.y > clip.max.y - edge && p.y < clip.max.y + edge {
                    -(p.y - (clip.max.y - edge)) / edge * 14.0
                } else {
                    0.0
                };
                if speed != 0.0 && p.x >= clip.min.x && p.x <= clip.max.x {
                    ui.scroll_with_delta(vec2(0.0, speed));
                    ui.ctx().request_repaint();
                }
            }
            for row in rows {
                let (i, dep, is_warp, has_kids) = match row {
                    TreeRow::Def(i, dep, is_warp, has_kids) => (i, dep, is_warp, has_kids),
                    TreeRow::Armature(fi, dep, open, roots) => {
                        // a bone folder, Blender's armature: click picks its
                        // bones, a bone dropped here files its chain in it
                        let (rect, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click());
                        let all = bone_palette::chain_bones(s.puppet.model(), &roots);
                        if !all.is_empty() && all.iter().all(|b| picked_defs.contains(b)) {
                            paint_picked_row(ui, rect);
                        }
                        // the folder's eye hides or shows all its bones
                        let key = eye_paint::EyeKey::Folder(fi);
                        let on = eye_paint::eye_state(s, key);
                        let eye = Rect::from_min_size(rect.min, vec2(18.0, 18.0));
                        if let Some(now) = self.def_eyes.eye(ui, eye, key, on, on, ptr) {
                            eye_paint::set_eye(s, key, now);
                        }
                        let x = rect.min.x + 48.0 + dep as f32 * 14.0;
                        let caret = Rect::from_center_size(
                            pos2(x - 10.0, rect.center().y),
                            vec2(12.0, 14.0),
                        );
                        ui.painter().text(
                            caret.center(),
                            Align2::CENTER_CENTER,
                            if open { "⏷" } else { "⏵" },
                            FontId::proportional(9.0),
                            theme::pal().text_faint,
                        );
                        let key = roots.first().copied().unwrap_or(fi);
                        let caret_resp = ui.interact(
                            caret,
                            egui::Id::new(("def-armature-caret", fi, key)),
                            Sense::click(),
                        );
                        ui.painter().text(
                            pos2(x, rect.center().y),
                            Align2::LEFT_CENTER,
                            egui_phosphor::regular::BONE,
                            FontId::proportional(12.0),
                            theme::pal().rotation_red,
                        );
                        let name =
                            s.bone_folders.get(fi).map(|f| f.name.clone()).unwrap_or_default();
                        ui.painter().text(
                            pos2(x + 16.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            truncate(&name, 22),
                            FontId::proportional(11.5),
                            theme::pal().text,
                        );
                        if resp.dnd_hover_payload::<Child>().is_some() {
                            ui.painter().rect_stroke(
                                rect.shrink(1.0),
                                3.0,
                                Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.6)),
                                StrokeKind::Inside,
                            );
                        }
                        if let Some(p) = resp.dnd_release_payload::<Child>()
                            && let Child::Deformer(d) = *p
                        {
                            let group = def_group(self.selected, &self.def_pick);
                            let moving = if group.contains(&d) { group } else { vec![d] };
                            def_cmd = Some(DefCmd::Bones(BoneCmd::Move(moving, Some(fi))));
                        }
                        if caret_resp.clicked() {
                            def_cmd = Some(DefCmd::Bones(BoneCmd::ToggleFolder(fi)));
                        } else if resp.double_clicked() {
                            def_cmd = Some(DefCmd::Bones(BoneCmd::RenameFolder(fi)));
                        } else if resp.clicked() {
                            let ctrl = ui.input(|k| k.modifiers.command);
                            def_cmd = Some(DefCmd::Bones(BoneCmd::PickFolder(fi, ctrl)));
                        }
                        resp.context_menu(|ui| {
                            if ui.button(crate::i18n::tr("Rename Folder")).clicked() {
                                def_cmd = Some(DefCmd::Bones(BoneCmd::RenameFolder(fi)));
                                ui.close();
                            }
                            if ui
                                .button(crate::i18n::tr("Delete Folder"))
                                .on_hover_text(crate::i18n::tr("Its bones move to the top level"))
                                .clicked()
                            {
                                def_cmd = Some(DefCmd::Bones(BoneCmd::DeleteFolder(fi)));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(crate::i18n::tr("New Folder…")).clicked() {
                                def_cmd = Some(DefCmd::Bones(BoneCmd::NewFolder(Vec::new())));
                                ui.close();
                            }
                        });
                        continue;
                    }
                };
                let (rect, resp) = ui
                    .allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click_and_drag());
                if self.selected == Some(Sel::Deformer(i)) || picked_defs.contains(&i) {
                    paint_picked_row(ui, rect);
                }
                def_rows.push(i);
                all_rows.push((true, i));
                // drag a row onto a deformer to make it the parent
                if resp.drag_started() && !self.def_locked.contains(&i) {
                    resp.dnd_set_drag_payload(Child::Deformer(i));
                }
                // as in the Parts palette: the edges drop beside this
                // deformer (under its parent), the middle drops into it
                let row_parent = s.puppet.model().deformers.get(i).and_then(|d| d.parent_deformer);
                let open = has_kids && !self.def_collapsed.contains(&i);
                def_drop_target(ui, &resp, Some(i), row_parent, open, &mut def_cmd);
                let shown = s.deformer_shown.get(i).copied().unwrap_or(true);
                let eye = Rect::from_min_size(rect.min, vec2(18.0, 18.0));
                let key = eye_paint::EyeKey::Deformer(i);
                if let Some(now) = self.def_eyes.eye(ui, eye, key, shown, shown, ptr) {
                    eye_paint::set_eye(s, key, now);
                }
                // the lock column keeps canvas drags off a deformer
                let locked = self.def_locked.contains(&i);
                let lock = Rect::from_min_size(rect.min + vec2(16.0, 0.0), vec2(16.0, 18.0));
                ui.painter().text(
                    lock.center(),
                    Align2::CENTER_CENTER,
                    if locked {
                        egui_phosphor::regular::LOCK_SIMPLE
                    } else {
                        egui_phosphor::regular::LOCK_SIMPLE_OPEN
                    },
                    FontId::proportional(10.0),
                    if locked { theme::pal().accent } else { theme::pal().text_faint },
                );
                let lresp = ui.interact(lock, egui::Id::new(("def-lock", i)), Sense::click());
                if lresp.clicked() {
                    if locked {
                        self.def_locked.remove(&i);
                    } else {
                        self.def_locked.insert(i);
                    }
                }
                let x = rect.min.x + 48.0 + dep as f32 * 14.0;
                if has_kids {
                    let caret =
                        Rect::from_center_size(pos2(x - 10.0, rect.center().y), vec2(12.0, 14.0));
                    let open_now = !self.def_collapsed.contains(&i);
                    ui.painter().text(
                        caret.center(),
                        Align2::CENTER_CENTER,
                        if open_now { "⏷" } else { "⏵" },
                        FontId::proportional(9.0),
                        theme::pal().text_faint,
                    );
                    let caret_resp =
                        ui.interact(caret, egui::Id::new(("def-caret", i)), Sense::click());
                    if caret_resp.clicked() {
                        if open_now {
                            self.def_collapsed.insert(i);
                        } else {
                            self.def_collapsed.remove(&i);
                        }
                    }
                }
                if is_warp {
                    paint_warp_glyph(ui, pos2(x, rect.center().y));
                } else if s.puppet.model().deformers.get(i).is_some_and(|d| d.kind.is_bone()) {
                    paint_bone_glyph(ui, pos2(x, rect.center().y));
                } else {
                    paint_rotation_glyph(ui, pos2(x, rect.center().y));
                }
                // a preview of the artwork this deformer moves, Cubism style
                let thumb = Rect::from_min_size(pos2(x + 13.0, rect.min.y + 1.0), vec2(16.0, 16.0));
                if !s.deformer_previews.contains_key(&i) && budget > 0 && ui.is_rect_visible(thumb)
                {
                    budget -= 1;
                    let handle = crate::thumb::render_filtered(
                        &s.puppet,
                        &s.preview_tex,
                        &|m| moved_by(m, i),
                        96,
                    )
                    .map(|(w, h, px)| {
                        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                        ctx.load_texture(format!("def-prev-{i}"), img, egui::TextureOptions::LINEAR)
                    });
                    s.deformer_previews.insert(i, handle);
                }
                // another frame only for a row on screen still waiting for its
                // preview (a few are made per frame); rows scrolled out of
                // view wait until they are shown, or the editor never rests
                if !s.deformer_previews.contains_key(&i) && ui.is_rect_visible(thumb) {
                    ctx.request_repaint();
                }
                ui.painter().rect_filled(thumb, 2.0, theme::pal().canvas_bg);
                let preview = s.deformer_previews.get(&i).and_then(|h| h.clone());
                if let Some(h) = &preview {
                    let sz = h.size_vec2();
                    let k = (thumb.width() / sz.x).min(thumb.height() / sz.y);
                    ui.painter().image(
                        h.id(),
                        Rect::from_center_size(thumb.center(), sz * k),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.painter().text(
                    pos2(x + 34.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    truncate(&s.deformer_name(i), 22),
                    FontId::proportional(11.5),
                    theme::pal().text,
                );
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
                    def_double = true;
                } else if resp.clicked() {
                    def_click = Some(i);
                }
                resp.context_menu(|ui| {
                    if ui
                        .button(crate::i18n::tr("Create Warp Deformer…"))
                        .on_hover_text(crate::i18n::tr("Around this deformer"))
                        .clicked()
                    {
                        def_cmd = Some(DefCmd::Create(true, Sel::Deformer(i)));
                        ui.close();
                    }
                    if ui
                        .button(crate::i18n::tr("Create Rotation Deformer…"))
                        .on_hover_text(crate::i18n::tr("Around this deformer"))
                        .clicked()
                    {
                        def_cmd = Some(DefCmd::Create(false, Sel::Deformer(i)));
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add(
                            egui::Button::new(crate::i18n::tr("Rename…")).shortcut_text(&rename_sc),
                        )
                        .clicked()
                    {
                        def_cmd = Some(DefCmd::Rename(i));
                        ui.close();
                    }
                    ui.menu_button(crate::i18n::tr("Flip"), |ui| {
                        for (label, h) in [("Flip Horizontally", true), ("Flip Vertically", false)]
                        {
                            if ui.button(crate::i18n::tr(label)).clicked() {
                                def_cmd = Some(DefCmd::Flip(i, h, false));
                                ui.close();
                            }
                        }
                        if is_warp {
                            ui.separator();
                            for (label, h) in [
                                ("Flip Warp Only Horizontally", true),
                                ("Flip Warp Only Vertically", false),
                            ] {
                                if ui.button(crate::i18n::tr(label)).clicked() {
                                    def_cmd = Some(DefCmd::Flip(i, h, true));
                                    ui.close();
                                }
                            }
                        }
                    });
                    if is_warp
                        && ui
                            .button(crate::i18n::tr("Conversion Divisions…"))
                            .on_hover_text(crate::i18n::tr(
                                "Change its columns and rows; its shape is kept",
                            ))
                            .clicked()
                    {
                        def_cmd = Some(DefCmd::Division(i));
                        ui.close();
                    }
                    if !s.puppet.model().deformers.get(i).is_some_and(|d| d.kind.is_bone())
                        && ui
                            .button(crate::i18n::tr("Duplicate Deformer Alone"))
                            .on_hover_text(crate::i18n::tr(
                                "A copy beside it with every keyform, without the meshes and deformers inside it",
                            ))
                            .clicked()
                    {
                        def_cmd = Some(DefCmd::DuplicateAlone(i));
                        ui.close();
                    }
                    if ui
                        .button(crate::i18n::tr("Delete"))
                        .on_hover_text(crate::i18n::tr(
                            "Its meshes and deformers move up to its parent, unchanged",
                        ))
                        .clicked()
                    {
                        def_cmd = Some(DefCmd::Delete(i));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("Select children")).clicked() {
                        // every deformer and art mesh under it, at any depth
                        let model = s.puppet.model();
                        let under = |p: Option<u32>| {
                            let mut cur = p;
                            let mut hops = 0;
                            while let Some(c) = cur {
                                if c as usize == i {
                                    return true;
                                }
                                cur =
                                    model.deformers.get(c as usize).and_then(|d| d.parent_deformer);
                                hops += 1;
                                if hops > 1024 {
                                    break;
                                }
                            }
                            false
                        };
                        self.multi_sel = model
                            .art_meshes
                            .iter()
                            .enumerate()
                            .filter(|(_, m)| under(m.parent_deformer))
                            .map(|(mi, _)| mi)
                            .collect();
                        self.def_pick = model
                            .deformers
                            .iter()
                            .enumerate()
                            .filter(|(_, d)| under(d.parent_deformer))
                            .map(|(di, _)| di)
                            .collect();
                        self.def_anchor = self.def_pick.first().copied();
                        if let Some(&first) = self.def_pick.first() {
                            self.selected = Some(Sel::Deformer(first));
                        } else if let Some(&last) = self.multi_sel.last() {
                            self.selected = Some(Sel::Mesh(last));
                        }
                        ui.close();
                    }
                });

                // this deformer's meshes, nested unless folded away
                if self.def_collapsed.contains(&i) && !searching {
                    continue;
                }
                let meshes: Vec<(usize, String)> = s
                    .puppet
                    .model()
                    .art_meshes
                    .iter()
                    .enumerate()
                    .filter(|(mi, m)| {
                        m.parent_deformer == Some(i as u32)
                            && mesh_shown_by_search.get(*mi).copied().unwrap_or(true)
                    })
                    .map(|(mi, _)| (mi, s.mesh_name(mi)))
                    .collect();
                for (mi, mid) in meshes {
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 15.0),
                        Sense::click_and_drag(),
                    );
                    if resp.drag_started() {
                        resp.dnd_set_drag_payload(Child::Mesh(mi));
                    }
                    // dropping beside a mesh puts it under the mesh's deformer
                    def_drop_target(ui, &resp, None, Some(i as u32), false, &mut def_cmd);
                    def_mesh_rows.push(mi);
                    all_rows.push((false, mi));
                    if self.selected == Some(Sel::Mesh(mi)) || self.multi_sel.contains(&mi) {
                        paint_picked_row(ui, rect);
                    }
                    // a mesh under a deformer has its eye too, as in the
                    // Parts palette; hiding the deformer greys it
                    let key = eye_paint::EyeKey::Mesh(mi);
                    let mesh_on = eye_paint::eye_state(s, key);
                    let eye = Rect::from_min_size(rect.min, vec2(18.0, 15.0));
                    if let Some(now) =
                        self.def_eyes.eye(ui, eye, key, mesh_on, mesh_on && shown, ptr)
                    {
                        eye_paint::set_eye(s, key, now);
                    }
                    let x = rect.min.x + 62.0 + dep as f32 * 14.0;
                    ui.painter().circle_filled(
                        pos2(x, rect.center().y),
                        1.8,
                        theme::pal().text_faint,
                    );
                    ui.painter().text(
                        pos2(x + 7.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        truncate(&mid, 22),
                        FontId::proportional(10.5),
                        theme::pal().text,
                    );
                    if resp.clicked() {
                        def_mesh_click = Some(mi);
                    }
                    resp.context_menu(|ui| {
                        if ui.button(crate::i18n::tr("Create Warp Deformer…")).clicked() {
                            def_cmd = Some(DefCmd::Create(true, Sel::Mesh(mi)));
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Create Rotation Deformer…")).clicked() {
                            def_cmd = Some(DefCmd::Create(false, Sel::Mesh(mi)));
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add(
                                egui::Button::new(crate::i18n::tr("Rename…"))
                                    .shortcut_text(&rename_sc),
                            )
                            .clicked()
                        {
                            def_cmd = Some(DefCmd::RenameMesh(mi));
                            ui.close();
                        }
                        ui.menu_button(crate::i18n::tr("Flip"), |ui| {
                            for (label, h) in
                                [("Flip Horizontally", true), ("Flip Vertically", false)]
                            {
                                if ui.button(crate::i18n::tr(label)).clicked() {
                                    def_cmd = Some(DefCmd::FlipMesh(mi, h));
                                    ui.close();
                                }
                            }
                        });
                        if ui.button(crate::i18n::tr("Clip by…")).clicked() {
                            def_cmd = Some(DefCmd::ClipBy(mi));
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Delete Art Mesh")).clicked() {
                            def_cmd = Some(DefCmd::DeleteMesh(mi));
                            ui.close();
                        }
                    });
                    // the mesh's deform paths, one row per edit level
                    let mut levels: Vec<(u8, usize)> = self
                        .deform_paths
                        .iter()
                        .filter(|((m, _), pins)| *m == mi && !pins.is_empty())
                        .map(|((_, l), pins)| (*l, pins.len()))
                        .collect();
                    levels.sort_unstable();
                    for (level, pins) in levels {
                        let (prect, presp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 15.0), Sense::click());
                        let on = self.tool == Tool::DeformPath
                            && self.edit_level == level
                            && self.selected == Some(Sel::Mesh(mi));
                        if on {
                            ui.painter().rect_filled(prect, 0.0, theme::pal().select);
                        }
                        let px = prect.min.x + 76.0 + dep as f32 * 14.0;
                        ui.painter().text(
                            pos2(px, prect.center().y),
                            Align2::LEFT_CENTER,
                            egui_phosphor::regular::PATH,
                            FontId::proportional(11.0),
                            theme::pal().accent,
                        );
                        ui.painter().text(
                            pos2(px + 14.0, prect.center().y),
                            Align2::LEFT_CENTER,
                            crate::i18n::trf(
                                "Deform path · level {level} · {pins} pins",
                                &[("level", &level), ("pins", &pins)],
                            ),
                            FontId::proportional(10.0),
                            theme::pal().text_faint,
                        );
                        if presp.clicked() {
                            def_cmd = Some(DefCmd::EditPath(mi, level));
                        }
                        presp.context_menu(|ui| {
                            if ui.button(crate::i18n::tr("Edit Deform Path")).clicked() {
                                def_cmd = Some(DefCmd::EditPath(mi, level));
                                ui.close();
                            }
                            if ui.button(crate::i18n::tr("Delete Deform Path")).clicked() {
                                def_cmd = Some(DefCmd::DeletePath(mi, level));
                                ui.close();
                            }
                        });
                    }
                }
            }
            // the empty space under the rows: create around the selection
            let rest = ui.available_height().max(40.0);
            let (bg_rect, bg) =
                ui.allocate_exact_size(vec2(ui.available_width(), rest), Sense::click());
            // dropped on the empty space: out of every deformer
            if bg.dnd_hover_payload::<Child>().is_some() {
                ui.painter().rect_stroke(
                    bg_rect.shrink(2.0),
                    3.0,
                    Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.6)),
                    StrokeKind::Inside,
                );
            }
            if let Some(p) = bg.dnd_release_payload::<Child>() {
                def_cmd = Some(DefCmd::Reparent(*p, None));
            }
            bg.context_menu(|ui| {
                if ui.button(crate::i18n::tr("Create Warp Deformer…")).clicked() {
                    def_cmd = Some(DefCmd::CreateForSelection(true));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Create Rotation Deformer…")).clicked() {
                    def_cmd = Some(DefCmd::CreateForSelection(false));
                    ui.close();
                }
            });
        });
        self.def_eyes.end(ptr);
        if def_double {
            self.deselect_all();
        } else if let Some(i) = def_click {
            let (shift, ctrl) = ui.ctx().input(|i| (i.modifiers.shift, i.modifiers.command));
            if !(shift && self.pick_across(true, i, &all_rows)) {
                self.pick_def_rows(i, shift, ctrl, &def_rows);
            }
            if !shift {
                self.def_row_anchor = Some((true, i));
            }
        }
        // what is being dragged follows the pointer
        if let Some(p) = egui::DragAndDrop::payload::<Child>(&ctx)
            && let Some(at) = ctx.pointer_latest_pos()
            && let Some(s) = &self.session
        {
            let lines: Vec<String> = match *p {
                Child::Deformer(d)
                    if def_group(self.selected, &self.def_pick).len() > 1
                        && self.def_pick.contains(&d) =>
                {
                    let n = self.def_pick.len();
                    vec![crate::i18n::trf("{count} deformers", &[("count", &n)])]
                }
                Child::Deformer(d) => vec![
                    s.puppet.model().deformers.get(d).map(|d| d.id.clone()).unwrap_or_default(),
                ],
                Child::Mesh(m) if self.multi_sel.len() > 1 && self.multi_sel.contains(&m) => {
                    let n = self.multi_sel.len();
                    let mut v = vec![crate::i18n::trf("{count} meshes", &[("count", &n)])];
                    v.extend(
                        self.multi_sel.iter().take(4).map(|&mi| format!("  {}", s.mesh_name(mi))),
                    );
                    if n > 4 {
                        v.push(crate::i18n::trf("  and {count} more", &[("count", &(n - 4))]));
                    }
                    v
                }
                Child::Mesh(m) => vec![s.mesh_name(m)],
            };
            let painter = ctx
                .layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("def-drag")));
            let galley = painter.layout_no_wrap(
                lines.join("\n"),
                FontId::proportional(11.0),
                theme::pal().accent,
            );
            let card = Rect::from_min_size(at + vec2(14.0, -6.0), galley.size() + vec2(12.0, 8.0));
            painter.rect_filled(card, 4.0, theme::pal().chrome.gamma_multiply(0.95));
            painter.rect_stroke(
                card,
                4.0,
                Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.6)),
                StrokeKind::Inside,
            );
            painter.galley(card.min + vec2(6.0, 4.0), galley, theme::pal().accent);
        }
        if let Some(cmd) = def_cmd {
            self.run_def_cmd(cmd);
        }
        if let Some(mi) = def_mesh_click {
            let (shift, ctrl) = ui.ctx().input(|i| (i.modifiers.shift, i.modifiers.command));
            // a Shift run sets the selection itself, deformers included
            if !(shift && self.pick_across(false, mi, &all_rows)) {
                self.pick_rows(mi, shift, ctrl, &def_mesh_rows, false);
                self.after_mesh_pick(mi, ctrl, shift);
            }
            if !shift {
                self.def_row_anchor = Some((false, mi));
            }
        }
    }

    pub(super) fn run_def_cmd(&mut self, cmd: DefCmd) {
        match cmd {
            DefCmd::Create(warp, target) => {
                let keep = matches!(target, Sel::Mesh(mi) if self.multi_sel.contains(&mi));
                self.selected = Some(target);
                if !keep {
                    self.multi_sel = match target {
                        Sel::Mesh(mi) => vec![mi],
                        _ => Vec::new(),
                    };
                }
                self.pending_create = Some((warp, None));
            }
            DefCmd::CreateForSelection(warp) => self.pending_create = Some((warp, None)),
            DefCmd::Rename(i) => self.open_def_rename(i),
            DefCmd::RenameMesh(i) => self.open_mesh_rename(i),
            DefCmd::Bones(c) => self.run_bone_cmd(c, &[]),
            DefCmd::Division(i) => self.open_def_division(i),
            DefCmd::FlipMesh(mi, h) => self.flip_mesh_row(mi, h),
            DefCmd::Flip(i, horizontal, alone) => {
                // a deformer outside the pick flips by itself
                if !def_group(self.selected, &self.def_pick).contains(&i) {
                    self.selected = Some(Sel::Deformer(i));
                    self.def_pick = vec![i];
                    self.multi_sel.clear();
                }
                if alone {
                    self.flip_warps_only(horizontal);
                } else {
                    self.flip_selection(horizontal);
                }
            }
            DefCmd::Reparent(child, parent) => {
                let Some(s) = &mut self.session else { return };
                // the palette's per-row state is by index, and a re-parent
                // can re-sort deformers; carry it over by id
                let ids: Vec<String> =
                    s.puppet.model().deformers.iter().map(|d| d.id.clone()).collect();
                let id_of = |i: &usize| ids.get(*i).cloned();
                let locked: Vec<String> = self.def_locked.iter().filter_map(id_of).collect();
                let folded: Vec<String> = self.def_collapsed.iter().filter_map(id_of).collect();
                let picked = match self.selected {
                    Some(Sel::Deformer(d)) => ids.get(d).cloned(),
                    _ => None,
                };
                let group: Vec<Child> = match child {
                    Child::Mesh(mi) if self.multi_sel.len() > 1 && self.multi_sel.contains(&mi) => {
                        self.multi_sel.iter().map(|&m| Child::Mesh(m)).collect()
                    }
                    // a picked deformer inside another picked one moves with
                    // it, keeping its own parent
                    Child::Deformer(d) if def_group(self.selected, &self.def_pick).contains(&d) => {
                        outermost(s.puppet.model(), &def_group(self.selected, &self.def_pick))
                            .into_iter()
                            .map(Child::Deformer)
                            .collect()
                    }
                    other => vec![other],
                };
                // re-parenting can re-sort deformers: the pick follows by id
                let picked_ids: Vec<String> = self.def_pick.iter().filter_map(id_of).collect();
                let count = group.len();
                if s.edit(|m| {
                    let mut any = false;
                    for c in &group {
                        any |= ayatsuri_core::edit::set_parent(m, *c, parent).is_some();
                    }
                    any
                }) {
                    let now: Vec<String> =
                        s.puppet.model().deformers.iter().map(|d| d.id.clone()).collect();
                    let index_of = |id: &String| now.iter().position(|n| n == id);
                    self.def_locked = locked.iter().filter_map(index_of).collect();
                    self.def_collapsed = folded.iter().filter_map(index_of).collect();
                    if let Some(id) = picked {
                        self.selected = index_of(&id).map(Sel::Deformer);
                    }
                    self.def_pick = picked_ids.iter().filter_map(index_of).collect();
                    if count > 1 {
                        log::info!("re-parented {count} objects under {parent:?}");
                    } else {
                        log::info!("re-parented {child:?} under {parent:?}");
                    }
                } else {
                    log::warn!("can't move a deformer under itself or its own children");
                }
            }
            DefCmd::ClipBy(mi) => self.start_clip_pick(mi),
            DefCmd::EditPath(mi, level) => {
                self.selected = Some(Sel::Mesh(mi));
                self.multi_sel = vec![mi];
                self.edit_level = level;
                self.tool = Tool::DeformPath;
            }
            DefCmd::DeletePath(mi, level) => {
                if self.deform_paths.remove(&(mi, level)).is_some() {
                    self.path_grab = None;
                    let name = self.session.as_ref().map(|s| s.mesh_name(mi)).unwrap_or_default();
                    log::info!("deleted the level {level} deform path on {name}");
                }
            }
            DefCmd::DeleteMesh(mi) => {
                let meshes = self.mesh_pick_with(mi);
                self.delete_meshes(meshes);
            }
            DefCmd::DuplicateAlone(i) => self.duplicate_deformers_alone(i),
            DefCmd::Delete(i) => {
                // a deformer in the pick deletes the whole pick, last first
                // so the earlier indices hold, as one undo step
                let group = def_group(self.selected, &self.def_pick);
                let mut gone = if group.contains(&i) { group } else { vec![i] };
                gone.sort_unstable_by(|a, b| b.cmp(a));
                let Some(s) = &mut self.session else { return };
                let names: Vec<String> = gone
                    .iter()
                    .filter_map(|&d| s.puppet.model().deformers.get(d).map(|d| d.id.clone()))
                    .collect();
                if s.edit(|m| {
                    let mut any = false;
                    for &d in &gone {
                        any |= ayatsuri_core::edit::delete_deformer(m, d);
                    }
                    any
                }) {
                    log::info!("deleted deformer(s) {}", names.join(", "));
                    // indices past each one moved down
                    let fix = |set: &mut std::collections::HashSet<usize>| {
                        *set = set
                            .iter()
                            .filter(|d| !gone.contains(d))
                            .map(|&d| d - gone.iter().filter(|&&g| g < d).count())
                            .collect();
                    };
                    fix(&mut self.def_collapsed);
                    fix(&mut self.def_locked);
                    self.def_pick.clear();
                    self.def_anchor = None;
                    if matches!(self.selected, Some(Sel::Deformer(_))) {
                        self.selected = None;
                    }
                }
            }
        }
    }

    /// Copy deformer `i`, or the whole pick when it is in it, each beside
    /// its original with every keyform and none of what is under it, as one
    /// undo step. Each copy is named after its original with " copy", and
    /// the copies are picked after.
    pub(super) fn duplicate_deformers_alone(&mut self, i: usize) {
        let group = def_group(self.selected, &self.def_pick);
        let mut from = if group.contains(&i) { group } else { vec![i] };
        from.sort_unstable();
        let Some(s) = &mut self.session else { return };
        let names: Vec<String> = from.iter().map(|&d| s.deformer_name(d)).collect();
        let mut made: Vec<usize> = Vec::new();
        if !s.edit(|m| {
            for &d in &from {
                made.extend(ayatsuri_core::edit::duplicate_deformer_alone(m, d));
            }
            !made.is_empty()
        }) {
            log::warn!("only warp and rotation deformers duplicate alone");
            return;
        }
        let n = s.puppet.model().deformers.len();
        if s.deformer_names.len() < n {
            s.deformer_names.resize(n, String::new());
        }
        // a bone in the pick makes no copy: names go with the ones that did
        let copied: Vec<&String> = from
            .iter()
            .zip(&names)
            .filter(|&(&d, _)| !s.puppet.model().deformers.get(d).is_some_and(|x| x.kind.is_bone()))
            .map(|(_, name)| name)
            .collect();
        for (&c, name) in made.iter().zip(&copied) {
            if let Some(slot) = s.deformer_names.get_mut(c) {
                *slot = crate::i18n::trf("{name} copy", &[("name", name)]).to_string();
            }
        }
        log::info!("duplicated deformer(s) alone: {}", names.join(", "));
        self.selected = made.first().map(|&d| Sel::Deformer(d));
        self.def_pick = made;
        self.multi_sel.clear();
    }

    /// The meshes that reach past their own art on the atlas (Mesh Edit
    /// grew them), whose exported texture would show a neighbour's pixels
    /// until the atlas is laid out again.
    pub(crate) fn outgrown_meshes(&self) -> Vec<usize> {
        let Some(s) = &self.session else { return Vec::new() };
        let sizes = s.page_sizes();
        let art = s.art_boxes();
        s.puppet
            .model()
            .art_meshes
            .iter()
            .enumerate()
            .filter(|(i, m)| {
                let Some(b) = art.get(*i).filter(|b| b[0] > -1.0) else { return false };
                let Some(&(pw, ph)) = sizes.get(m.texture as usize) else { return false };
                // half a pixel past the art counts
                let (tu, tv) = (0.5 / pw.max(1) as f32, 0.5 / ph.max(1) as f32);
                m.uvs.as_chunks::<2>().0.iter().any(|uv| {
                    uv[0] < b[0] - tu || uv[0] > b[2] + tu || uv[1] < b[1] - tv || uv[1] > b[3] + tv
                })
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Lay the atlas out again when a mesh reaches past its own art, so the
    /// pages hold only each mesh's own pixels and no export shows a
    /// neighbour's: one undo step, at the size of the biggest page now.
    pub(crate) fn repack_if_outgrown(&mut self, ctx: &egui::Context) {
        let outgrown = self.outgrown_meshes();
        let Some(s) = &mut self.session else { return };
        let sizes = s.page_sizes();
        let art = s.art_boxes();
        let model = s.puppet.model();
        // layers still on their own textures have no neighbours to show;
        // the atlas waits for the rigger to make it
        if outgrown.is_empty() || s.atlas_pending() {
            return;
        }
        let pieces = crate::atlas::pieces(model, &sizes, &art);
        let page = pieces
            .iter()
            .filter_map(|p| sizes.get(p.page))
            .map(|&(w, h)| w.max(h))
            .max()
            .unwrap_or(4096)
            .clamp(crate::atlas::MIN_PAGE, crate::atlas::MAX_PAGE);
        let names: Vec<String> = outgrown.iter().take(3).map(|&i| s.mesh_name(i)).collect();
        match crate::atlas::auto_layout(&pieces, page, true)
            .and_then(|layout| s.apply_atlas(ctx, &pieces, &layout))
        {
            Ok(()) => log::info!(
                "atlas laid out again: {} mesh(es) outgrew their art ({})",
                outgrown.len(),
                names.join(", ")
            ),
            Err(e) => log::warn!("atlas: could not lay it out again: {e}"),
        }
    }

    /// Open Rename Deformer on a deformer's current name and ID.
    pub(super) fn open_def_rename(&mut self, i: usize) {
        let Some(s) = &self.session else { return };
        let Some(d) = s.puppet.model().deformers.get(i) else { return };
        let name = s.deformer_names.get(i).cloned().unwrap_or_default();
        self.def_rename = Some((Sel::Deformer(i), name, d.id.clone(), false));
    }

    /// Open Rename Art Mesh on a mesh's current name and ID.
    pub(super) fn open_mesh_rename(&mut self, i: usize) {
        let Some(s) = &self.session else { return };
        let Some(m) = s.puppet.model().art_meshes.get(i) else { return };
        let name = s.mesh_names.get(i).cloned().unwrap_or_default();
        self.def_rename = Some((Sel::Mesh(i), name, m.id.clone(), false));
    }

    /// Open Rename Part on a part's current name and ID.
    pub(super) fn open_part_rename(&mut self, i: usize) {
        let Some(s) = &self.session else { return };
        let Some(p) = s.puppet.model().parts.get(i) else { return };
        let name = s.part_names.get(i).cloned().unwrap_or_default();
        self.def_rename = Some((Sel::Part(i), name, p.id.clone(), false));
    }

    /// The rename shortcut: Rename on whatever is selected, a part,
    /// deformer or art mesh, or Edit Parameter on a selected parameter.
    pub(super) fn rename_selected(&mut self) {
        match self.selected {
            Some(Sel::Part(i)) => self.open_part_rename(i),
            Some(Sel::Deformer(i)) => self.open_def_rename(i),
            Some(Sel::Mesh(i)) => self.open_mesh_rename(i),
            Some(Sel::Parameter(i)) => self.run_param_cmd(ParamCmd::Edit(i)),
            None => {
                if let Some(pi) = self.sel_param {
                    self.run_param_cmd(ParamCmd::Edit(pi));
                }
            }
        }
    }

    /// Rename a part, deformer or art mesh: its name (shown in the palettes,
    /// free text, as in Cubism) and its ID (what exports and the runtime
    /// use: unique and not empty), both editable after it was made.
    pub(super) fn def_rename_window(&mut self, ctx: &egui::Context) {
        let Some((target, name, id, refused)) = &mut self.def_rename else { return };
        let (target, mut open, mut ok) = (*target, true, false);
        let title = match target {
            Sel::Mesh(_) => crate::i18n::tr("Rename Art Mesh"),
            Sel::Part(_) => crate::i18n::tr("Rename Part"),
            _ => crate::i18n::tr("Rename Deformer"),
        };
        crate::windows::Dialog::new(title).open(&mut open).show(ctx, |ui| {
            crate::windows::form(ui, "def-rename", |ui| {
                ui.label(crate::i18n::tr("Name"));
                let edit = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                // the name takes the keyboard when the dialog opens
                if ui.memory(|m| m.focused().is_none()) {
                    edit.request_focus();
                }
                ok |= edit.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter));
                ui.end_row();
                ui.label(crate::i18n::tr("ID"));
                let edit = ui.add(egui::TextEdit::singleline(id).desired_width(240.0));
                ok |= edit.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter));
                ui.end_row();
            });
            if *refused {
                ui.colored_label(
                    theme::pal().rotation_red,
                    crate::i18n::tr("That ID is empty or already used."),
                );
            }
            ui.add_space(6.0);
            ok |= ui.button(crate::i18n::tr("Rename")).clicked();
        });
        if ok {
            let (name, id) = (name.trim().to_string(), id.trim().to_string());
            let Some(s) = &mut self.session else { return };
            let (kind, i, same_id) = match target {
                Sel::Mesh(i) => {
                    ("art mesh", i, s.puppet.model().art_meshes.get(i).is_some_and(|m| m.id == id))
                }
                Sel::Deformer(i) => {
                    ("deformer", i, s.puppet.model().deformers.get(i).is_some_and(|d| d.id == id))
                }
                Sel::Part(i) => {
                    ("part", i, s.puppet.model().parts.get(i).is_some_and(|p| p.id == id))
                }
                _ => {
                    self.def_rename = None;
                    return;
                }
            };
            let renamed = same_id
                || s.edit(|m| match target {
                    Sel::Mesh(i) => ayatsuri_core::edit::rename_art_mesh(m, i, &id),
                    Sel::Part(i) => ayatsuri_core::edit::rename_part(m, i, &id),
                    _ => ayatsuri_core::edit::rename_deformer(m, i, &id),
                });
            if !renamed {
                log::warn!("{kind} {i}: the ID {id:?} is empty or already used");
                if let Some(r) = &mut self.def_rename {
                    r.3 = true;
                }
                return;
            }
            if !same_id {
                log::info!("{kind} {i}: ID changed to {id}");
            }
            let names = match kind {
                "art mesh" => &mut s.mesh_names,
                "part" => &mut s.part_names,
                _ => &mut s.deformer_names,
            };
            if let Some(n) = names.get_mut(i).filter(|n| **n != name) {
                *n = name.clone();
                s.modified = true;
                log::info!("{kind} {i}: renamed to {name:?}");
            }
            self.def_rename = None;
        } else if !open {
            self.def_rename = None;
        }
    }
    /// Open Conversion Divisions on a warp's current columns and rows.
    pub(super) fn open_def_division(&mut self, i: usize) {
        let Some(s) = &self.session else { return };
        if let Some(DeformerKind::Warp(w)) = s.puppet.model().deformers.get(i).map(|d| &d.kind) {
            self.def_division = Some((i, w.cols, w.rows));
        }
    }

    /// Conversion Divisions: a warp's columns and rows after it was made.
    /// Every keyform's grid is sampled again, so what the warp holds keeps
    /// its shape; a coarser grid loses the bends between the points it
    /// keeps, which the dialog says.
    pub(super) fn def_division_window(&mut self, ctx: &egui::Context) {
        let Some((i, cols, rows)) = &mut self.def_division else { return };
        let (i, mut open, mut ok) = (*i, true, false);
        let was = self.session.as_ref().and_then(|s| match s.puppet.model().deformers.get(i) {
            Some(d) => match &d.kind {
                DeformerKind::Warp(w) => Some((w.cols, w.rows)),
                DeformerKind::Rotation(_) | DeformerKind::Bone(_) => None,
            },
            None => None,
        });
        let Some((was_cols, was_rows)) = was else {
            self.def_division = None;
            return;
        };
        crate::windows::Dialog::new(crate::i18n::tr("Conversion Divisions")).open(&mut open).show(
            ctx,
            |ui| {
                crate::windows::form(ui, "def-division", |ui| {
                    ui.label(crate::i18n::tr("Conversion divisions"));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(cols).range(1..=64).prefix("W "));
                        ui.add(egui::DragValue::new(rows).range(1..=64).prefix("H "));
                    });
                    ui.end_row();
                });
                if *cols < was_cols || *rows < was_rows {
                    ui.weak(crate::i18n::tr(
                        "Fewer divisions keep the shape only at the points that remain.",
                    ));
                }
                ui.add_space(6.0);
                ok = ui
                    .add_enabled(
                        (*cols, *rows) != (was_cols, was_rows),
                        egui::Button::new(crate::i18n::tr("Apply")),
                    )
                    .clicked();
            },
        );
        if ok {
            let (cols, rows) = (*cols, *rows);
            self.apply_warp_division(i, cols, rows);
            self.def_division = None;
        } else if !open {
            self.def_division = None;
        }
    }

    /// Change warp `i`'s conversion division as one undo step: its grids
    /// are sampled again, and the Bezier handles and picked points, made for
    /// the old grid, are dropped.
    pub(super) fn apply_warp_division(&mut self, i: usize, cols: u32, rows: u32) {
        let Some(s) = &mut self.session else { return };
        if s.edit(|m| ayatsuri_core::edit::set_warp_division(m, i, cols, rows)) {
            s.bezier_nets.retain(|&(d, _), _| d != i);
            self.bezier_div.remove(&i);
            self.pts = point_edit::PointState::default();
            log::info!("deformer {i}: divisions now {cols}x{rows}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_core::edit::{NewDeformer, create_deformer};

    #[test]
    fn a_deformer_duplicates_alone_and_the_copy_is_picked() {
        let ctx = egui::Context::default();
        let mut s = Session::create(&ctx, "t".into(), String::new(), Model::new()).unwrap();
        s.edit(|m| {
            let warp = NewDeformer::Warp { rows: 2, cols: 2 };
            let w = create_deformer(m, warp, &[], None, (0.0, 0.0, 1.0, 1.0), None, "W".into());
            let bone = ayatsuri_core::bone_edit::create_bone(
                m,
                None,
                None,
                (0.0, 0.0),
                (0.0, 1.0),
                "A".into(),
            );
            w.is_some() && bone.is_some()
        });
        s.deformer_names[0] = "Face".into();
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        // the pick holds the warp and a bone: only the warp makes a copy
        ed.selected = Some(Sel::Deformer(0));
        ed.def_pick = vec![0, 1];
        ed.run_def_cmd(DefCmd::DuplicateAlone(0));
        let s = ed.session.as_ref().unwrap();
        let model = s.puppet.model();
        assert_eq!(model.deformers.len(), 3);
        assert_eq!(model.deformers[2].id, "W_copy");
        assert_eq!(s.deformer_name(2), "Face copy");
        assert_eq!(ed.selected, Some(Sel::Deformer(2)));
        assert_eq!(ed.def_pick, vec![2]);
    }
}
