use crate::{
    export, render,
    scene::{Material, Scene, Shape},
};
use eframe::egui::Context;
use glam::Vec3;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    thread,
    time::Duration,
};

pub const ADDRESS: &str = "127.0.0.1:8765";

pub fn start(scene: Arc<Mutex<Scene>>, allowed: Arc<AtomicBool>, ctx: Context) -> std::io::Result<()> {
    let listener = TcpListener::bind(ADDRESS)?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if serve(stream, &scene, allowed.load(Ordering::Relaxed)).is_ok() {
                ctx.request_repaint();
            }
        }
    });
    Ok(())
}

fn serve(stream: TcpStream, scene: &Mutex<Scene>, allowed: bool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let (mut length, mut from_browser) = (0usize, false);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
            from_browser |= name.eq_ignore_ascii_case("origin");
        }
    }
    let (status, body) = if !allowed || from_browser {
        ("403 Forbidden", String::new())
    } else if !request.starts_with("POST /mcp ") {
        ("405 Method Not Allowed", String::new())
    } else if length > 8_000_000 {
        ("413 Content Too Large", String::new())
    } else {
        let mut data = vec![0; length];
        reader.read_exact(&mut data)?;
        match serde_json::from_slice::<Value>(&data) {
            Ok(message) if message.get("id").is_some() => ("200 OK", reply(&message, scene).to_string()),
            Ok(_) => ("202 Accepted", String::new()),
            Err(_) => ("400 Bad Request", String::new()),
        }
    };
    write!(
        reader.get_mut(),
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn tool_list() -> Value {
    serde_json::from_str(include_str!("tools.json")).unwrap_or_else(|_| json!({ "tools": [] }))
}

fn reply(message: &Value, scene: &Mutex<Scene>) -> Value {
    let id = &message["id"];
    let params = &message["params"];
    let result = match message["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-11-25"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "Aether", "version": "0.4.0" }
        }),
        Some("ping") => json!({}),
        Some("tools/list") => tool_list(),
        Some("tools/call") => {
            let mut scene = scene.lock().unwrap_or_else(|e| e.into_inner());
            match call(&mut scene, params["name"].as_str().unwrap_or(""), &params["arguments"]) {
                Ok(blocks) => json!({ "content": blocks, "isError": false }),
                Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
            }
        }
        _ => return json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn text(value: impl Into<String>) -> Vec<Value> {
    vec![json!({ "type": "text", "text": value.into() })]
}

pub fn call(scene: &mut Scene, name: &str, args: &Value) -> Result<Vec<Value>, String> {
    if name == "screenshot" {
        return screenshot(scene, args);
    }
    run(scene, name, args).map(text)
}

fn screenshot(scene: &mut Scene, args: &Value) -> Result<Vec<Value>, String> {
    let width = args["width"].as_u64().unwrap_or(960).clamp(160, 1920) as usize;
    let height = args["height"].as_u64().unwrap_or(540).clamp(160, 1080) as usize;
    let options = render::Options {
        wire: args["wire"].as_bool().unwrap_or(false),
        grid: args["grid"].as_bool().unwrap_or(true),
        highlight: if args["highlight"].as_bool().unwrap_or(false) { scene.selected } else { None },
        supersample: if width * height <= 700_000 { 2 } else { 1 },
        settled: true,
    };
    let output = render::render(scene, width, height, &options);
    let png = render::encode_png(&output)?;
    let caption = format!("Viewport {width}x{height}, {} triangles, {} objects", output.triangles, scene.objects.len());
    Ok(vec![
        json!({ "type": "image", "data": export::b64_encode(&png), "mimeType": "image/png" }),
        json!({ "type": "text", "text": caption }),
    ])
}

fn vec3(value: &Value) -> Option<Vec3> {
    let array = value.as_array()?;
    if array.len() < 3 {
        return None;
    }
    Some(Vec3::new(array[0].as_f64()? as f32, array[1].as_f64()? as f32, array[2].as_f64()? as f32))
}

