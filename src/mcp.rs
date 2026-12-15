use crate::scene::{Scene, Shape};
use eframe::egui::Context;
use glam::Vec3;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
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
    } else if length > 1_000_000 {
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

fn reply(message: &Value, scene: &Mutex<Scene>) -> Value {
    let id = &message["id"];
    let params = &message["params"];
    let result = match message["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-11-25"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "Aether", "version": "0.2.0" }
        }),
        Some("ping") => json!({}),
        Some("tools/list") => tools(),
        Some("tools/call") => {
            let mut scene = scene.lock().unwrap_or_else(|e| e.into_inner());
            let (text, failed) = match call(&mut scene, params["name"].as_str().unwrap_or(""), &params["arguments"]) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => return json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn tools() -> Value {
    let id = json!({ "type": "integer" });
    let vector = json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
    let shapes = json!(["cube", "sphere", "cylinder", "cone", "plane", "torus"]);
    let tool = |name: &str, about: &str, fields: Value, required: &[&str]| {
        json!({ "name": name, "description": about,
            "inputSchema": { "type": "object", "properties": fields, "required": required } })
    };
    json!({ "tools": [
        tool("list_objects", "List every object in the scene", json!({}), &[]),
        tool("add_object", "Add a shape at the origin", json!({ "shape": { "type": "string", "enum": shapes } }), &["shape"]),
        tool("update_object", "Change an object. Y is up, rotation is in degrees, color is RGB 0-255",
            json!({ "id": id, "position": vector, "rotation": vector, "scale": vector, "color": vector, "visible": { "type": "boolean" } }), &["id"]),
        tool("duplicate_object", "Copy an object", json!({ "id": id }), &["id"]),
        tool("delete_object", "Delete an object", json!({ "id": id }), &["id"]),
        tool("undo", "Undo the last change", json!({}), &[])
    ] })
}

pub fn call(scene: &mut Scene, name: &str, args: &Value) -> Result<String, String> {
    let id = args["id"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    let vector = |key: &str| serde_json::from_value::<[f32; 3]>(args[key].clone()).ok().map(Vec3::from_array);
    match name {
        "list_objects" => serde_json::to_string(&scene.objects).map_err(|e| e.to_string()),
        "add_object" => {
            let shape: Shape = serde_json::from_value(args["shape"].clone()).map_err(|e| e.to_string())?;
            Ok(format!("Added object {}", scene.add(shape)))
        }
        "update_object" => {
            scene.get_mut(id).ok_or("No object with that id")?;
            scene.checkpoint();
            let object = scene.get_mut(id).ok_or("No object with that id")?;
            object.position = vector("position").unwrap_or(object.position);
            object.rotation = vector("rotation").unwrap_or(object.rotation);
            object.scale = vector("scale").map_or(object.scale, |s| s.max(Vec3::splat(0.1)));
            object.color = serde_json::from_value(args["color"].clone()).unwrap_or(object.color);
            object.visible = args["visible"].as_bool().unwrap_or(object.visible);
            if scene.save() { Ok("Updated".into()) } else { Err("Updated but not saved".into()) }
        }
        "duplicate_object" => scene
            .duplicate(id)
            .map(|copy| format!("Duplicated as object {copy}"))
            .ok_or_else(|| "No object with that id".into()),
        "delete_object" => scene.delete(id).then(|| "Deleted".into()).ok_or_else(|| "No object with that id".into()),
        "undo" => {
            scene.undo();
            Ok("Undone".into())
        }
        _ => Err("Unknown tool".into()),
    }
}
