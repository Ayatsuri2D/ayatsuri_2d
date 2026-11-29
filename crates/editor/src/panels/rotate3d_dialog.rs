// Modeling > Parameter > 3D Rotation Expression: write the keyforms of the
// registered meshes and deformers on an X and/or a Y parameter as the
// objects turned in 3D about a pivot and projected back onto the canvas
// (the core's `rotate3d::rotate_3d`). The dialog is modeless: register
// what is selected, pick the parameters and their keys, place the pivot
// (drag the marker on the canvas or type it), set the depth, dome,
// perspective and angle, then Update keyforms writes it all in one undo
// step. Cubism's tool of the same name is the model.

use ayatsuri_core::edit::Target;
use ayatsuri_core::rotate3d::{Rotate3d, can_rotate, rest_bounds, rotate_3d};
use ayatsuri_format::model::Model;
use egui::{Ui, vec2};

use super::EditorUi;
use super::sphere_dialog::{default_keys, parse_keys};
use crate::i18n::{tr, trf};

pub(super) struct Rotate3dDialog {
    /// The objects registered to turn.
    targets: Vec<Target>,
    use_x: bool,
    param_x: usize,
    /// The keys to write, as typed: "-30, 0, 30".
    keys_x: String,
    use_y: bool,
    param_y: usize,
    keys_y: String,
    /// The centre of rotation, canvas pixels; the view draws it as a
    /// crosshair and drags it.
    pub(super) pivot: (f32, f32),
    /// The push toward the viewer before turning, canvas pixels.
    depth: f32,
    bulge: f32,
    perspective: f32,
    max_angle: f32,
}

/// The parameter with this standard ID, when the model has it.
fn param_by_id(model: &Model, id: &str) -> Option<usize> {
    model.parameters.iter().position(|p| p.id == id)
}

/// The middle of the registered objects' default forms, canvas pixels;
/// the canvas centre when none has points.
fn centre_px(model: &Model, targets: &[Target]) -> (f32, f32) {
    let c = &model.canvas;
    let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &t in targets {
        if let Some((x0, y0, x1, y1)) = rest_bounds(model, t) {
            b = (b.0.min(x0), b.1.min(y0), b.2.max(x1), b.3.max(y1));
        }
    }
    if b.0 <= b.2 && b.1 <= b.3 {
        (
            c.origin_x + (b.0 + b.2) * 0.5 * c.pixels_per_unit,
            c.origin_y + (b.1 + b.3) * 0.5 * c.pixels_per_unit,
        )
    } else {
        (c.width * 0.5, c.height * 0.5)
    }
}

impl EditorUi {
    /// The selected objects this tool can turn: the outermost selected
    /// deformers, else the selected meshes, less parts, bones and skinned
    /// meshes.
    fn rotate3d_selection(&self) -> Vec<Target> {
        let Some(s) = &self.session else { return Vec::new() };
        let model = s.puppet.model();
        self.flip_targets().into_iter().filter(|&t| can_rotate(model, t)).collect()
    }

    /// Open the dialog on the selection, Angle X and Angle Y when the model
    /// has them, the pivot in the middle of the selection.
    pub(super) fn open_rotate3d_dialog(&mut self) {
        let targets = self.rotate3d_selection();
        let Some(s) = &self.session else { return };
        let model = s.puppet.model();
        if model.parameters.is_empty() {
            log::warn!("3D rotation expression needs a parameter; the model has none");
            return;
        }
        if let Some(dlg) = &mut self.rotate3d_dlg {
            for t in targets {
                if !dlg.targets.contains(&t) {
                    dlg.targets.push(t);
                }
            }
            return;
        }
        let param_x = param_by_id(model, "ParamAngleX").unwrap_or(0);
        let param_y = param_by_id(model, "ParamAngleY").unwrap_or(if param_x == 0 {
            1.min(model.parameters.len() - 1)
        } else {
            0
        });
        let pivot = centre_px(model, &targets);
        self.rotate3d_dlg = Some(Rotate3dDialog {
            targets,
            use_x: true,
            param_x,
            keys_x: default_keys(model, param_x),
            use_y: param_y != param_x,
            param_y,
            keys_y: default_keys(model, param_y),
            pivot,
            depth: 0.0,
            bulge: 0.0,
            perspective: 0.0,
            max_angle: 30.0,
        });
    }