fn color_of(value: &Value) -> Option<[u8; 3]> {
    if let Some(text) = value.as_str() {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        return Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
    }
    let array = value.as_array()?;
    if array.len() < 3 {
        return None;
    }
    let channel = |i: usize| array[i].as_f64().map(|v| v.round().clamp(0.0, 255.0) as u8);
    Some([channel(0)?, channel(1)?, channel(2)?])
}

fn find(scene: &Scene, value: &Value) -> Result<u32, String> {
    if let Some(n) = value.as_u64() {
        let id = n as u32;
        return scene.get(id).map(|_| id).ok_or_else(|| format!("No object with id {n}"));
    }
    if let Some(name) = value.as_str() {
        return scene.find(name).ok_or_else(|| format!("No object named '{name}'. Call get_scene to see names"));
    }
    Err("Expected an object id or name".into())
}

fn target(scene: &Scene, args: &Value) -> Result<u32, String> {
    let value = args.get("target").or_else(|| args.get("id")).ok_or("Missing target (object id or name)")?;
    find(scene, value)
}

fn unlocked(scene: &Scene, id: u32) -> Result<(), String> {
    if scene.get(id).is_some_and(|o| o.locked) {
        Err(format!("Object {id} is locked. Unlock it with lock_object first"))
    } else {
        Ok(())
    }
}

