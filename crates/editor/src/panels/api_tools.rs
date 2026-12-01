// The tools an AI agent can call through the Ayatsuri API (`Ayatsuri.ListTools`
// and `Ayatsuri.CallTool`), served to agent bridges such as the separate
// `ayatsuri2d-mcp` project as MCP tools. Each is a name, a
// description and a JSON schema for its arguments, and runs on the editor
// thread inside `api_frame`, so it sees the live session and every edit
// is one undo step like the user's own. Only a client the user has
// allowed reaches them (the same Allow prompt as any API app).

use std::path::PathBuf;

use ayatsuri_core::edit::{Child, NewDeformer, Target};
use serde_json::{Map, Value, json};

use super::{EditorUi, Sel};

/// One tool: its name, what it does, and the schema of its arguments.
struct Tool {
    name: &'static str,
    description: &'static str,
    schema: Value,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "get_model",
            description: "The open project: name, file path, canvas size, how many parameters, parts, meshes, deformers and animations it has, and whether it has unsaved changes.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "list_parameters",
            description: "Every parameter with its index, id, display name, range, default, current value and folder.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "list_parts",
            description: "Every part (layer folder) with its id, name, parent part and visibility.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "list_meshes",
            description: "Every art mesh: id, name, part, parent deformer, vertex count, visibility and the parameters it is keyed on. Filter by part id to keep the list short.",
            schema: obj(
                json!({ "part": { "type": "string", "description": "Only meshes in this part (id or name)" } }),
                &[],
            ),
        },
        Tool {
            name: "list_deformers",
            description: "Every deformer: id, name, kind (warp, rotation or bone), parent deformer, part and the parameters it is keyed on.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "get_keys",
            description: "The key values an object (mesh or deformer, by id or name) has on one parameter.",
            schema: obj(
                json!({ "object": { "type": "string" }, "parameter": { "type": "string", "description": "Parameter id" } }),
                &["object", "parameter"],
            ),
        },
        Tool {
            name: "set_parameter_values",
            description: "Move parameters to values, as if dragging their sliders. Values are clamped to each parameter's range. The pose is not saved into the model; it is what the screenshot shows.",
            schema: obj(
                json!({ "values": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Parameter id to value" } }),
                &["values"],
            ),
        },
        Tool {
            name: "reset_parameters",
            description: "Put every parameter back on its default.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "create_parameter",
            description: "Add a parameter. One undo step.",
            schema: obj(
                json!({
                    "id": { "type": "string", "description": "Unique id, like ParamAngleX" },
                    "name": { "type": "string", "description": "Display name; the id when left out" },
                    "min": { "type": "number" }, "default": { "type": "number" }, "max": { "type": "number" }
                }),
                &["id", "min", "default", "max"],
            ),
        },
        Tool {
            name: "delete_parameter",
            description: "Delete a parameter and every key on it. One undo step.",
            schema: obj(json!({ "parameter": { "type": "string" } }), &["parameter"]),
        },
        Tool {
            name: "add_keys",
            description: "Key an object (mesh or deformer) on a parameter at these values; existing keys are kept, new ones take the shape the object has there now. One undo step.",
            schema: obj(
                json!({
                    "object": { "type": "string" },
                    "parameter": { "type": "string" },
                    "keys": { "type": "array", "items": { "type": "number" }, "description": "Leave out for the parameter's min, default and max" }
                }),
                &["object", "parameter"],
            ),
        },
        Tool {
            name: "create_deformer",
            description: "Make a warp or rotation deformer around objects (meshes or deformers, by id or name). One undo step.",
            schema: obj(
                json!({
                    "kind": { "type": "string", "enum": ["warp", "rotation"] },
                    "objects": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "name": { "type": "string" },
                    "rows": { "type": "integer", "minimum": 1, "description": "Warp only; default 5" },
                    "cols": { "type": "integer", "minimum": 1, "description": "Warp only; default 5" }
                }),
                &["kind", "objects", "name"],
            ),
        },
        Tool {
            name: "set_parent",
            description: "Put an object (mesh or deformer) under a deformer, or at the root with no parent. One undo step.",
            schema: obj(
                json!({ "object": { "type": "string" }, "parent": { "type": ["string", "null"], "description": "Deformer id or name; null for the root" } }),
                &["object"],
            ),
        },
        Tool {
            name: "rename",
            description: "Rename a mesh, deformer, part or parameter (display name). One undo step.",
            schema: obj(
                json!({ "object": { "type": "string" }, "name": { "type": "string" } }),
                &["object", "name"],
            ),
        },
        Tool { name: "undo", description: "Undo the last edit.", schema: obj(json!({}), &[]) },
        Tool {
            name: "redo",
            description: "Redo the last undone edit.",
            schema: obj(json!({}), &[]),
        },
        Tool {
            name: "open_project",
            description: "Open a project or artwork file (.aom, .cmo3, .psd, .kra, .clip, .png) in the editor. Opening runs in the background; call get_model to see when it is in.",
            schema: obj(json!({ "path": { "type": "string" } }), &["path"]),
        },
        Tool {
            name: "save_project",
            description: "Save the project as .aom, to its own path or a new one.",
            schema: obj(
                json!({ "path": { "type": "string", "description": "Leave out to save in place" } }),
                &[],
            ),
        },
        Tool {
            name: "export_moc3",
            description: "Export the model as a moc3 bundle (model3.json, moc3, textures, physics) into a directory.",
            schema: obj(
                json!({
                    "directory": { "type": "string" },
                    "version": { "type": "string", "enum": ["3.0", "3.3", "4.0", "4.2", "5.0", "5.3"], "description": "moc3 version; default 5.0" },
                    "name": { "type": "string", "description": "File name stem; the project name when left out" }
                }),
                &["directory"],
            ),
        },
        Tool {
            name: "screenshot",
            description: "Render the model as it stands now (current parameter values) to a PNG and return the image.",
            schema: obj(
                json!({ "width": { "type": "integer", "minimum": 64, "maximum": 2048, "description": "Pixels wide; default 512" } }),
                &[],
            ),
        },
        Tool {
            name: "get_log",
            description: "The newest lines of the editor's log.",
            schema: obj(
                json!({ "level": { "type": "string", "enum": ["error", "warn", "info", "debug"], "description": "Default info" }, "lines": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Default 50" } }),
                &[],
            ),
        },
        Tool {
            name: "list_animations",
            description: "Every animation scene with its duration, fps and how many curves it has.",
            schema: obj(json!({}), &[]),
        },
    ]
}

/// The tool list in the shape MCP's `tools/list` wants (name, description, inputSchema).
pub(crate) fn catalogue() -> Value {
    Value::Array(
        tools()
            .into_iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "inputSchema": t.schema }))
            .collect(),
    )
}