    pub(super) fn rotate3d_dialog(&mut self, ui: &mut Ui) {
        if self.rotate3d_dlg.is_none() {
            return;
        }
        let Some(s) = &self.session else {
            self.rotate3d_dlg = None;
            return;
        };
        let model = s.puppet.model();
        let selection = self.rotate3d_selection();
        let Some(dlg) = &mut self.rotate3d_dlg else { return };
        // an object deleted meanwhile leaves the list
        dlg.targets.retain(|&t| can_rotate(model, t));
        let name = |t: Target| -> String {
            match t {
                Target::ArtMesh(i) => s.mesh_name(i),
                Target::Deformer(i) => s.deformer_name(i),
                Target::Part(_) => String::new(),
            }
        };
        let param_name = |i: usize| -> String {
            match s.param_names.get(i).filter(|n| !n.trim().is_empty()) {
                Some(n) => n.clone(),
                None => model.parameters.get(i).map(|p| p.id.clone()).unwrap_or_default(),
            }
        };
        let keyed = |t: Target, param: usize| -> bool {
            ayatsuri_core::keyform::keys_on(model, t, param).is_some_and(|k| !k.is_empty())
        };
        let n = model.parameters.len();
        let mut open = true;
        let mut go = false;
        crate::windows::Dialog::new(tr("3D Rotation Expression")).open(&mut open).width(440.0).show(
            ui.ctx(),
            |ui| {
                ui.label(tr(
                    "Turn the registered objects in 3D about a pivot and write the result as keyforms on the turning parameters: a base for head angles to edit from.",
                ));
                ui.add_space(4.0);

                // ---- the objects ----
                ui.horizontal(|ui| {
                    ui.strong(tr("Objects"));
                    let fresh: Vec<Target> =
                        selection.iter().copied().filter(|t| !dlg.targets.contains(t)).collect();
                    if ui
                        .add_enabled(!fresh.is_empty(), egui::Button::new(tr("Register selection")))
                        .on_hover_text(tr("Add what is selected in the view to the list"))
                        .clicked()
                    {
                        dlg.targets.extend(fresh);
                    }
                    if ui
                        .add_enabled(!dlg.targets.is_empty(), egui::Button::new(tr("Clear")))
                        .clicked()
                    {
                        dlg.targets.clear();
                    }
                });
                if dlg.targets.is_empty() {
                    ui.weak(tr(
                        "Nothing registered. Select meshes or deformers in the view and press Register selection.",
                    ));
                } else {
                    egui::ScrollArea::vertical().max_height(96.0).show(ui, |ui| {
                        let mut drop = None;
                        for (i, &t) in dlg.targets.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui.small_button(egui_phosphor::regular::X).clicked() {
                                    drop = Some(i);
                                }
                                ui.label(name(t));
                            });
                        }
                        if let Some(i) = drop {
                            dlg.targets.remove(i);
                        }
                    });
                }
                ui.add_space(6.0);

