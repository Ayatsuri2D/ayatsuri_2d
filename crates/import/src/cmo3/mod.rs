//! Cubism Editor projects (`.cmo3`) as full models: art, meshes, parts, the
//! deformer tree, parameters with their folders, every keyform, physics
//! and draw order. Worked out from project files (see the research notes);
//! coordinates follow moc3's conventions, so the same conversions apply.

mod build;
mod caff;
mod caffw;
mod check;
mod extract;
mod patch;
mod write;
mod xml;
mod xmlw;

pub use build::Cmo3;
pub use patch::{Patched, cmo3_hash, to_cmo3_onto};
pub use write::{Cmo3Editing, Cmo3Editor, Cmo3Export, to_cmo3, to_cmo3_for};

/// A project as a rig-ready model, with its display names and folders.
pub fn from_cmo3(bytes: &[u8], name: &str) -> Result<Cmo3, crate::ImportError> {
    let caff = caff::Caff::open(bytes)?;
    let xml = caff.main_xml()?;
    let doc = xml::Doc::parse(&xml)?;
    let ex = extract::extract(&caff, &doc)?;
    build::build(ex, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::model::DeformerKind;

    fn corpus(name: &str) -> Option<Vec<u8>> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../ayatsuri2d-research/corpus")
            .join(name);
        std::fs::read(p).ok()
    }

    /// A model built here goes out as a project and comes back the same:
    /// meshes under a warp and a rotation, keyforms, a folder, physics,
    /// and the art itself.
    #[test]
    fn a_model_round_trips_through_a_written_project() {
        use ayatsuri_format::model::*;
        let mut rgba = vec![0u8; 40 * 30 * 4];
        for px in rgba.chunks_mut(4) {
            px.copy_from_slice(&[220, 30, 30, 255]);
        }
        let mut blue = vec![0u8; 20 * 20 * 4];
        for px in blue.chunks_mut(4) {
            px.copy_from_slice(&[30, 30, 220, 255]);
        }
        let layer = |name: &str, x, y, w, h, rgba| crate::layers::Layer {
            name: name.into(),
            groups: vec!["Body".into()],
            x,
            y,
            width: w,
            height: h,
            rgba,
            visible: true,
            opacity: 1.0,
            clip_to_below: false,
            blend: crate::layers::Blend::NORMAL,
        };
        let doc = crate::layers::Document {
            width: 128,
            height: 96,
            layers: vec![layer("red", 10, 20, 40, 30, rgba), layer("blue", 60, 50, 20, 20, blue)],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        // a 5.3 blend on one mesh, a compatible one on the other
        model.art_meshes[0].blend =
            Blend { color: ColorBlend::SoftLight, alpha: AlphaBlend::Disjoint };
        model.art_meshes[1].blend =
            Blend { color: ColorBlend::MultiplyCompatible, alpha: AlphaBlend::Over };
        model.art_meshes[1].flags |= flags::BLEND_MULTIPLICATIVE;
        model.parameters.push(Parameter {
            id: "ParamA".into(),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: false,
        });
        let c = model.canvas;
        let unit = |px: f32, py: f32| {
            ((px - c.origin_x) / c.pixels_per_unit, (py - c.origin_y) / c.pixels_per_unit)
        };
        // a 2x2 warp over the canvas, identity at key 0 and bulged at key 1
        let (gx0, gy0) = unit(0.0, 0.0);
        let (gx1, gy1) = unit(128.0, 96.0);
        let mut grid = Vec::new();
        for r in 0..3 {
            for col in 0..3 {
                grid.push(gx0 + (gx1 - gx0) * col as f32 / 2.0);
                grid.push(gy0 + (gy1 - gy0) * r as f32 / 2.0);
            }
        }
        let mut bulged = grid.clone();
        bulged[8] += 0.1;
        bulged[9] -= 0.05;
        let axis = Binding {
            curves: Vec::new(),
            axes: vec![BindingAxis { parameter: 0, keys: vec![0.0, 1.0] }],
        };
        model.deformers.push(Deformer {
            id: "Warp".into(),
            parent_part: Some(0),
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: axis.clone(),
            kind: DeformerKind::Warp(WarpData {
                rows: 2,
                cols: 2,
                quad: true,
                opacities: vec![1.0, 1.0],
                positions: grid.iter().chain(bulged.iter()).copied().collect(),
            }),
            // darker at key 1, and a blue screen there
            multiply: vec![1.0, 1.0, 1.0, 0.5, 0.5, 0.5],
            screen: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.25],
            blend_shapes: Vec::new(),
        });
        model.deformers.push(Deformer {
            id: "Rotation".into(),
            parent_part: Some(0),
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Rotation(RotationData {
                base_angle: 0.0,
                opacities: vec![1.0],
                angles: vec![0.0],
                origins_x: vec![0.0],
                origins_y: vec![0.0],
                scales: vec![1.0],
                reflect_x: vec![false],
                reflect_y: vec![false],
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        });
        // the red mesh under the warp, in grid space, two keyforms
        {
            let m = &mut model.art_meshes[0];
            m.parent_deformer = Some(0);
            m.binding = axis;
            let local: Vec<f32> = m
                .positions
                .chunks(2)
                .flat_map(|p| [(p[0] - gx0) / (gx1 - gx0), (p[1] - gy0) / (gy1 - gy0)])
                .collect();
            m.positions = local.iter().chain(local.iter()).copied().collect();
            m.opacities = vec![1.0, 0.5];
            m.draw_orders = vec![500.0, 600.0];
        }
        // the blue mesh under the rotation, offsets from its origin
        model.art_meshes[1].parent_deformer = Some(1);
        model.physics = Some(PhysicsRig {
            fps: 30.0,
            gravity_x: 0.0,
            gravity_y: -1.0,
            wind_x: 0.0,
            wind_y: 0.0,
            groups: vec![PhysicsGroup {
                id: "PhysicsSetting1".into(),
                name: "Sway".into(),
                inputs: vec![PhysicsInput {
                    param: "ParamA".into(),
                    weight: 100.0,
                    kind: PhysicsIo::X,
                    reflect: false,
                }],
                outputs: vec![PhysicsOutput {
                    param: "ParamA".into(),
                    vertex: 1,
                    scale: 7.5,
                    weight: 100.0,
                    kind: PhysicsIo::Angle,
                    reflect: true,
                }],
                nodes: vec![
                    PhysicsNode {
                        x: 0.0,
                        y: 0.0,
                        mobility: 1.0,
                        delay: 1.0,
                        acceleration: 1.0,
                        radius: 0.0,
                    },
                    PhysicsNode {
                        x: 0.0,
                        y: 5.0,
                        mobility: 0.9,
                        delay: 1.0,
                        acceleration: 1.0,
                        radius: 5.0,
                    },
                ],
                norm_position: PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
                norm_angle: PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
            }],
        });
        let bytes = to_cmo3(&Cmo3Export {
            name: "roundtrip",
            model: &model,
            textures: &imported.textures,
            param_names: &["Sway amount".to_string()],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &model
                .deformers
                .iter()
                .map(|d| if d.id == "Warp" { "Hair sway".to_string() } else { String::new() })
                .collect::<Vec<_>>(),
            param_groups: &[("Motion".to_string(), vec![0])],
            editing: Default::default(),
        })
        .unwrap();
        let back = from_cmo3(&bytes, "roundtrip").unwrap();
        let m = &back.imported.model;
        assert_eq!(m.art_meshes.len(), 2);
        assert_eq!(m.deformers.len(), 2);
        assert_eq!(
            m.art_meshes.iter().map(|x| x.blend).collect::<Vec<_>>(),
            model.art_meshes.iter().map(|x| x.blend).collect::<Vec<_>>()
        );
        assert_eq!(m.parameters.len(), 1);
        let warp = m.deformers.iter().find(|d| matches!(d.kind, DeformerKind::Warp(_))).unwrap();
        assert_eq!(warp.multiply, vec![1.0, 1.0, 1.0, 0.5, 0.5, 0.5], "multiply colours come back");
        assert_eq!(warp.screen, vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.25]);
        assert!(m.art_meshes.iter().all(|a| a.multiply.is_empty()), "neutral stays empty");
        assert_eq!(back.param_names, vec!["Sway amount".to_string()]);
        assert_eq!(back.param_groups, vec![("Motion".to_string(), vec![0])]);
        assert_eq!(back.imported.mesh_names, vec!["red".to_string(), "blue".to_string()]);
        assert_eq!(back.imported.part_names, vec!["Body".to_string()]);
        assert_eq!(back.within, (2, 2), "meshes rest where they did: {:?}", back.off);
        let at = m.deformers.iter().position(|d| d.id == "Warp").unwrap();
        assert_eq!(back.deformer_names[at], "Hair sway", "the name comes back, apart from the ID");
        let other = m.deformers.iter().position(|d| d.id != "Warp").unwrap();
        assert_eq!(back.deformer_names[other], m.deformers[other].id, "no name: the ID stands in");
        let warp = m.deformers.iter().find(|d| d.id == "Warp").unwrap();
        assert_eq!(warp.binding.axes[0].keys, vec![0.0, 1.0]);
        let DeformerKind::Warp(w) = &warp.kind else { panic!("warp") };
        assert_eq!((w.rows, w.cols), (2, 2));
        let want: Vec<f32> = grid.iter().chain(bulged.iter()).copied().collect();
        for (a, b) in w.positions.iter().zip(&want) {
            assert!((a - b).abs() < 1e-3, "warp keyforms: {:?} vs {:?}", w.positions, want);
        }
        let red = m.art_meshes.iter().position(|a| a.id == "ArtMesh0").unwrap();
        let red_mesh = &m.art_meshes[red];
        assert_eq!(
            red_mesh.parent_deformer.map(|i| m.deformers[i as usize].id.clone()),
            Some("Warp".into())
        );
        assert_eq!(red_mesh.opacities, vec![1.0, 0.5]);
        assert_eq!(red_mesh.draw_orders, vec![500.0, 600.0]);
        for (a, b) in red_mesh.positions.iter().zip(&model.art_meshes[0].positions) {
            assert!((a - b).abs() < 1e-3, "mesh keyforms in grid space");
        }
        let blue = m.art_meshes.iter().position(|a| a.id == "ArtMesh1").unwrap();
        assert_eq!(
            m.art_meshes[blue].parent_deformer.map(|i| m.deformers[i as usize].id.clone()),
            Some("Rotation".into())
        );
        let rig = m.physics.as_ref().unwrap();
        assert_eq!(rig.fps, 30.0);
        assert_eq!(rig.groups.len(), 1);
        assert_eq!(rig.groups[0].name, "Sway");
        assert_eq!(rig.groups[0].inputs[0].param, "ParamA");
        assert_eq!(rig.groups[0].outputs[0].scale, 7.5);
        assert!(rig.groups[0].outputs[0].reflect);
        assert_eq!(rig.groups[0].nodes.len(), 2);
        // the art came back: the middle of the red mesh is red in its page
        let page = image::load_from_memory(&back.imported.textures[red_mesh.texture as usize])
            .unwrap()
            .to_rgba8();
        let n = red_mesh.vertex_count as f32;
        let (cu, cv) = (
            red_mesh.uvs.iter().step_by(2).sum::<f32>() / n,
            red_mesh.uvs.iter().skip(1).step_by(2).sum::<f32>() / n,
        );
        let px =
            page.get_pixel((cu * page.width() as f32) as u32, (cv * page.height() as f32) as u32).0;
        assert!(px[0] > 200 && px[2] < 60 && px[3] == 255, "red art came back: {px:?}");
    }

    /// Bones go into a project baked, as rotation deformers, a warp and
    /// mesh keyforms, and the project poses as the bones did.
    #[test]
    fn a_layer_on_the_canvas_edge_still_exports() {
        // a layer filling the whole canvas, and one in the corner: the art
        // crop used to grow a pixel past the canvas, the packer clipped it
        // back, and the export refused with "the packer moved its art"
        let fill = |w: u32, h: u32, col: [u8; 4]| {
            let mut v = vec![0u8; (w * h * 4) as usize];
            for px in v.chunks_mut(4) {
                px.copy_from_slice(&col);
            }
            v
        };
        let layer = |name: &str, x, y, w, h, rgba| crate::layers::Layer {
            name: name.into(),
            groups: Vec::new(),
            x,
            y,
            width: w,
            height: h,
            rgba,
            visible: true,
            opacity: 1.0,
            clip_to_below: false,
            blend: crate::layers::Blend::NORMAL,
        };
        let doc = crate::layers::Document {
            width: 64,
            height: 48,
            layers: vec![
                layer("back", 0, 0, 64, 48, fill(64, 48, [40, 40, 40, 255])),
                layer("corner", 0, 0, 12, 12, fill(12, 12, [220, 30, 30, 255])),
                layer("far", 52, 36, 12, 12, fill(12, 12, [30, 220, 30, 255])),
            ],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let bytes = to_cmo3(&Cmo3Export {
            name: "edges",
            model: &imported.model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .expect("edge layers export");
        let back = from_cmo3(&bytes, "edges").unwrap();
        assert_eq!(back.imported.model.art_meshes.len(), 3);
        assert_eq!(back.within, (3, 3), "every mesh lands on its art: {:?}", back.off);
    }

    #[test]
    fn a_project_keeps_warp_mode_part_names_and_deformer_parts() {
        use ayatsuri_format::model::*;
        let fill = |w: u32, h: u32| vec![200u8; (w * h * 4) as usize];
        let doc = crate::layers::Document {
            width: 64,
            height: 48,
            layers: vec![crate::layers::Layer {
                name: "skin".into(),
                // a folder whose name starts with a space, as Cubism allows
                groups: vec![" 10".into()],
                x: 8,
                y: 8,
                width: 32,
                height: 24,
                rgba: fill(32, 24),
                visible: true,
                opacity: 1.0,
                clip_to_below: false,
                blend: crate::layers::Blend::NORMAL,
            }],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        assert_eq!(imported.part_names, vec![" 10".to_string()]);
        let c = model.canvas;
        let unit = |px: f32, py: f32| {
            ((px - c.origin_x) / c.pixels_per_unit, (py - c.origin_y) / c.pixels_per_unit)
        };
        let mut grid = Vec::new();
        for r in 0..2 {
            for col in 0..2 {
                let (x, y) = unit(64.0 * col as f32, 48.0 * r as f32);
                grid.extend([x, y]);
            }
        }
        // a triangle-split warp, inside the folder, over the whole canvas
        model.deformers.push(Deformer {
            id: "Warp".into(),
            parent_part: Some(0),
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Warp(WarpData {
                rows: 1,
                cols: 1,
                quad: false,
                opacities: vec![1.0],
                positions: grid,
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        });
        let bytes = to_cmo3(&Cmo3Export {
            name: "modes",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let back = from_cmo3(&bytes, "modes").unwrap();
        let m = &back.imported.model;
        assert_eq!(back.imported.part_names, vec![" 10".to_string()], "leading space survives");
        let warp = m.deformers.iter().find(|d| d.id == "Warp").expect("the warp comes back");
        assert_eq!(warp.parent_part, Some(0), "the deformer stays in its part");
        match &warp.kind {
            DeformerKind::Warp(w) => assert!(!w.quad, "isQuadTransform false is read"),
            _ => panic!("not a warp"),
        }
        // a 5.0 project: no 5.3 blend, so the 5.0 target
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        assert!(xml.contains("targetVersionNo\">5000000<"));
        // a 5.3 blend mode moves the target to 5.3
        model.art_meshes[0].blend = Blend { color: ColorBlend::Darken, alpha: AlphaBlend::Over };
        let bytes = to_cmo3(&Cmo3Export {
            name: "modes",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        assert!(xml.contains("targetVersionNo\">5030000<"), "5.3 blend needs the 5.3 target");
        assert!(xml.contains("v=\"VERSION_53\""));
    }

    #[test]
    fn blend_shapes_go_into_a_project() {
        use ayatsuri_format::model::*;
        let doc = crate::layers::Document {
            width: 64,
            height: 48,
            layers: vec![crate::layers::Layer {
                name: "skin".into(),
                groups: Vec::new(),
                x: 8,
                y: 8,
                width: 32,
                height: 24,
                rgba: vec![200u8; 32 * 24 * 4],
                visible: true,
                opacity: 1.0,
                clip_to_below: false,
                blend: crate::layers::Blend::NORMAL,
            }],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        model.parameters.push(Parameter {
            id: "ParamSmile".into(),
            min: -1.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: true,
        });
        let p = (model.parameters.len() - 1) as u32;
        // the mesh is shaped at both ends, its positions only
        let mesh = &mut model.art_meshes[0];
        let moved: Vec<f32> = mesh.positions.iter().map(|v| v + 0.01).collect();
        mesh.blend_shapes.push(BlendShape {
            parameter: p,
            keys: vec![-1.0, 1.0],
            positions: [moved.clone(), moved].concat(),
            ..Default::default()
        });
        let normal = mesh.positions.len() / (mesh.vertex_count as usize * 2);
        let bytes = to_cmo3(&Cmo3Export {
            name: "shapes",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        assert!(xml.contains("v=\"MORPH_TARGET\""), "the parameter is a blend shape one");
        assert_eq!(xml.matches("<KeyFormMorphTarget>").count(), 2, "one per key");
        assert!(xml.contains("keyValue\">-1.0<") && xml.contains("keyValue\">1.0<"));
        // the shape's forms follow the grid's in the mesh's keyforms
        let forms = xml.matches("<CArtMeshForm>").count();
        assert_eq!(forms, normal + 2);
        assert!(xml.contains("targetVersionNo\">5000000<"), "blend shapes need no 5.3 target");
        // and they come back in
        let back = from_cmo3(&bytes, "shapes").unwrap();
        let m = &back.imported.model;
        let p = m.parameters.iter().position(|x| x.id == "ParamSmile").expect("the parameter");
        assert!(m.parameters[p].blend_shape);
        let shape = &m.art_meshes[0].blend_shapes;
        assert_eq!(shape.len(), 1);
        assert_eq!((shape[0].parameter, shape[0].keys.clone()), (p as u32, vec![-1.0, 1.0]));
        let want = &model.art_meshes[0].blend_shapes[0].positions;
        assert_eq!(shape[0].positions.len(), want.len());
        let off =
            shape[0].positions.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 1e-3, "positions survive, off by {off}");
    }

    /// A 5.3 blend mode makes the project target 5.3, which Cubism 5.2
    /// opens as SDK 3.0; written for 5.2 it keeps the 5.0 target instead.
    /// One layer with its place in the art written into its colour (red
    /// across, green down), as an imported model.
    fn gradient_model() -> crate::layers::Imported {
        let (w, h) = (32u32, 24u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend([(x * 8) as u8, (y * 10) as u8, 0, 255]);
            }
        }
        let doc = crate::layers::Document {
            width: 96,
            height: 64,
            layers: vec![crate::layers::Layer {
                name: "skin".into(),
                groups: Vec::new(),
                x: 16,
                y: 16,
                width: w,
                height: h,
                rgba,
                visible: true,
                opacity: 1.0,
                clip_to_below: false,
                blend: crate::layers::Blend::NORMAL,
            }],
            folders: Vec::new(),
        };
        crate::layers::build_atlas(&doc).unwrap()
    }

    /// Cubism reads a mesh's art through its base points. With a default
    /// pose that bends the mesh, points taken from that pose read the
    /// wrong pixels and the art slides inside the mesh; every corner has
    /// to keep the pixel it had.
    #[test]
    fn a_bent_default_pose_keeps_the_art_under_its_points() {
        let imported = gradient_model();
        let mut model = imported.model;
        // one point pulled far out: no affine of the art gives this shape
        let (lo, hi) = model.art_meshes[0]
            .positions
            .iter()
            .step_by(2)
            .fold((f32::MAX, f32::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        model.art_meshes[0].positions[0] += hi - lo;
        let bytes = to_cmo3(&Cmo3Export {
            name: "bent",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let back = from_cmo3(&bytes, "bent").unwrap();
        let page = |textures: &[Vec<u8>], at: u32| {
            image::load_from_memory(&textures[at as usize]).unwrap().to_rgba8()
        };
        let (old, new) = (&model.art_meshes[0], &back.imported.model.art_meshes[0]);
        assert_eq!((old.vertex_count, &old.indices), (new.vertex_count, &new.indices));
        let (old_tex, new_tex) =
            (page(&imported.textures, old.texture), page(&back.imported.textures, new.texture));
        let texel = |tex: &image::RgbaImage, uvs: &[f32], tri: &[u16; 3], corner: usize| {
            // a little inside the triangle from one corner
            let (mut u, mut v) = (0.0, 0.0);
            for (k, &i) in tri.iter().enumerate() {
                let wgt = if k == corner { 0.8 } else { 0.1 };
                u += uvs[i as usize * 2] * wgt;
                v += uvs[i as usize * 2 + 1] * wgt;
            }
            let x = ((u * tex.width() as f32) as u32).min(tex.width() - 1);
            let y = ((v * tex.height() as f32) as u32).min(tex.height() - 1);
            tex.get_pixel(x, y).0
        };
        let mut seen = 0;
        for tri in old.indices.as_chunks::<3>().0 {
            for corner in 0..3 {
                let (a, b) = (
                    texel(&old_tex, &old.uvs, tri, corner),
                    texel(&new_tex, &new.uvs, tri, corner),
                );
                if a[3] < 255 {
                    continue;
                }
                seen += 1;
                let off = (0..2).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
                assert!(off <= 16 && b[3] > 200, "art slid under a point: {a:?} became {b:?}");
            }
        }
        assert!(seen > 0, "some of the mesh is on its art");
    }

    /// A blend shape's weight limits are Cubism's blend weight
    /// constraints: one record per graph point, out and back in.
    #[test]
    fn blend_shape_weight_limits_go_into_a_project() {
        use ayatsuri_format::model::*;
        let imported = gradient_model();
        let mut model = imported.model;
        for (id, blend_shape) in [("ParamSmile", true), ("ParamTired", false)] {
            model.parameters.push(Parameter {
                id: id.into(),
                min: -1.0,
                max: 1.0,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape,
            });
        }
        let p = (model.parameters.len() - 2) as u32;
        let mesh = &mut model.art_meshes[0];
        let per = mesh.vertex_count as usize * 2;
        let moved: Vec<f32> = mesh.positions[..per].iter().map(|v| v + 0.01).collect();
        mesh.blend_shapes.push(BlendShape {
            parameter: p,
            keys: vec![1.0],
            positions: moved,
            limits: vec![WeightLimit {
                parameter: p + 1,
                keys: vec![-1.0, 0.0, 1.0],
                weights: vec![0.0, 1.0, 0.25],
            }],
            ..Default::default()
        });
        let bytes = to_cmo3(&Cmo3Export {
            name: "limits",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        assert_eq!(xml.matches("<MorphTargetBlendWeightConstraint>").count(), 3);
        // Cubism Editor resolves a tag by its import line: a class written
        // without one is not loaded (the limits came in empty)
        let mut tags: Vec<&str> = xml
            .split('<')
            .filter_map(|t| t.split([' ', '>', '/']).next())
            .filter(|t| t.starts_with(|c: char| c.is_ascii_uppercase()))
            .collect();
        tags.sort_unstable();
        tags.dedup();
        for tag in tags {
            if let Some(class) = ::cmo3::pi_tables::fqcn_for_tag(tag) {
                assert!(xml.contains(&format!("<?import {class}?>")), "{tag} has an import line");
            }
        }
        let back = from_cmo3(&bytes, "limits").unwrap();
        let m = &back.imported.model;
        let by = m.parameters.iter().position(|x| x.id == "ParamTired").expect("the parameter");
        let limits = &m.art_meshes[0].blend_shapes[0].limits;
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].parameter as usize, by);
        assert_eq!(limits[0].keys, vec![-1.0, 0.0, 1.0]);
        assert_eq!(limits[0].weights, vec![0.0, 1.0, 0.25]);
    }

    /// The gradient mesh keyed at -30, 0 and 30 on a parameter (sliding
    /// sideways, lifted at the ends), with an ellipse curve through them.
    fn curved_model() -> crate::layers::Imported {
        use ayatsuri_format::model::*;
        let mut imported = gradient_model();
        let model = &mut imported.model;
        model.parameters.push(Parameter {
            id: "ParamSway".into(),
            min: -30.0,
            max: 30.0,
            default: 0.0,
            repeat: false,
            decimals: 1,
            blend_shape: false,
        });
        let p = (model.parameters.len() - 1) as u32;
        let mesh = &mut model.art_meshes[0];
        let per = mesh.vertex_count as usize * 2;
        let rest = mesh.positions[..per].to_vec();
        let moved = |dx: f32| -> Vec<f32> {
            rest.chunks(2).flat_map(|q| [q[0] + dx, q[1] + 0.02]).collect()
        };
        mesh.positions = [moved(-0.05), rest.clone(), moved(0.05)].concat();
        mesh.opacities = vec![1.0; 3];
        mesh.draw_orders = vec![500.0; 3];
        mesh.binding = Binding {
            axes: vec![BindingAxis { parameter: p, keys: vec![-30.0, 0.0, 30.0] }],
            curves: vec![AxisCurve {
                parameter: p,
                kind: CurveKind::Ellipse { points: 5, scale: 1.0 },
            }],
        };
        imported
    }

    fn written(imported: &crate::layers::Imported) -> (Vec<u8>, String) {
        let bytes = to_cmo3(&Cmo3Export {
            name: "curve",
            model: &imported.model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        (bytes, xml)
    }

    #[test]
    fn extended_interpolation_goes_into_a_project_as_cubism_stores_it() {
        use ayatsuri_format::model::*;
        let imported = curved_model();
        let (bytes, xml) = written(&imported);
        // the mesh keeps its three keys; the ten along the curve sit in the
        // extension, on a grid of thirteen
        assert_eq!(xml.matches("<CExtendedInterpolationExtension>").count(), 1);
        assert_eq!(xml.matches(r#"v="ELLIPSE""#).count(), 2);
        assert_eq!(xml.matches(r#"<i xs.n="insertPointCount">5</i>"#).count(), 2);
        assert!(xml.contains(r#"<carray_list xs.n="normalExtendedKeyforms" count="10">"#));
        assert_eq!(xml.matches("<CArtMeshForm>").count(), 13);
        for class in [
            "interpolator.extendedInterpolation.CExtendedInterpolationExtension",
            "morphTarget.extendedInterpolation.ExtendedKeyFormMorphTargetSet",
        ] {
            assert!(xml.contains(&format!("<?import com.live2d.cubism.doc.model.{class}?>")));
        }
        // and it comes back as the curve, not as thirteen keys
        let back = from_cmo3(&bytes, "curve").unwrap();
        let m = &back.imported.model.art_meshes[0];
        assert_eq!(m.binding.axes[0].keys, vec![-30.0, 0.0, 30.0]);
        assert_eq!(m.binding.curves.len(), 1);
        assert_eq!(m.binding.curves[0].kind, CurveKind::Ellipse { points: 5, scale: 1.0 });
        // drawn the same between the keys
        let (mut a, mut b) = (
            ayatsuri_core::Puppet::new(imported.model.clone()),
            ayatsuri_core::Puppet::new(back.imported.model.clone()),
        );
        let p = imported.model.parameters.len() - 1;
        let q = back.imported.model.parameters.iter().position(|x| x.id == "ParamSway").unwrap();
        for v in [-22.0, -7.5, 11.0, 29.0] {
            a.set_value(p, v);
            b.set_value(q, v);
            a.update();
            b.update();
            let (x, y) = (a.mesh_drawn_positions(0).unwrap(), b.mesh_drawn_positions(0).unwrap());
            for (u, w) in x.iter().zip(y) {
                assert!((u - w).abs() < 1e-4, "at {v}: {u} vs {w}");
            }
        }
    }

    #[test]
    fn a_curve_cubism_has_no_known_layout_for_goes_out_as_plain_keys() {
        use ayatsuri_format::model::*;
        let mut imported = curved_model();
        let model = &mut imported.model;
        model.parameters.push(Parameter {
            id: "ParamOther".into(),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: false,
        });
        // a second parameter on the mesh: the keyforms tile along it
        let p = (model.parameters.len() - 1) as u32;
        let mesh = &mut model.art_meshes[0];
        mesh.binding.axes.push(BindingAxis { parameter: p, keys: vec![0.0, 1.0] });
        mesh.positions = [mesh.positions.clone(), mesh.positions.clone()].concat();
        mesh.opacities = vec![1.0; 6];
        mesh.draw_orders = vec![500.0; 6];
        let (bytes, xml) = written(&imported);
        assert!(!xml.contains("<CExtendedInterpolationExtension>"));
        assert!(!xml.contains(r#"v="ELLIPSE""#));
        let back = from_cmo3(&bytes, "curve").unwrap();
        let m = &back.imported.model.art_meshes[0];
        assert!(m.binding.curves.is_empty());
        assert_eq!(m.binding.axes[0].keys.len(), 13);
    }

    #[test]
    fn a_project_for_cubism_5_2_keeps_the_5_0_target() {
        use crate::layers::{AlphaBlend, Blend, ColorBlend};
        let doc = crate::layers::Document {
            width: 64,
            height: 48,
            layers: vec![crate::layers::Layer {
                name: "glow".into(),
                groups: Vec::new(),
                x: 8,
                y: 8,
                width: 32,
                height: 24,
                rgba: vec![200u8; 32 * 24 * 4],
                visible: true,
                opacity: 1.0,
                clip_to_below: false,
                blend: crate::layers::Blend::NORMAL,
            }],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        model.art_meshes[0].blend = Blend { color: ColorBlend::Screen, alpha: AlphaBlend::Over };
        let export = Cmo3Export {
            name: "glow",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        };
        let xml = |e| {
            let bytes = to_cmo3_for(&export, e).unwrap();
            String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
                .into_owned()
        };
        assert!(xml(Cmo3Editor::Latest).contains("targetVersionNo\">5030000<"));
        let old = xml(Cmo3Editor::V52);
        assert!(old.contains("targetVersionNo\">5000000<"));
        assert!(old.contains("VERSION_50") && !old.contains("VERSION_53"));
        // and 5.2.0's file version, so an early 5.2 does not warn of a newer file
        assert!(old.contains("fileFormatVersion=\"502000003\""));
        assert!(xml(Cmo3Editor::Latest).contains("fileFormatVersion=\"502030002\""));
    }

    /// Cubism Editor refuses IDs with spaces, symbols or non-ASCII letters
    /// and renames them on load, and two of its renames can clash; the
    /// project gets IDs it takes, unique, with the old ones as names.
    #[test]
    fn ids_cubism_refuses_are_renamed_once_and_uniquely() {
        use ayatsuri_format::model::*;
        let doc = crate::layers::Document {
            width: 64,
            height: 48,
            layers: vec![crate::layers::Layer {
                name: "skin".into(),
                groups: Vec::new(),
                x: 8,
                y: 8,
                width: 32,
                height: 24,
                rgba: vec![200u8; 32 * 24 * 4],
                visible: true,
                opacity: 1.0,
                clip_to_below: false,
                blend: crate::layers::Blend::NORMAL,
            }],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        for id in ["R_Eye_60°", "X1 Hair", "X1_Hair", "Glasses_On\\Off"] {
            model.parameters.push(Parameter {
                id: id.into(),
                min: -1.0,
                max: 1.0,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape: false,
            });
        }
        let bytes = to_cmo3(&Cmo3Export {
            name: "ids",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let xml = String::from_utf8_lossy(&caff::Caff::open(&bytes).unwrap().main_xml().unwrap())
            .into_owned();
        let ids: Vec<&str> = xml
            .split("<CParameterId ")
            .skip(1)
            .filter_map(|s| s.split("idstr=\"").nth(1)?.split('"').next())
            .collect();
        for want in ["R_Eye_60_", "X1_Hair", "X1_Hair_2", "Glasses_On_Off"] {
            assert!(ids.contains(&want), "{want} in {ids:?}");
        }
        let mut uniq = ids.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), ids.len(), "IDs are unique: {ids:?}");
        assert!(xml.contains(">X1 Hair<") || xml.contains("\"X1 Hair\""), "the old ID is the name");
    }

    #[test]
    fn bones_go_into_a_project_baked() {
        use ayatsuri_format::model::*;
        let layer = |name: &str, x, y, rgba: [u8; 4]| crate::layers::Layer {
            name: name.into(),
            groups: vec!["Body".into()],
            x,
            y,
            width: 20,
            height: 20,
            rgba: rgba.repeat(400),
            visible: true,
            opacity: 1.0,
            clip_to_below: false,
            blend: crate::layers::Blend::NORMAL,
        };
        let doc = crate::layers::Document {
            width: 128,
            height: 96,
            layers: vec![
                layer("red", 10, 20, [220, 30, 30, 255]),
                layer("blue", 60, 50, [30, 30, 220, 255]),
            ],
            folders: Vec::new(),
        };
        let imported = crate::layers::build_atlas(&doc).unwrap();
        let mut model = imported.model;
        for i in 0..2 {
            model.parameters.push(Parameter {
                id: format!("P{i}"),
                min: -1.0,
                max: 1.0,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape: false,
            });
        }
        let bone =
            |id: &str, parent: Option<u32>, param: u32, at: (f32, f32), turn: f32| Deformer {
                id: id.into(),
                parent_part: Some(0),
                parent_deformer: parent,
                visible: true,
                enabled: true,
                binding: Binding {
                    axes: vec![BindingAxis { parameter: param, keys: vec![-1.0, 0.0, 1.0] }],
                    curves: Vec::new(),
                },
                kind: DeformerKind::Bone(BoneData::new(
                    RotationData {
                        base_angle: 0.0,
                        opacities: vec![1.0; 3],
                        angles: vec![-turn, 0.0, turn],
                        origins_x: vec![at.0; 3],
                        origins_y: vec![at.1; 3],
                        scales: vec![1.0; 3],
                        reflect_x: vec![false; 3],
                        reflect_y: vec![false; 3],
                    },
                    0.3,
                )),
                multiply: Vec::new(),
                screen: Vec::new(),
                blend_shapes: Vec::new(),
            };
        let mut sheared = bone("Shear", Some(0), 1, (0.0, 0.3), 40.0);
        if let DeformerKind::Bone(b) = &mut sheared.kind {
            b.shears_x = vec![10.0; 3];
            b.scales_y = vec![0.8; 3];
        }
        model.deformers = vec![bone("Root", None, 0, (0.0, 0.0), 30.0), sheared];
        // red rigidly under the sheared bone, blue weighted across both
        let red = &mut model.art_meshes[0];
        red.parent_deformer = Some(1);
        for p in red.positions.chunks_mut(2) {
            p[1] -= 0.3;
        }
        let blue = &mut model.art_meshes[1];
        let n = blue.vertex_count as usize;
        let pairs: Vec<Vec<(u32, f32)>> = (0..n)
            .map(|v| vec![(0, 1.0 - v as f32 / n as f32), (1, v as f32 / n as f32)])
            .collect();
        blue.skin = Some(Skin::from_pairs(pairs.iter().map(Vec::as_slice)));
        // no physics rig: the project still passes the strict check
        let bytes = to_cmo3(&Cmo3Export {
            name: "bones",
            model: &model,
            textures: &imported.textures,
            param_names: &[],
            part_names: &imported.part_names,
            mesh_names: &imported.mesh_names,
            deformer_names: &[],
            param_groups: &[],
            editing: Default::default(),
        })
        .unwrap();
        let back = from_cmo3(&bytes, "bones").unwrap().imported.model;
        assert!(back.physics.as_ref().is_none_or(|r| r.groups.is_empty()));
        assert!(back.deformers.iter().all(|d| !d.kind.is_bone()));
        let look = |m: &Model, v: [f32; 2]| {
            let mut p = ayatsuri_core::Puppet::new(m.clone());
            for (i, x) in v.into_iter().enumerate() {
                let at = m.parameters.iter().position(|q| q.id == format!("P{i}")).unwrap();
                p.set_value(at, x);
            }
            p.update();
            let mut out = Vec::new();
            for id in ["ArtMesh0", "ArtMesh1"] {
                let at = m.art_meshes.iter().position(|x| x.id == id).unwrap();
                out.extend(p.mesh_drawn_positions(at).unwrap());
            }
            out
        };
        let (mut at, mut between) = (0.0f32, 0.0f32);
        for (set, worst) in
            [(&[-1.0f32, 0.0, 1.0][..], &mut at), (&[-0.7, -0.2, 0.35, 0.8][..], &mut between)]
        {
            for &a in set {
                for &b in set {
                    let (x, y) = (look(&model, [a, b]), look(&back, [a, b]));
                    for (u, v) in x.iter().zip(&y) {
                        *worst = worst.max((u - v).abs());
                    }
                }
            }
        }
        eprintln!("cmo3: worst {at:.2e} at keys, {between:.2e} between");
        assert!(at < 1e-3, "{at}");
        assert!(between < 1e-2, "{between}");
    }

    /// For a look in Cubism Editor: `AYATSURI_CMO3_OUT=/path/out.cmo3 cargo
    /// test -p ayatsuri-import rewrite_for_a_look -- --ignored` writes the
    /// sample project back out through the writer.
    #[test]
    #[ignore]
    fn write_the_sample_project_rewrite_for_a_look() {
        let (Some(bytes), Ok(out)) =
            (corpus("Raiuji Vtuber model2.cmo3"), std::env::var("AYATSURI_CMO3_OUT"))
        else {
            return;
        };
        let first = from_cmo3(&bytes, "raiju").unwrap();
        let written = to_cmo3(&Cmo3Export {
            name: "raiju",
            model: &first.imported.model,
            textures: &first.imported.textures,
            param_names: &first.param_names,
            part_names: &first.imported.part_names,
            mesh_names: &first.imported.mesh_names,
            deformer_names: &[],
            param_groups: &first.param_groups,
            editing: Default::default(),
        })
        .unwrap();
        std::fs::write(out, written).unwrap();
    }

    /// The user's own project, read, written and read again, keeps every
    /// object the first read found.
    /// A project's graph and the names in its archive, for the check.
    fn strict(bytes: &[u8]) -> Vec<String> {
        let caff = caff::Caff::open(bytes).unwrap();
        let doc = xml::Doc::parse(&caff.main_xml().unwrap()).unwrap();
        let names = caff.names();
        check::check(&doc, &check::Schema::builtin(), &names)
    }

    /// schema.txt is learned from the sample project, saved by the Editor:
    /// `cargo test -p ayatsuri-import -- --ignored write_the_schema`.
    #[test]
    #[ignore]
    fn write_the_schema() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let caff = caff::Caff::open(&bytes).unwrap();
        let doc = xml::Doc::parse(&caff.main_xml().unwrap()).unwrap();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cmo3/schema.txt");
        std::fs::write(out, check::Schema::learn(&doc).write()).unwrap();
    }

    /// The Editor's own project passes the check, so its rules are ones the
    /// Editor keeps.
    #[test]
    fn the_sample_project_passes_the_strict_check() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let problems = strict(&bytes);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// The check sees a missing field, a broken reference and a list that
    /// miscounts its items.
    #[test]
    fn the_strict_check_catches_damage() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let caff = caff::Caff::open(&bytes).unwrap();
        let xml = String::from_utf8(caff.main_xml().unwrap()).unwrap();
        let damaged = xml
            .replacen("xs.ref=\"#5\"", "xs.ref=\"#999999\"", 1)
            .replace("<b xs.n=\"culling\">", "<b xs.n=\"cullingX\">")
            .replacen("count=\"", "count=\"9", 1);
        let doc = xml::Doc::parse(damaged.as_bytes()).unwrap();
        let names = caff.names();
        let problems = check::check(&doc, &check::Schema::builtin(), &names).join("\n");
        assert!(problems.contains("is missing its field culling"), "{problems}");
        assert!(problems.contains("refers to #999999, which is not defined"), "{problems}");
        assert!(problems.contains("items and holds"), "{problems}");
    }

    /// The Parts palette comes back as the project had it: folders of one
    /// name stay apart, empty folders stay, and locks, eyes, parameter
    /// descriptions, 2D pads and each glue's folder go out again.
    #[test]
    fn the_palette_and_its_flags_survive_a_rewrite() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let a = from_cmo3(&bytes, "raiju").unwrap();
        let written = to_cmo3(&Cmo3Export {
            name: "raiju",
            model: &a.imported.model,
            textures: &a.imported.textures,
            param_names: &a.param_names,
            part_names: &a.imported.part_names,
            mesh_names: &a.imported.mesh_names,
            deformer_names: &a.deformer_names,
            param_groups: &a.param_groups,
            editing: Cmo3Editing {
                keep: Some(&a.keep),
                hidden_meshes: &a.hidden[0],
                hidden_parts: &a.hidden[1],
                hidden_deformers: &a.hidden[2],
                combined: &a.combined,
            },
        })
        .unwrap();
        let b = from_cmo3(&written, "raiju").unwrap();
        let (m, n) = (&a.imported.model, &b.imported.model);
        // every folder of the project but its root
        let caff = caff::Caff::open(&bytes).unwrap();
        let doc = xml::Doc::parse(&caff.main_xml().unwrap()).unwrap();
        let folders =
            doc.all("CPartSource").iter().filter(|&&e| doc.attr(e, "xs.id").is_some()).count();
        assert_eq!(m.parts.len() + 1, folders, "one part per folder");
        let ids: std::collections::HashSet<&str> = m.parts.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), m.parts.len(), "part IDs are unique");
        assert_eq!(a.imported.part_names, b.imported.part_names);
        assert!(
            m.parts
                .iter()
                .map(|p| (&p.id, p.parent_part))
                .eq(n.parts.iter().map(|p| (&p.id, p.parent_part)))
        );
        assert!(
            m.art_meshes
                .iter()
                .map(|x| x.parent_part)
                .eq(n.art_meshes.iter().map(|x| x.parent_part))
        );
        assert_eq!(a.keep, b.keep);
        assert_eq!(a.hidden, b.hidden);
        assert_eq!(a.combined, b.combined);
        assert_eq!(m.glues.len(), n.glues.len());
    }

    #[test]
    fn an_export_onto_its_source_changes_only_what_changed() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let first = from_cmo3(&bytes, "raiju").unwrap();
        let mut model = first.imported.model.clone();
        let onto = |model: &ayatsuri_format::model::Model| {
            to_cmo3_onto(
                &Cmo3Export {
                    name: "raiju",
                    model,
                    textures: &first.imported.textures,
                    param_names: &first.param_names,
                    part_names: &first.imported.part_names,
                    mesh_names: &first.imported.mesh_names,
                    deformer_names: &first.deformer_names,
                    param_groups: &first.param_groups,
                    editing: Default::default(),
                },
                Cmo3Editor::Latest,
                &bytes,
            )
            .unwrap()
        };
        // untouched: the file itself
        match onto(&model) {
            Patched::Done { bytes: out, changed } => {
                assert_eq!(changed, 0);
                assert!(out == bytes, "an unchanged model is not the source file");
            }
            Patched::Rebuild(why) => panic!("unchanged model: {why}"),
        }
        // one point of one keyform moved: that mesh alone differs
        let at = model.art_meshes.iter().position(|m| !m.positions.is_empty()).unwrap();
        let moved = model.art_meshes[at].positions[0] + 0.01;
        model.art_meshes[at].positions[0] = moved;
        let out = match onto(&model) {
            Patched::Done { bytes, changed } => {
                assert_eq!(changed, 1);
                bytes
            }
            Patched::Rebuild(why) => panic!("moved point: {why}"),
        };
        let second = from_cmo3(&out, "raiju").unwrap();
        for (i, (a, b)) in second
            .imported
            .model
            .art_meshes
            .iter()
            .zip(&first.imported.model.art_meshes)
            .enumerate()
        {
            if i == at {
                assert!((a.positions[0] - moved).abs() < 1e-5, "the moved point came back");
                assert_eq!(a.positions[1..], b.positions[1..]);
            } else {
                assert_eq!(a.positions, b.positions, "{} was not touched", a.id);
            }
        }
        // a mesh redrawn is not a change of values
        model.art_meshes[at].indices.truncate(3);
        assert!(matches!(onto(&model), Patched::Rebuild(_)));
    }

    #[test]
    fn the_sample_project_survives_a_rewrite() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let first = from_cmo3(&bytes, "raiju").unwrap();
        let written = to_cmo3(&Cmo3Export {
            name: "raiju",
            model: &first.imported.model,
            textures: &first.imported.textures,
            param_names: &first.param_names,
            part_names: &first.imported.part_names,
            mesh_names: &first.imported.mesh_names,
            deformer_names: &[],
            param_groups: &first.param_groups,
            editing: Default::default(),
        })
        .unwrap();
        let second = from_cmo3(&written, "raiju").unwrap();
        let (a, b) = (&first.imported.model, &second.imported.model);
        assert_eq!(a.art_meshes.len(), b.art_meshes.len());
        assert_eq!(a.deformers.len(), b.deformers.len());
        assert_eq!(a.parameters.len(), b.parameters.len());
        assert_eq!(first.param_groups, second.param_groups);
        assert_eq!(first.param_names, second.param_names);
        assert_eq!(first.imported.mesh_names, second.imported.mesh_names);
        // glue comes in and goes back out, pair for pair
        assert!(!a.glues.is_empty());
        assert_eq!(a.glues.len(), b.glues.len());
        for (x, y) in a.glues.iter().zip(&b.glues) {
            assert_eq!((x.art_mesh_a, x.art_mesh_b), (y.art_mesh_a, y.art_mesh_b), "{}", x.id);
            assert_eq!(x.indices, y.indices, "{}", x.id);
            assert_eq!(x.weights, y.weights, "{}", x.id);
            assert_eq!(x.intensities, y.intensities, "{}", x.id);
        }
        // blend, double sided and inverted mask: the six Multiply meshes
        // stay Multiply and every mesh keeps both sides
        use ayatsuri_format::model::flags;
        let mesh_flags = |m: &ayatsuri_format::model::Model| {
            m.art_meshes.iter().map(|x| x.flags).collect::<Vec<_>>()
        };
        assert_eq!(mesh_flags(a), mesh_flags(b));
        let multiply = a.art_meshes.iter().filter(|m| m.flags & flags::BLEND_MULTIPLICATIVE != 0);
        assert_eq!(multiply.count(), 6);
        assert!(a.art_meshes.iter().all(|m| m.flags & flags::DOUBLE_SIDED != 0));
        assert_eq!(
            a.physics.as_ref().map(|p| p.groups.len()),
            b.physics.as_ref().map(|p| p.groups.len())
        );
        // every mesh rests where it did: the two models posed at their
        // defaults agree (a mesh's base points say where its art is, not
        // where it rests, so they are no measure of this)
        let rest = |m: &ayatsuri_format::model::Model| {
            let mut p = ayatsuri_core::Puppet::new(m.clone());
            p.update();
            p.drawables()
                .map(|d| (m.art_meshes[d.mesh].id.clone(), d.positions.to_vec()))
                .collect::<std::collections::HashMap<_, _>>()
        };
        let (ra, rb) = (rest(a), rest(b));
        assert_eq!(ra.len(), rb.len());
        for (id, pa) in &ra {
            let pb = rb.get(id).expect("the mesh");
            assert_eq!(pa.len(), pb.len(), "{id}");
            let off = pa.iter().zip(pb).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
            assert!(off < 1e-4, "{id} rests elsewhere, off by {off}");
        }
        for d in &a.deformers {
            let e = b
                .deformers
                .iter()
                .find(|x| x.id == d.id)
                .unwrap_or_else(|| panic!("{} lost", d.id));
            assert_eq!(d.binding.axes.len(), e.binding.axes.len(), "{}", d.id);
            for (x, y) in d.binding.axes.iter().zip(&e.binding.axes) {
                assert_eq!(
                    a.parameters[x.parameter as usize].id,
                    b.parameters[y.parameter as usize].id
                );
                assert_eq!(x.keys, y.keys, "{}", d.id);
            }
            match (&d.kind, &e.kind) {
                (
                    ayatsuri_format::model::DeformerKind::Warp(p),
                    ayatsuri_format::model::DeformerKind::Warp(q),
                ) => {
                    assert_eq!(p.positions.len(), q.positions.len(), "{}", d.id);
                    let worst = p
                        .positions
                        .iter()
                        .zip(&q.positions)
                        .map(|(x, y)| (x - y).abs())
                        .fold(0.0, f32::max);
                    assert!(worst < 1e-2, "{}: warp keyforms drift by {worst}", d.id);
                }
                (
                    ayatsuri_format::model::DeformerKind::Rotation(p),
                    ayatsuri_format::model::DeformerKind::Rotation(q),
                ) => {
                    assert_eq!(p.angles, q.angles, "{}", d.id);
                    assert_eq!(p.scales, q.scales, "{}", d.id);
                }
                _ => panic!("{}: kind changed", d.id),
            }
        }
        for m in &a.art_meshes {
            let n = b
                .art_meshes
                .iter()
                .find(|x| x.id == m.id)
                .unwrap_or_else(|| panic!("{} lost", m.id));
            assert_eq!(m.vertex_count, n.vertex_count, "{}", m.id);
            assert_eq!(m.indices, n.indices, "{}", m.id);
            assert_eq!(m.positions.len(), n.positions.len(), "{}", m.id);
            assert_eq!(m.opacities, n.opacities, "{}", m.id);
            assert_eq!(m.masks.len(), n.masks.len(), "{}", m.id);
            let worst = m
                .positions
                .iter()
                .zip(&n.positions)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0, f32::max);
            assert!(worst < 1e-2, "{}: keyforms drift by {worst}", m.id);
        }
    }

    #[test]
    fn the_sample_project_comes_in_whole() {
        let Some(bytes) = corpus("Raiuji Vtuber model2.cmo3") else { return };
        let out = from_cmo3(&bytes, "raiju").unwrap();
        let m = &out.imported.model;
        assert_eq!((m.art_meshes.len(), m.deformers.len(), m.parameters.len()), (120, 70, 39));
        assert_eq!(m.physics.as_ref().map(|p| p.groups.len()), Some(5));
        assert_eq!(out.param_names.len(), m.parameters.len());
        assert_eq!(out.imported.mesh_names.len(), m.art_meshes.len());
        assert!(
            out.imported.mesh_names.iter().any(|n| n == "Neck base"),
            "names come from the project"
        );
        assert_eq!(out.param_groups.len(), 11);
        assert!(m.art_meshes.iter().any(|a| !a.masks.is_empty()), "clipping comes through");
    }

    /// The model the research pipeline produced on 2026-10-13 and checked
    /// by eye in the editor is the reference: this importer must build the
    /// same deformers, bindings, keyforms and meshes from the same project.
    #[test]
    fn matches_the_checked_reference_model() {
        let (Some(bytes), Some(aom)) = (corpus("Raiuji Vtuber model2.cmo3"), corpus("Raiju.aom"))
        else {
            return;
        };
        let ours = from_cmo3(&bytes, "raiju").unwrap().imported.model;
        let theirs = ayatsuri_format::read(&aom).unwrap().model;
        let parent = |m: &ayatsuri_format::model::Model, x: Option<u32>| {
            x.and_then(|i| m.deformers.get(i as usize)).map(|d| d.id.clone())
        };
        let keys = |b: &ayatsuri_format::model::Binding| {
            b.axes.iter().map(|a| (a.parameter, a.keys.clone())).collect::<Vec<_>>()
        };
        let close = |a: &[f32], b: &[f32]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
        };
        for d in &ours.deformers {
            let t = theirs
                .deformers
                .iter()
                .find(|x| x.id == d.id)
                .unwrap_or_else(|| panic!("{} missing", d.id));
            assert_eq!(
                parent(&ours, d.parent_deformer),
                parent(&theirs, t.parent_deformer),
                "{}",
                d.id
            );
            assert_eq!(keys(&d.binding), keys(&t.binding), "{}", d.id);
            match (&d.kind, &t.kind) {
                (DeformerKind::Warp(a), DeformerKind::Warp(b)) => {
                    assert_eq!((a.rows, a.cols), (b.rows, b.cols), "{}", d.id);
                    assert!(close(&a.positions, &b.positions), "{}", d.id);
                }
                (DeformerKind::Rotation(a), DeformerKind::Rotation(b)) => {
                    assert!(
                        close(&a.angles, &b.angles)
                            && close(&a.origins_x, &b.origins_x)
                            && close(&a.origins_y, &b.origins_y)
                            && close(&a.scales, &b.scales),
                        "{}",
                        d.id
                    );
                }
                _ => panic!("{}: kind differs", d.id),
            }
        }
        for m in &ours.art_meshes {
            let t = theirs
                .art_meshes
                .iter()
                .find(|x| x.id == m.id)
                .unwrap_or_else(|| panic!("{} missing", m.id));
            assert_eq!(
                parent(&ours, m.parent_deformer),
                parent(&theirs, t.parent_deformer),
                "{}",
                m.id
            );
            assert_eq!(keys(&m.binding), keys(&t.binding), "{}", m.id);
            assert!(close(&m.positions, &t.positions), "{}", m.id);
            assert_eq!(m.indices, t.indices, "{}", m.id);
            assert_eq!(m.masks.len(), t.masks.len(), "{}", m.id);
        }
    }

    #[test]
    fn garbage_is_refused_not_crashed() {
        assert!(from_cmo3(b"CAFF\0\0\0\0", "x").is_err());
        let mut junk = b"CAFF".to_vec();
        junk.extend_from_slice(&[0x5a; 200]);
        assert!(from_cmo3(&junk, "x").is_err());
    }
}