fn arg_str<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn arg_f32(args: &Map<String, Value>, key: &str) -> Option<f32> {
    args.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite())
}

fn need<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    arg_str(args, key).ok_or_else(|| format!("{key} is required"))
}

fn need_f32(args: &Map<String, Value>, key: &str) -> Result<f32, String> {
    arg_f32(args, key).ok_or_else(|| format!("{key} must be a number"))
}

impl EditorUi {
    /// Run one tool. The error string goes back to the agent as is.
    pub(crate) fn run_tool(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let empty = Map::new();
        let args = args.as_object().unwrap_or(&empty);
        match name {
            "open_project" => {
                let path = PathBuf::from(need(args, "path")?);
                if !path.is_file() {
                    return Err(format!("no file at {}", path.display()));
                }
                self.import(ctx, path.clone());
                return Ok(json!({ "opening": path.display().to_string() }));
            }
            "get_log" => {
                let level = match arg_str(args, "level").unwrap_or("info") {
                    "error" => log::Level::Error,
                    "warn" => log::Level::Warn,
                    "debug" => log::Level::Debug,
                    _ => log::Level::Info,
                };
                let n =
                    args.get("lines").and_then(Value::as_u64).unwrap_or(50).clamp(1, 500) as usize;
                let lines = crate::logging::lines(level);
                let tail: Vec<&String> = lines.iter().rev().take(n).collect();
                return Ok(json!({ "lines": tail.into_iter().rev().collect::<Vec<_>>() }));
            }
            "get_model" => {
                let Some(s) = &self.session else { return Ok(json!({ "open": false })) };
                let m = s.puppet.model();
                let c = &m.canvas;
                return Ok(json!({
                    "open": true,
                    "name": s.name,
                    "path": s.aom_path.as_ref().map(|p| p.display().to_string()),
                    "modified": s.modified,
                    "canvas": { "width": c.width, "height": c.height, "origin_x": c.origin_x, "origin_y": c.origin_y, "pixels_per_unit": c.pixels_per_unit },
                    "counts": {
                        "parameters": m.parameters.len(), "parts": m.parts.len(), "meshes": m.art_meshes.len(),
                        "deformers": m.deformers.len(), "animations": s.animations.len()
                    }
                }));
            }
            "undo" => {
                let s = self.session.as_mut().ok_or("no project is open")?;
                let can = s.can_undo();
                if can {
                    s.undo();
                }
                return Ok(json!({ "undone": can }));
            }
            "redo" => {
                let s = self.session.as_mut().ok_or("no project is open")?;
                let can = s.can_redo();
                if can {
                    s.redo();
                }
                return Ok(json!({ "redone": can }));
            }
            "reset_parameters" => {
                if self.session.is_none() {
                    return Err("no project is open".into());
                }
                self.reset_parameters();
                return Ok(json!({ "reset": true }));
            }
            _ => {}
        }
        self.run_model_tool(name, args)
    }