                // ---- the parameters ----
                ui.strong(tr("Mapping parameters"));
                crate::windows::form(ui, "rotate3d-params", |ui| {
                    for (label, on, param, keys, salt) in [
                        (
                            tr("X direction (turn left and right)"),
                            &mut dlg.use_x,
                            &mut dlg.param_x,
                            &mut dlg.keys_x,
                            "rot3d-px",
                        ),
                        (
                            tr("Y direction (turn down and up)"),
                            &mut dlg.use_y,
                            &mut dlg.param_y,
                            &mut dlg.keys_y,
                            "rot3d-py",
                        ),
                    ] {
                        ui.checkbox(on, label);
                        let before = *param;
                        ui.add_enabled_ui(*on, |ui| {
                            egui::ComboBox::from_id_salt(salt)
                                .selected_text(param_name(*param))
                                .width(220.0)
                                .show_ui(ui, |ui| {
                                    for i in 0..n {
                                        ui.selectable_value(param, i, param_name(i));
                                    }
                                });
                        });
                        if *param != before {
                            *keys = default_keys(model, *param);
                        }
                        ui.end_row();
                        ui.label(tr("Keys"));
                        ui.add_enabled(
                            *on,
                            egui::TextEdit::singleline(keys).desired_width(220.0),
                        );
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);

                // ---- the 3D settings ----
                ui.strong(tr("3D rotation"));
                crate::windows::form(ui, "rotate3d-3d", |ui| {
                    ui.label(tr("Centre of rotation"));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut dlg.pivot.0).speed(1.0).prefix("X "));
                        ui.add(egui::DragValue::new(&mut dlg.pivot.1).speed(1.0).prefix("Y "));
                        if ui
                            .button(tr("Centre on objects"))
                            .on_hover_text(tr("The middle of the registered objects"))
                            .clicked()
                        {
                            dlg.pivot = centre_px(model, &dlg.targets);
                        }
                    })
                    .response
                    .on_hover_text(tr(
                        "Canvas pixels. The marker on the canvas can be dragged too.",
                    ));
                    ui.end_row();
                    ui.label(tr("Offset in Z direction"));
                    ui.add(egui::DragValue::new(&mut dlg.depth).speed(1.0).suffix(" px"))
                        .on_hover_text(tr(
                            "How far the objects sit in front of the pivot before turning; a nose pushed forward swings further than the face",
                        ));
                    ui.end_row();
                    ui.label(tr("Dome"));
                    ui.add(egui::DragValue::new(&mut dlg.bulge).range(0.0..=1.0).speed(0.01))
                        .on_hover_text(tr(
                            "Lifts the middle of each object toward the viewer, 1 by half its smaller extent, so it turns like a ball rather than a card",
                        ));
                    ui.end_row();
                    ui.label(tr("Perspective strength"));
                    ui.add(
                        egui::DragValue::new(&mut dlg.perspective).range(0.0..=4.0).speed(0.01),
                    )
                    .on_hover_text(tr(
                        "0 is a parallel projection; above it the near side grows and the far side shrinks (the camera stands one canvas diagonal over this value away)",
                    ));
                    ui.end_row();
                    ui.label(tr("Angle range"));
                    ui.add(egui::DragValue::new(&mut dlg.max_angle).range(1.0..=180.0).suffix("°"))
                        .on_hover_text(tr(
                            "The turn at the end of each parameter's range farther from its default",
                        ));
                    ui.end_row();
                });
                ui.add_space(4.0);

                // ---- what stands in the way ----
                let mut can = !dlg.targets.is_empty();
                let active: Vec<usize> = [(dlg.use_x, dlg.param_x), (dlg.use_y, dlg.param_y)]
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, p)| *p)
                    .collect();
                if active.is_empty() {
                    can = false;
                    ui.colored_label(ui.visuals().warn_fg_color, tr("Tick at least one direction."));
                }
                if active.len() == 2 && active.first() == active.get(1) {
                    can = false;
                    ui.colored_label(ui.visuals().warn_fg_color, tr("Pick two different parameters."));
                }
                if active.iter().any(|&p| model.parameters.get(p).is_some_and(|q| q.blend_shape)) {
                    can = false;
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr("A blend shape parameter cannot turn an object."),
                    );
                }
                for (on, keys, which) in
                    [(dlg.use_x, &dlg.keys_x, dlg.param_x), (dlg.use_y, &dlg.keys_y, dlg.param_y)]
                {
                    if on && parse_keys(keys).is_none() {
                        can = false;
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            trf(
                                "The keys for {name} must be numbers, like -30, 0, 30.",
                                &[("name", &param_name(which))],
                            ),
                        );
                    }
                }
                let overwritten = dlg
                    .targets
                    .iter()
                    .filter(|&&t| active.iter().any(|&p| keyed(t, p)))
                    .count();
                if overwritten > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        trf(
                            "{n} object(s) already have keys on these parameters; the keyforms on them will be replaced.",
                            &[("n", &overwritten.to_string())],
                        ),
                    );
                }
                ui.weak(tr(
                    "The default key is the front and keeps its shape. The result is plain keyforms, so every key can be edited afterwards; Update again rewrites them from the front.",
                ));
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            can,
                            egui::Button::new(tr("Update keyforms")).min_size(vec2(120.0, 0.0)),
                        )
                        .clicked()
                    {
                        go = true;
                    }
                });
            },
        );
        if go {
            self.run_rotate3d_dialog();
        } else if !open {
            self.rotate3d_dlg = None;
        }
    }

    /// Update keyforms: every registered object in one undo step. The
    /// dialog stays open for another round.
    fn run_rotate3d_dialog(&mut self) {
        let Some(dlg) = &self.rotate3d_dlg else { return };
        let Some(s) = &mut self.session else { return };
        let keys_x = if dlg.use_x { parse_keys(&dlg.keys_x) } else { Some(Vec::new()) };
        let keys_y = if dlg.use_y { parse_keys(&dlg.keys_y) } else { Some(Vec::new()) };
        let (Some(keys_x), Some(keys_y)) = (keys_x, keys_y) else { return };
        let c = &s.puppet.model().canvas;
        let ppu = c.pixels_per_unit.max(1e-6);
        let p = Rotate3d {
            param_x: dlg.use_x.then_some(dlg.param_x),
            param_y: dlg.use_y.then_some(dlg.param_y),
            keys_x,
            keys_y,
            pivot: ((dlg.pivot.0 - c.origin_x) / ppu, (dlg.pivot.1 - c.origin_y) / ppu),
            depth: dlg.depth / ppu,
            bulge: dlg.bulge,
            perspective: dlg.perspective,
            max_angle_deg: dlg.max_angle,
        };
        let targets = dlg.targets.clone();
        let mut written = 0usize;
        let done = s.edit(|m| {
            for &t in &targets {
                if rotate_3d(m, t, &p) {
                    written += 1;
                }
            }
            written > 0
        });
        let model = s.puppet.model();
        let id = |q: Option<usize>| {
            q.and_then(|q| model.parameters.get(q)).map(|p| p.id.clone()).unwrap_or_default()
        };
        if done {
            log::info!(
                "3D rotation expression: {written} of {} object(s) written on {} / {}, pivot ({:.0}, {:.0}) px, Z {:.0} px, dome {:.2}, perspective {:.2}, {}° at the ends",
                targets.len(),
                id(p.param_x),
                id(p.param_y),
                dlg.pivot.0,
                dlg.pivot.1,
                dlg.depth,
                dlg.bulge,
                dlg.perspective,
                dlg.max_angle
            );
        } else {
            log::warn!(
                "3D rotation expression: nothing written; it needs registered meshes, warps or rotation deformers and a parameter that is not a blend shape"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pivot_defaults_to_the_middle_of_the_objects_in_canvas_pixels() {
        let mut m = Model::new();
        m.canvas.pixels_per_unit = 2.0;
        m.canvas.origin_x = 100.0;
        m.canvas.origin_y = 50.0;
        m.canvas.width = 400.0;
        m.canvas.height = 300.0;
        assert_eq!(centre_px(&m, &[]), (200.0, 150.0));
        m.art_meshes.push(ayatsuri_format::model::ArtMesh {
            id: "M".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 3,
            uvs: vec![0.0; 6],
            indices: vec![0, 1, 2],
            masks: vec![],
            clip_group: None,
            clip_inherit: false,
            binding: Default::default(),
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![0.0, 0.0, 10.0, 0.0, 10.0, 20.0],
            blend_shapes: vec![],
            multiply: vec![],
            screen: vec![],
            skin: None,
        });
        // the box 0..10 by 0..20 in model units, its middle at (5, 10),
        // is (110, 70) on the canvas
        assert_eq!(centre_px(&m, &[Target::ArtMesh(0)]), (110.0, 70.0));
    }
}