fn apply_material(material: &mut Material, args: &Value) -> Result<(), String> {
    let source = args.get("material").filter(|m| m.is_object()).unwrap_or(args);
    if let Some(v) = source["roughness"].as_f64() {
        material.roughness = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = source["metallic"].as_f64() {
        material.metallic = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = source["emissive"].as_f64() {
        material.emissive = (v as f32).clamp(0.0, 10.0);
    }
    if let Some(v) = source["opacity"].as_f64() {
        material.opacity = (v as f32).clamp(0.02, 1.0);
    }
    if let Some(v) = source["texture_scale"].as_f64() {
        material.texture_scale = (v as f32).clamp(0.05, 100.0);
    }
    if let Some(color) = source.get("texture_color").and_then(color_of) {
        material.texture_color = color;
    }
    match source.get("texture") {
        Some(Value::Null) => material.texture = None,
        Some(Value::String(name)) if name == "none" => material.texture = None,
        Some(Value::String(name)) => {
            if render::TEXTURES.contains(&name.as_str()) {
                material.texture = Some(name.clone());
            } else {
                return Err(format!("Unknown texture '{name}'. Use one of: {}", render::TEXTURES.join(", ")));
            }
        }
        _ => {}
    }
    Ok(())
}

fn edit(scene: &mut Scene, id: u32, args: &Value, creating: bool) -> Result<(), String> {
    if let Some(name) = args["name"].as_str() {
        scene.rename(id, name)?;
    }
    if let Some(parent) = args.get("parent") {
        match parent {
            Value::Null => scene.set_parent(id, None)?,
            other => {
                let parent_id = find(scene, other)?;
                scene.set_parent(id, Some(parent_id))?;
            }
        }
    }
    let object = scene.get_mut(id).ok_or("No such object")?;
    if let Some(v) = args.get("position").and_then(vec3) {
        object.position = v;
    }
    if let Some(v) = args.get("rotation").and_then(vec3) {
        object.rotation = v;
    }
    if let Some(v) = args.get("scale").and_then(vec3) {
        object.scale = v.max(Vec3::splat(0.001));
    }
    if let Some(color) = args.get("color").and_then(color_of) {
        object.color = color;
    }
    if let Some(v) = args["visible"].as_bool() {
        object.visible = v;
    }
    if let Some(v) = args["locked"].as_bool() {
        object.locked = v;
    }
    if let Some(v) = args["intensity"].as_f64() {
        object.intensity = (v as f32).clamp(0.0, 20.0);
    }
    if let Some(v) = args["range"].as_f64() {
        object.range = (v as f32).clamp(0.5, 100.0);
    }
    apply_material(&mut object.material, args)?;
    if !creating {
        object.shown.slow = 0.7;
    }
    Ok(())
}

fn describe(scene: &Scene, full: bool) -> String {
    let objects: Vec<Value> = scene
        .objects
        .iter()
        .map(|o| {
            let bounds = scene
                .bounds(o.id)
                .map(|(min, max)| json!({ "min": min.to_array(), "max": max.to_array(), "size": (max - min).to_array() }));
            let mut entry = json!({
                "id": o.id,
                "name": o.name,
                "shape": o.shape,
                "parent": o.parent,
                "parent_name": o.parent.and_then(|p| scene.get(p)).map(|p| p.name.clone()),
                "children": scene.children(o.id),
                "bounds": bounds
            });
            if full {
                entry["position"] = json!(o.position.to_array());
                entry["rotation"] = json!(o.rotation.to_array());
                entry["scale"] = json!(o.scale.to_array());
                entry["color"] = json!(o.color);
                entry["visible"] = json!(o.visible);
                entry["locked"] = json!(o.locked);
                entry["material"] = json!(o.material);
                if o.shape == Shape::Light {
                    entry["intensity"] = json!(o.intensity);
                    entry["range"] = json!(o.range);
                }
            }
            entry
        })
        .collect();
    if !full {
        return serde_json::to_string(&objects).unwrap_or_default();
    }
    let camera = &scene.camera;
    serde_json::to_string(&json!({
        "objects": objects,
        "selected": scene.selected,
        "camera": {
            "position": camera.position().to_array(),
            "target": camera.target.to_array(),
            "distance": camera.distance,
            "fov": camera.fov,
            "ortho": camera.ortho
        },
        "environment": scene.environment
    }))
    .unwrap_or_default()
}

fn add_object(scene: &mut Scene, args: &Value) -> Result<String, String> {
    let shape = args["shape"]
        .as_str()
        .and_then(Shape::parse)
        .ok_or("Unknown shape. Use cube, sphere, cylinder, cone, plane, torus, capsule, pyramid, wedge, ramp, stairs, ring, hemisphere or group")?;
    let id = scene.add(shape);
    if let Err(error) = edit(scene, id, args, true) {
        scene.objects.retain(|o| o.id != id);
        return Err(error);
    }
    let name = scene.get(id).map(|o| o.name.clone()).unwrap_or_default();
    Ok(format!("Created '{name}' (id {id})"))
}

fn clean_name(text: &str) -> String {
    let cleaned: String = text.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if cleaned.is_empty() { "project".into() } else { cleaned }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes).and_then(|_| fs::rename(&temp, path)).map_err(|e| e.to_string())
}

fn export_model(scene: &mut Scene, args: &Value) -> Result<String, String> {
    let fallback = if scene.name.is_empty() { "aether" } else { scene.name.as_str() };
    let base = clean_name(args["name"].as_str().unwrap_or(fallback));
    let outbox = scene.dir().join("outbox");
    fs::create_dir_all(&outbox).map_err(|e| e.to_string())?;
    match args["format"].as_str().unwrap_or("glb") {
        "glb" => {
            let bytes = export::export_glb(scene)?;
            write_atomic(&outbox.join(format!("{base}.glb")), &bytes)?;
            Ok(format!("Saved {base}.glb ({} KB) to Downloads/Aether on the phone", bytes.len() / 1024 + 1))
        }
        "obj" => {
            let (obj, mtl) = export::export_obj(scene, &base);
            write_atomic(&outbox.join(format!("{base}.mtl")), mtl.as_bytes())?;
            write_atomic(&outbox.join(format!("{base}.obj")), obj.as_bytes())?;
            Ok(format!("Saved {base}.obj and {base}.mtl to Downloads/Aether on the phone"))
        }
        other => Err(format!("Unsupported format '{other}'. Use glb or obj")),
    }
}

fn import_model(scene: &mut Scene, args: &Value) -> Result<String, String> {
    let format = args["format"].as_str().unwrap_or("glb");
    let bytes = match args["text"].as_str() {
        Some(text) => text.as_bytes().to_vec(),
        None => export::b64_decode(args["data"].as_str().ok_or("Provide data (base64) or text")?).ok_or("data is not valid base64")?,
    };
    let label = args["name"].as_str().unwrap_or("Imported");
    let scale = args["scale"].as_f64().unwrap_or(1.0) as f32;
    export::import_bytes(scene, format, &bytes, label, scale)
}

fn batch(scene: &mut Scene, args: &Value) -> Result<String, String> {
    let operations = args["operations"].as_array().ok_or("operations must be an array")?;
    if operations.len() > 500 {
        return Err("At most 500 operations per batch".into());
    }
    scene.checkpoint_all();
    scene.batching = true;
    let mut results = Vec::new();
    let empty = json!({});
    for (index, operation) in operations.iter().enumerate() {
        let tool = operation["tool"].as_str().unwrap_or("");
        let arguments = operation.get("args").unwrap_or(&empty);
        let outcome = if tool == "batch" || tool == "screenshot" {
            Err(format!("{tool} cannot run inside a batch"))
        } else {
            run(scene, tool, arguments)
        };
        results.push(match outcome {
            Ok(message) => json!({ "index": index, "ok": true, "result": message }),
            Err(error) => json!({ "index": index, "ok": false, "error": error }),
        });
    }
    scene.batching = false;
    scene.save();
    serde_json::to_string(&results).map_err(|e| e.to_string())
}

fn run(scene: &mut Scene, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "get_scene" => Ok(describe(scene, true)),
        "list_objects" => Ok(describe(scene, false)),
        "add_object" => add_object(scene, args),
        "update_object" => {
            let id = target(scene, args)?;
            if args.get("locked").is_none() {
                unlocked(scene, id)?;
            }
            edit(scene, id, args, false)?;
            Ok("Updated".into())
        }
        "batch" => batch(scene, args),
        "delete_object" => {
            let id = target(scene, args)?;
            unlocked(scene, id)?;
            scene.delete(id);
            Ok("Deleted".into())
        }
        "duplicate_object" => {
            let id = target(scene, args)?;
            let copy = scene.duplicate(id, args["name"].as_str().map(str::to_string)).ok_or("Could not duplicate")?;
            Ok(format!("Duplicated as id {copy}"))
        }
        "rename_object" => {
            let id = target(scene, args)?;
            unlocked(scene, id)?;
            scene.rename(id, args["name"].as_str().ok_or("Missing name")?)?;
            Ok("Renamed".into())
        }
        "select_object" => match args.get("target") {
            None | Some(Value::Null) => {
                scene.selected = None;
                Ok("Selection cleared".into())
            }
            Some(value) => {
                let id = find(scene, value)?;
                scene.selected = Some(id);
                Ok(format!("Selected {id}"))
            }
        },
        "lock_object" => {
            let id = target(scene, args)?;
            let locked = args["locked"].as_bool().ok_or("Missing locked")?;
            scene.get_mut(id).ok_or("No such object")?.locked = locked;
            Ok(if locked { "Locked".into() } else { "Unlocked".into() })
        }
        "group_objects" => {
            let list = args["targets"].as_array().ok_or("targets must be an array")?;
            let ids = list.iter().map(|v| find(scene, v)).collect::<Result<Vec<_>, _>>()?;
            let group = scene.group(&ids, args["name"].as_str().map(str::to_string))?;
            let label = scene.get(group).map(|o| o.name.clone()).unwrap_or_default();
            Ok(format!("Created group '{label}' (id {group})"))
        }
        "ungroup_object" => {
            let id = target(scene, args)?;
            unlocked(scene, id)?;
            scene.ungroup(id)?;
            Ok("Ungrouped".into())
        }
        "set_parent" => {
            let id = target(scene, args)?;
            unlocked(scene, id)?;
            match args.get("parent") {
                None | Some(Value::Null) => scene.set_parent(id, None)?,
                Some(value) => {
                    let parent = find(scene, value)?;
                    scene.set_parent(id, Some(parent))?;
                }
            }
            Ok("Parent set".into())
        }
        "set_material" => {
            let id = target(scene, args)?;
            unlocked(scene, id)?;
            edit(scene, id, args, false)?;
            Ok("Material updated".into())
        }
        "set_camera" => {
            let camera = &mut scene.camera;
            if let Some(v) = args.get("target").and_then(vec3) {
                camera.target = v;
            }
            if let Some(v) = args["distance"].as_f64() {
                camera.distance = (v as f32).clamp(0.5, 200.0);
            }
            if let Some(v) = args.get("position").and_then(vec3) {
                camera.look_from(v);
            }
            if let Some(v) = args["fov"].as_f64() {
                camera.fov = (v as f32).clamp(10.0, 120.0);
            }
            if let Some(v) = args["ortho"].as_bool() {
                camera.ortho = v;
            }
            Ok("Camera updated".into())
        }
        "set_environment" => {
            let env = &mut scene.environment;
            if let Some(c) = args.get("sky_top").and_then(color_of) {
                env.sky_top = c;
            }
            if let Some(c) = args.get("sky_bottom").and_then(color_of) {
                env.sky_bottom = c;
            }
            if let Some(v) = args["ambient"].as_f64() {
                env.ambient = (v as f32).clamp(0.0, 3.0);
            }
            Ok("Environment updated".into())
        }
        "set_sun" => {
            let env = &mut scene.environment;
            if let Some(v) = args.get("direction").and_then(vec3) {
                if v.length() > 1e-4 {
                    env.sun_direction = v.normalize();
                }
            }
            if let Some(c) = args.get("color").and_then(color_of) {
                env.sun_color = c;
            }
            if let Some(v) = args["intensity"].as_f64() {
                env.sun_intensity = (v as f32).clamp(0.0, 10.0);
            }
            Ok("Sun updated".into())
        }
        "add_light" => {
            let id = scene.add(Shape::Light);
            if let Err(error) = edit(scene, id, args, true) {
                scene.objects.retain(|o| o.id != id);
                return Err(error);
            }
            let label = scene.get(id).map(|o| o.name.clone()).unwrap_or_default();
            Ok(format!("Created light '{label}' (id {id})"))
        }
        "undo" => {
            scene.undo();
            Ok("Undone".into())
        }
        "redo" => {
            scene.redo();
            Ok("Redone".into())
        }
        "clear_scene" => {
            scene.clear();
            Ok("Scene cleared".into())
        }
        "export_model" => export_model(scene, args),
        "import_model" => import_model(scene, args),
        "save_project" => {
            let base = clean_name(args["name"].as_str().ok_or("Missing name")?);
            let folder = scene.dir().join("projects");
            fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            if !scene.write_to(&folder.join(format!("{base}.json"))) {
                return Err("Could not write the project".into());
            }
            scene.name = base.clone();
            Ok(format!("Saved project '{base}'"))
        }
        "load_project" => {
            let base = clean_name(args["name"].as_str().ok_or("Missing name")?);
            let path = scene.dir().join("projects").join(format!("{base}.json"));
            scene.open_from(&path)?;
            scene.name = base.clone();
            Ok(format!("Loaded project '{base}'"))
        }
        "list_projects" => {
            let folder = scene.dir().join("projects");
            let mut names: Vec<String> = fs::read_dir(folder)
                .map(|entries| {
                    entries
                        .flatten()
                        .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_string()))
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            Ok(serde_json::to_string(&names).unwrap_or_default())
        }
        other => Err(format!("Unknown tool '{other}'")),
    }
}