    /// The tools that need an open project.
    fn run_model_tool(&mut self, name: &str, args: &Map<String, Value>) -> Result<Value, String> {
        let s = self.session.as_mut().ok_or("no project is open")?;
        let model = s.puppet.model();
        let param_of = |key: &str| -> Result<usize, String> {
            let id = need(args, key)?;
            model
                .parameters
                .iter()
                .position(|p| p.id == id)
                .or_else(|| s.param_names.iter().position(|n| n == id))
                .ok_or_else(|| format!("no parameter {id}"))
        };
        let find_mesh = |id: &str| -> Option<usize> {
            model
                .art_meshes
                .iter()
                .position(|m| m.id == id)
                .or_else(|| (0..model.art_meshes.len()).find(|&i| s.mesh_name(i) == id))
        };
        let find_deformer = |id: &str| -> Option<usize> {
            model
                .deformers
                .iter()
                .position(|d| d.id == id)
                .or_else(|| (0..model.deformers.len()).find(|&i| s.deformer_name(i) == id))
        };
        let find_part = |id: &str| -> Option<usize> {
            model
                .parts
                .iter()
                .position(|p| p.id == id)
                .or_else(|| s.part_names.iter().position(|n| n == id))
        };
        // a mesh or deformer by id or name
        let child_of = |id: &str| -> Result<Child, String> {
            find_mesh(id)
                .map(Child::Mesh)
                .or_else(|| find_deformer(id).map(Child::Deformer))
                .ok_or_else(|| format!("no mesh or deformer {id}"))
        };
        let keyed_on = |t: Target| -> Vec<String> {
            let axes = match t {
                Target::ArtMesh(i) => model.art_meshes.get(i).map(|m| &m.binding.axes),
                Target::Deformer(i) => model.deformers.get(i).map(|d| &d.binding.axes),
                Target::Part(_) => None,
            };
            axes.map(|axes| {
                axes.iter()
                    .filter_map(|a| {
                        model.parameters.get(a.parameter as usize).map(|p| p.id.clone())
                    })
                    .collect()
            })
            .unwrap_or_default()
        };
        let deformer_id =
            |d: Option<u32>| d.and_then(|d| model.deformers.get(d as usize)).map(|d| d.id.clone());
        let part_id =
            |p: Option<u32>| p.and_then(|p| model.parts.get(p as usize)).map(|p| p.id.clone());

        match name {
            "list_parameters" => {
                let group_of = |i: usize| s.groups.iter().find(|g| g.params.contains(&i)).map(|g| g.name.clone());
                Ok(Value::Array(
                    model
                        .parameters
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            json!({
                                "index": i, "id": p.id, "name": s.param_names.get(i).cloned().unwrap_or_else(|| p.id.clone()),
                                "min": p.min, "max": p.max, "default": p.default, "value": s.puppet.value(i),
                                "repeat": p.repeat, "blend_shape": p.blend_shape, "group": group_of(i)
                            })
                        })
                        .collect(),
                ))
            }
            "list_parts" => Ok(Value::Array(
                model
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        json!({ "index": i, "id": p.id, "name": s.part_names.get(i).cloned().unwrap_or_else(|| p.id.clone()),
                                "parent_part": part_id(p.parent_part), "visible": p.visible })
                    })
                    .collect(),
            )),
            "list_meshes" => {
                let only = match arg_str(args, "part") {
                    Some(id) => Some(find_part(id).ok_or_else(|| format!("no part {id}"))? as u32),
                    None => None,
                };
                Ok(Value::Array(
                    model
                        .art_meshes
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| only.is_none() || m.parent_part == only)
                        .map(|(i, m)| {
                            json!({ "index": i, "id": m.id, "name": s.mesh_name(i), "part": part_id(m.parent_part),
                                    "parent_deformer": deformer_id(m.parent_deformer), "vertex_count": m.vertex_count,
                                    "visible": m.visible, "art_path": ayatsuri_core::edit::art_path_of(model, i).is_some(),
                                    "keyed_on": keyed_on(Target::ArtMesh(i)) })
                        })
                        .collect(),
                ))
            }
            "list_deformers" => Ok(Value::Array(
                model
                    .deformers
                    .iter()
                    .enumerate()
                    .map(|(i, d)| {
                        let kind = match d.kind {
                            ayatsuri_format::model::DeformerKind::Warp(_) => "warp",
                            ayatsuri_format::model::DeformerKind::Rotation(_) => "rotation",
                            ayatsuri_format::model::DeformerKind::Bone(_) => "bone",
                        };
                        json!({ "index": i, "id": d.id, "name": s.deformer_name(i), "kind": kind,
                                "parent_deformer": deformer_id(d.parent_deformer), "part": part_id(d.parent_part),
                                "visible": d.visible, "keyed_on": keyed_on(Target::Deformer(i)) })
                    })
                    .collect(),
            )),
            "list_animations" => Ok(Value::Array(
                s.animations
                    .iter()
                    .map(|a| json!({ "name": a.name, "fps": a.fps, "duration": a.duration, "looped": a.looped, "curves": a.curves.len() }))
                    .collect(),
            )),
            "get_keys" => {
                let target = match child_of(need(args, "object")?)? {
                    Child::Mesh(i) => Target::ArtMesh(i),
                    Child::Deformer(i) => Target::Deformer(i),
                };
                let p = param_of("parameter")?;
                let keys = ayatsuri_core::keyform::keys_on(model, target, p).unwrap_or_default();
                Ok(json!({ "keys": keys }))
            }
            "set_parameter_values" => {
                let values = args.get("values").and_then(Value::as_object).ok_or("values must be an object")?;
                let mut set = Vec::new();
                let mut missing = Vec::new();
                for (id, v) in values {
                    let Some(pi) = model.parameters.iter().position(|p| &p.id == id) else {
                        missing.push(id.clone());
                        continue;
                    };
                    let Some(v) = v.as_f64().map(|v| v as f32).filter(|v| v.is_finite()) else {
                        missing.push(id.clone());
                        continue;
                    };
                    let (lo, hi) = model.parameters.get(pi).map_or((v, v), |p| (p.min, p.max));
                    set.push((pi, v.clamp(lo.min(hi), hi.max(lo))));
                }
                for &(pi, v) in &set {
                    s.puppet.set_value(pi, v);
                }
                s.dirty = true;
                Ok(json!({ "set": set.len(), "unknown": missing }))
            }
            "create_parameter" => {
                let id = need(args, "id")?.to_string();
                let (min, default, max) =
                    (need_f32(args, "min")?, need_f32(args, "default")?, need_f32(args, "max")?);
                let name = arg_str(args, "name").map(str::to_string);
                let mut made = None;
                let id2 = id.clone();
                if !s.edit(|m| {
                    made = ayatsuri_core::edit::create_parameter(m, id2.clone(), min, default, max);
                    made.is_some()
                }) {
                    return Err(format!("could not create {id}: the id is taken or the range is wrong"));
                }
                let index = made.ok_or("could not create the parameter")?;
                let count = s.puppet.model().parameters.len();
                s.param_names.resize(count, String::new());
                if let Some(slot) = s.param_names.get_mut(index) {
                    *slot = name.unwrap_or_else(|| id.clone());
                }
                Ok(json!({ "index": index, "id": id }))
            }
            "delete_parameter" => {
                let p = param_of("parameter")?;
                let ok = s.edit(|m| ayatsuri_core::edit::delete_parameter(m, p));
                ok.then(|| json!({ "deleted": true })).ok_or_else(|| "nothing deleted".to_string())
            }
            "add_keys" => {
                let target = match child_of(need(args, "object")?)? {
                    Child::Mesh(i) => Target::ArtMesh(i),
                    Child::Deformer(i) => Target::Deformer(i),
                };
                let p = param_of("parameter")?;
                let keys: Vec<f32> = match args.get("keys").and_then(Value::as_array) {
                    Some(a) => a.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).filter(|v| v.is_finite()).collect(),
                    None => model.parameters.get(p).map(|q| vec![q.min, q.default, q.max]).unwrap_or_default(),
                };
                if keys.is_empty() {
                    return Err("keys is empty".into());
                }
                let ok = s.edit(|m| ayatsuri_core::edit::add_keys(m, target, p, &keys));
                let now = ayatsuri_core::keyform::keys_on(s.puppet.model(), target, p).unwrap_or_default();
                Ok(json!({ "changed": ok, "keys": now }))
            }
            "create_deformer" => {
                let kind = need(args, "kind")?;
                let id = need(args, "name")?.to_string();
                let objects = args.get("objects").and_then(Value::as_array).ok_or("objects must be an array")?;
                if objects.is_empty() {
                    return Err("objects is empty: name at least one mesh or deformer".into());
                }
                let mut children = Vec::with_capacity(objects.len());
                for o in objects {
                    children.push(child_of(o.as_str().ok_or("objects must be strings")?)?);
                }
                let kind = match kind {
                    "warp" => NewDeformer::Warp {
                        rows: args.get("rows").and_then(Value::as_u64).unwrap_or(5).clamp(1, 64) as u32,
                        cols: args.get("cols").and_then(Value::as_u64).unwrap_or(5).clamp(1, 64) as u32,
                    },
                    "rotation" => NewDeformer::Rotation { origin: None },
                    other => return Err(format!("kind must be warp or rotation, not {other}")),
                };
                let mut made = None;
                let id2 = id.clone();
                s.edit(|m| {
                    made = ayatsuri_core::edit::create_deformer(m, kind, &children, None, (0.0, 0.0, 0.0, 0.0), None, id2.clone());
                    made.is_some()
                });
                let index = made.ok_or("could not create the deformer: the objects must share a parent and the name must be free")?;
                self.selected = Some(Sel::Deformer(index));
                Ok(json!({ "index": index, "id": id }))
            }
            "set_parent" => {
                let child = child_of(need(args, "object")?)?;
                let parent = match args.get("parent") {
                    None | Some(Value::Null) => None,
                    Some(v) => {
                        let id = v.as_str().ok_or("parent must be a deformer id or null")?;
                        Some(find_deformer(id).ok_or_else(|| format!("no deformer {id}"))?)
                    }
                };
                let ok = s.edit(|m| ayatsuri_core::edit::set_parent(m, child, parent).is_some());
                ok.then(|| json!({ "parented": true })).ok_or_else(|| "could not change the parent (a cycle, or no change)".to_string())
            }
            "rename" => {
                let id = need(args, "object")?;
                let new = need(args, "name")?.to_string();
                if let Some(i) = find_mesh(id) {
                    s.edit(|m| ayatsuri_core::edit::rename_art_mesh(m, i, &new));
                } else if let Some(i) = find_deformer(id) {
                    s.edit(|m| ayatsuri_core::edit::rename_deformer(m, i, &new));
                } else if let Some(i) = find_part(id) {
                    s.edit(|m| ayatsuri_core::edit::rename_part(m, i, &new));
                } else if let Some(i) = model.parameters.iter().position(|p| p.id == id) {
                    let count = model.parameters.len();
                    s.param_names.resize(count, String::new());
                    if let Some(slot) = s.param_names.get_mut(i) {
                        *slot = new.clone();
                        s.modified = true;
                    }
                } else {
                    return Err(format!("nothing called {id}"));
                }
                Ok(json!({ "renamed": new }))
            }
            "save_project" => {
                let path = match arg_str(args, "path") {
                    Some(p) => PathBuf::from(p),
                    None => s.aom_path.clone().ok_or("the project has no path yet; give one")?,
                };
                s.save_aom(&path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "export_moc3" => {
                let dir = PathBuf::from(need(args, "directory")?);
                let version = match arg_str(args, "version").unwrap_or("5.0") {
                    "3.0" => ayatsuri_import::ExportVersion::V3_00,
                    "3.3" => ayatsuri_import::ExportVersion::V3_03,
                    "4.0" => ayatsuri_import::ExportVersion::V4_00,
                    "4.2" => ayatsuri_import::ExportVersion::V4_02,
                    "5.3" => ayatsuri_import::ExportVersion::V5_03,
                    _ => ayatsuri_import::ExportVersion::V5_00,
                };
                let opt = crate::export::Options {
                    name: arg_str(args, "name").map(str::to_string).unwrap_or_else(|| s.name.clone()),
                    version,
                    physics: true,
                    motions: true,
                    expressions: true,
                    texture_size: None,
                };
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let files = crate::export::prepare(s, &dir, &opt)?.run()?;
                Ok(json!({ "files": files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>() }))
            }
            "screenshot" => {
                let width = args.get("width").and_then(Value::as_u64).unwrap_or(512).clamp(64, 2048) as usize;
                let (w, h, rgba) = crate::thumb::render(&s.puppet, &s.preview_tex, width);
                let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("render buffer size mismatch")?;
                let mut png = std::io::Cursor::new(Vec::new());
                img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
                use base64::Engine as _;
                let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
                Ok(json!({ "image_png": data, "width": w, "height": h }))
            }
            other => Err(format!("unknown tool {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An editor holding a blank model with two parameters and no art.
    fn editor() -> EditorUi {
        let mut model = ayatsuri_format::model::Model::new();
        model.canvas.width = 100.0;
        model.canvas.height = 80.0;
        for id in ["ParamAngleX", "ParamAngleY"] {
            model.parameters.push(ayatsuri_format::model::Parameter {
                id: id.into(),
                min: -30.0,
                max: 30.0,
                default: 0.0,
                repeat: false,
                decimals: 1,
                blend_shape: false,
            });
        }
        let ctx = egui::Context::default();
        let s = crate::session::Session::create(&ctx, "t".into(), String::new(), model).unwrap();
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        ed
    }

    #[test]
    fn reading_posing_and_editing_through_the_tools() {
        let mut ed = editor();
        let ctx = egui::Context::default();
        let mut run = |name: &str, args: Value| ed.run_tool(&ctx, name, &args);
        let m = run("get_model", json!({})).unwrap();
        assert_eq!(m["open"], true);
        assert_eq!(m["counts"]["parameters"], 2);
        let ps = run("list_parameters", json!({})).unwrap();
        assert_eq!(ps[1]["id"], "ParamAngleY");
        // pose: clamped to the range, unknown ids reported
        let r = run("set_parameter_values", json!({ "values": { "ParamAngleX": 99, "Nope": 1 } }))
            .unwrap();
        assert_eq!(r["set"], 1);
        assert_eq!(r["unknown"][0], "Nope");
        let ps = run("list_parameters", json!({})).unwrap();
        assert_eq!(ps[0]["value"], 30.0);
        run("reset_parameters", json!({})).unwrap();
        let ps = run("list_parameters", json!({})).unwrap();
        assert_eq!(ps[0]["value"], 0.0);
        // an edit, then undo
        let c = run(
            "create_parameter",
            json!({ "id": "ParamMouth", "name": "Mouth", "min": 0, "default": 0, "max": 1 }),
        )
        .unwrap();
        assert_eq!(c["index"], 2);
        assert!(
            run(
                "create_parameter",
                json!({ "id": "ParamMouth", "min": 0, "default": 0, "max": 1 })
            )
            .is_err()
        );
        let ps = run("list_parameters", json!({})).unwrap();
        assert_eq!(ps[2]["name"], "Mouth");
        assert_eq!(run("undo", json!({})).unwrap()["undone"], true);
        assert_eq!(run("get_model", json!({})).unwrap()["counts"]["parameters"], 2);
        // bad arguments are errors, not panics
        assert!(
            run("add_keys", json!({ "object": "nothing", "parameter": "ParamAngleX" })).is_err()
        );
        assert!(
            run("create_deformer", json!({ "kind": "warp", "objects": [], "name": "W" })).is_err()
        );
        assert!(run("open_project", json!({ "path": "/nowhere/x.aom" })).is_err());
        assert!(run("no_such_tool", json!({})).is_err());
        // a screenshot of an empty canvas is still a PNG
        let shot = run("screenshot", json!({ "width": 64 })).unwrap();
        assert_eq!(shot["width"], 64);
        assert!(shot["image_png"].as_str().unwrap().starts_with("iVBORw0KGgo"));
        let log = run("get_log", json!({ "lines": 3 })).unwrap();
        assert!(log["lines"].as_array().unwrap().len() <= 3);
    }

    #[test]
    fn without_a_project_only_the_global_tools_answer() {
        let mut ed = EditorUi::new();
        let ctx = egui::Context::default();
        assert_eq!(ed.run_tool(&ctx, "get_model", &json!({})).unwrap()["open"], false);
        assert!(ed.run_tool(&ctx, "list_parameters", &json!({})).is_err());
        assert!(ed.run_tool(&ctx, "undo", &json!({})).is_err());
    }

    #[test]
    fn every_tool_has_a_name_a_description_and_an_object_schema() {
        let list = catalogue();
        let tools = list.as_array().expect("array");
        assert!(tools.len() >= 20);
        let mut names = std::collections::HashSet::new();
        for t in tools {
            let name = t["name"].as_str().expect("name");
            assert!(names.insert(name.to_string()), "duplicate tool {name}");
            assert!(!t["description"].as_str().expect("description").is_empty());
            assert_eq!(t["inputSchema"]["type"], "object");
        }
    }
}
