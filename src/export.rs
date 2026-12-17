use crate::scene::{Material, MeshData, Part, Scene, normal_matrix};
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, mem};

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let second = *chunk.get(1).unwrap_or(&0) as u32;
        let third = *chunk.get(2).unwrap_or(&0) as u32;
        let n = ((chunk[0] as u32) << 16) | (second << 8) | third;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = (match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        }) as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn to_linear(c: u8) -> f32 {
    (c as f32 / 255.0).powf(2.2)
}

fn to_srgb(c: f32) -> u8 {
    (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
}

fn align(bin: &mut Vec<u8>) {
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
}

fn add_vectors(bin: &mut Vec<u8>, views: &mut Vec<Value>, accessors: &mut Vec<Value>, data: &[Vec3], bounds: bool) -> usize {
    align(bin);
    let offset = bin.len();
    for vector in data {
        for component in vector.to_array() {
            bin.extend(component.to_le_bytes());
        }
    }
    views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": data.len() * 12, "target": 34962 }));
    let mut accessor = json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": data.len(), "type": "VEC3" });
    if bounds {
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for vector in data {
            min = min.min(*vector);
            max = max.max(*vector);
        }
        accessor["min"] = json!(min.to_array());
        accessor["max"] = json!(max.to_array());
    }
    accessors.push(accessor);
    accessors.len() - 1
}

fn add_indices(bin: &mut Vec<u8>, views: &mut Vec<Value>, accessors: &mut Vec<Value>, data: &[u32]) -> usize {
    align(bin);
    let offset = bin.len();
    for index in data {
        bin.extend(index.to_le_bytes());
    }
    views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": data.len() * 4, "target": 34963 }));
    accessors.push(json!({ "bufferView": views.len() - 1, "componentType": 5125, "count": data.len(), "type": "SCALAR" }));
    accessors.len() - 1
}

pub fn export_glb(scene: &Scene) -> Result<Vec<u8>, String> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    let index_of: HashMap<u32, usize> = scene.objects.iter().enumerate().map(|(i, o)| (o.id, i)).collect();
    for object in &scene.objects {
        let [x, y, z] = object.rotation.to_array().map(f32::to_radians);
        let q = Quat::from_euler(EulerRot::XYZ, x, y, z);
        let mut node = json!({
            "name": object.name,
            "translation": object.position.to_array(),
            "rotation": [q.x, q.y, q.z, q.w],
            "scale": object.scale.to_array()
        });
        let children: Vec<usize> = scene.children(object.id).iter().filter_map(|c| index_of.get(c).copied()).collect();
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        if let Some(mesh) = object.mesh_data() {
            if !mesh.indices.is_empty() {
                let position = add_vectors(&mut bin, &mut views, &mut accessors, &mesh.positions, true);
                let normal = add_vectors(&mut bin, &mut views, &mut accessors, &mesh.normals, false);
                let indices = add_indices(&mut bin, &mut views, &mut accessors, &mesh.indices);
                let m = &object.material;
                let glow = Vec3::new(to_linear(object.color[0]), to_linear(object.color[1]), to_linear(object.color[2])) * m.emissive.min(1.0);
                materials.push(json!({
                    "name": object.name,
                    "pbrMetallicRoughness": {
                        "baseColorFactor": [to_linear(object.color[0]), to_linear(object.color[1]), to_linear(object.color[2]), m.opacity],
                        "metallicFactor": m.metallic,
                        "roughnessFactor": m.roughness
                    },
                    "emissiveFactor": glow.to_array(),
                    "alphaMode": if m.opacity < 0.995 { "BLEND" } else { "OPAQUE" },
                    "doubleSided": object.shape.two_sided()
                }));
                meshes.push(json!({
                    "name": object.name,
                    "primitives": [{ "attributes": { "POSITION": position, "NORMAL": normal }, "indices": indices, "material": materials.len() - 1 }]
                }));
                node["mesh"] = json!(meshes.len() - 1);
            }
        }
        nodes.push(node);
    }
    let roots: Vec<usize> = scene
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.parent.is_none_or(|p| !index_of.contains_key(&p)))
        .map(|(i, _)| i)
        .collect();
    let mut root = Map::new();
    root.insert("asset".into(), json!({ "version": "2.0", "generator": "Aether" }));
    root.insert("scene".into(), json!(0));
    root.insert("scenes".into(), json!([{ "nodes": roots }]));
    if !nodes.is_empty() {
        root.insert("nodes".into(), Value::Array(nodes));
    }
    if !meshes.is_empty() {
        root.insert("meshes".into(), Value::Array(meshes));
        root.insert("materials".into(), Value::Array(materials));
        root.insert("accessors".into(), Value::Array(accessors));
        root.insert("bufferViews".into(), Value::Array(views));
    }
    align(&mut bin);
    if !bin.is_empty() {
        root.insert("buffers".into(), json!([{ "byteLength": bin.len() }]));
    }
    let mut json_bytes = serde_json::to_vec(&Value::Object(root)).map_err(|e| e.to_string())?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out: Vec<u8> = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json_bytes.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&json_bytes);
    if !bin.is_empty() {
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(&bin);
    }
    Ok(out)
}

pub fn export_obj(scene: &Scene, name: &str) -> (String, String) {
    let mut obj = format!("# Exported from Aether\nmtllib {name}.mtl\n");
    let mut mtl = String::new();
    let mut base = 1usize;
    for object in &scene.objects {
        let Some(mesh) = object.mesh_data() else { continue };
        if mesh.indices.is_empty() {
            continue;
        }
        let world = scene.world(object.id, false);
        let normal_matrix = normal_matrix(world);
        let material = format!("mat_{}", object.id);
        let m = &object.material;
        let kd = object.color.map(|c| c as f32 / 255.0);
        let glow = kd.map(|c| c * m.emissive.min(1.0));
        mtl += &format!(
            "newmtl {material}\nKd {:.4} {:.4} {:.4}\nNs {:.1}\nd {:.3}\nKe {:.3} {:.3} {:.3}\n\n",
            kd[0], kd[1], kd[2], (1.0 - m.roughness) * 500.0, m.opacity, glow[0], glow[1], glow[2]
        );
        obj += &format!("o {}\nusemtl {material}\n", object.name.replace(' ', "_"));
        for position in &mesh.positions {
            let w = world.transform_point3(*position);
            obj += &format!("v {:.5} {:.5} {:.5}\n", w.x, w.y, w.z);
        }
        for normal in &mesh.normals {
            let w = (normal_matrix * *normal).normalize_or_zero();
            obj += &format!("vn {:.5} {:.5} {:.5}\n", w.x, w.y, w.z);
        }
        for tri in mesh.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize + base, tri[1] as usize + base, tri[2] as usize + base);
            obj += &format!("f {a}//{a} {b}//{b} {c}//{c}\n");
        }
        base += mesh.positions.len();
    }
    (obj, mtl)
}

fn vec3_of(value: &Value) -> Option<Vec3> {
    let array = value.as_array()?;
    if array.len() < 3 {
        return None;
    }
    Some(Vec3::new(array[0].as_f64()? as f32, array[1].as_f64()? as f32, array[2].as_f64()? as f32))
}

fn read_accessor(doc: &Value, buffers: &[Vec<u8>], index: usize) -> Result<Vec<f32>, String> {
    let accessor = &doc["accessors"][index];
    let count = accessor["count"].as_u64().ok_or("accessor has no count")? as usize;
    let components = match accessor["type"].as_str() {
        Some("SCALAR") => 1,
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        _ => return Err("Unsupported accessor type".into()),
    };
    let kind = accessor["componentType"].as_u64().unwrap_or(5126);
    let size = match kind {
        5126 | 5125 => 4,
        5123 => 2,
        5121 => 1,
        _ => return Err("Unsupported accessor component type".into()),
    };
    let view_index = accessor["bufferView"].as_u64().ok_or("Sparse or empty accessors are not supported")? as usize;
    let view = &doc["bufferViews"][view_index];
    let buffer = buffers.get(view["buffer"].as_u64().unwrap_or(0) as usize).ok_or("Missing buffer")?;
    let base = view["byteOffset"].as_u64().unwrap_or(0) as usize + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().map(|s| s as usize).filter(|s| *s > 0).unwrap_or(size * components);
    let mut out = Vec::with_capacity(count * components);
    for i in 0..count {
        for c in 0..components {
            let at = base + i * stride + c * size;
            let bytes = buffer.get(at..at + size).ok_or("Buffer overrun")?;
            out.push(match kind {
                5126 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                5125 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
                5123 => u16::from_le_bytes([bytes[0], bytes[1]]) as f32,
                _ => bytes[0] as f32,
            });
        }
    }
    Ok(out)
}

fn visit(doc: &Value, buffers: &[Vec<u8>], index: usize, parent: Mat4, parts: &mut Vec<Part>, depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Ok(());
    }
    let node = &doc["nodes"][index];
    let local = match node["matrix"].as_array().filter(|m| m.len() == 16) {
        Some(values) => {
            let v: Vec<f32> = values.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            Mat4::from_cols_slice(&v)
        }
        None => {
            let translation = vec3_of(&node["translation"]).unwrap_or(Vec3::ZERO);
            let scale = vec3_of(&node["scale"]).unwrap_or(Vec3::ONE);
            let rotation = node["rotation"]
                .as_array()
                .filter(|r| r.len() == 4)
                .map(|r| Quat::from_xyzw(r[0].as_f64().unwrap_or(0.0) as f32, r[1].as_f64().unwrap_or(0.0) as f32, r[2].as_f64().unwrap_or(0.0) as f32, r[3].as_f64().unwrap_or(1.0) as f32).normalize())
                .unwrap_or(Quat::IDENTITY);
            Mat4::from_scale_rotation_translation(scale, rotation, translation)
        }
    };
    let world = parent * local;
    if let Some(mesh_index) = node["mesh"].as_u64() {
        let normals_matrix = normal_matrix(world);
        let primitives = doc["meshes"][mesh_index as usize]["primitives"].as_array().cloned().unwrap_or_default();
        for (number, primitive) in primitives.iter().enumerate() {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some(position_index) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let raw = read_accessor(doc, buffers, position_index as usize)?;
            let positions: Vec<Vec3> = raw.chunks_exact(3).map(|c| world.transform_point3(Vec3::new(c[0], c[1], c[2]))).collect();
            let normals = primitive["attributes"]["NORMAL"]
                .as_u64()
                .map(|i| read_accessor(doc, buffers, i as usize))
                .transpose()?;
            let indices: Vec<u32> = match primitive["indices"].as_u64() {
                Some(i) => read_accessor(doc, buffers, i as usize)?.iter().map(|v| *v as u32).collect(),
                None => (0..positions.len() as u32).collect(),
            };
            if indices.iter().any(|i| *i as usize >= positions.len()) {
                return Err("Mesh index out of range".into());
            }
            let mut mesh = MeshData::default();
            match normals {
                Some(values) => {
                    mesh.positions = positions;
                    mesh.normals = values.chunks_exact(3).map(|c| (normals_matrix * Vec3::new(c[0], c[1], c[2])).normalize_or_zero()).collect();
                    mesh.indices = indices;
                    if mesh.normals.len() != mesh.positions.len() {
                        return Err("Normal count does not match positions".into());
                    }
                }
                None => {
                    for tri in indices.chunks_exact(3) {
                        let p = [tri[0], tri[1], tri[2]].map(|i| positions[i as usize]);
                        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                        let base = mesh.positions.len() as u32;
                        for corner in p {
                            mesh.positions.push(corner);
                            mesh.normals.push(n);
                        }
                        mesh.indices.extend([base, base + 1, base + 2]);
                    }
                }
            }
            let source = &doc["materials"][primitive["material"].as_u64().unwrap_or(u64::MAX) as usize];
            let pbr = &source["pbrMetallicRoughness"];
            let factor = pbr["baseColorFactor"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(1.0) as f32).collect::<Vec<f32>>());
            let rgb = factor.as_ref().filter(|f| f.len() >= 3).map_or([200, 200, 205], |f| [to_srgb(f[0]), to_srgb(f[1]), to_srgb(f[2])]);
            let alpha = factor.as_ref().and_then(|f| f.get(3).copied()).unwrap_or(1.0);
            let glow = vec3_of(&source["emissiveFactor"]).map_or(0.0, |v| v.max_element());
            let material = Material {
                roughness: pbr["roughnessFactor"].as_f64().map_or(0.6, |v| v as f32).clamp(0.0, 1.0),
                metallic: pbr["metallicFactor"].as_f64().map_or(0.0, |v| v as f32).clamp(0.0, 1.0),
                emissive: glow,
                opacity: if source["alphaMode"].as_str() == Some("BLEND") { alpha.clamp(0.02, 1.0) } else { 1.0 },
                ..Material::default()
            };
            let base_name = node["name"].as_str().or_else(|| doc["meshes"][mesh_index as usize]["name"].as_str()).unwrap_or("Mesh");
            let name = if primitives.len() > 1 { format!("{base_name}_{number}") } else { base_name.to_string() };
            parts.push(Part { name, mesh, color: rgb, material });
        }
    }
    for child in node["children"].as_array().cloned().unwrap_or_default() {
        if let Some(c) = child.as_u64() {
            visit(doc, buffers, c as usize, world, parts, depth + 1)?;
        }
    }
    Ok(())
}

fn import_gltf(bytes: &[u8]) -> Result<Vec<Part>, String> {
    let mut chunk_bin: Option<Vec<u8>> = None;
    let doc: Value = if bytes.starts_with(b"glTF") {
        let mut offset = 12usize;
        let mut json: Option<Value> = None;
        while offset + 8 <= bytes.len() {
            let length = u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]) as usize;
            let kind = &bytes[offset + 4..offset + 8];
            let start = offset + 8;
            let end = (start + length).min(bytes.len());
            if kind == b"JSON" {
                json = Some(serde_json::from_slice(&bytes[start..end]).map_err(|e| e.to_string())?);
            } else if kind == b"BIN\0" {
                chunk_bin = Some(bytes[start..end].to_vec());
            }
            offset = start + length;
        }
        json.ok_or("The glb file has no JSON chunk")?
    } else {
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?
    };
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    let declared = doc["buffers"].as_array().cloned().unwrap_or_default();
    for (i, buffer) in declared.iter().enumerate() {
        match buffer["uri"].as_str() {
            Some(uri) => {
                let data = uri
                    .split_once(',')
                    .and_then(|(_, body)| b64_decode(body))
                    .ok_or("External buffer files are not supported. Use a .glb or embed the data")?;
                buffers.push(data);
            }
            None if i == 0 => buffers.push(chunk_bin.clone().unwrap_or_default()),
            None => buffers.push(Vec::new()),
        }
    }
    let node_count = doc["nodes"].as_array().map_or(0, |n| n.len());
    let scene_index = doc["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = match doc["scenes"][scene_index]["nodes"].as_array() {
        Some(list) => list.iter().filter_map(|v| v.as_u64()).map(|v| v as usize).collect(),
        None => {
            let children: Vec<usize> = doc["nodes"]
                .as_array()
                .map(|nodes| nodes.iter().flat_map(|n| n["children"].as_array().cloned().unwrap_or_default()).filter_map(|v| v.as_u64()).map(|v| v as usize).collect())
                .unwrap_or_default();
            (0..node_count).filter(|i| !children.contains(i)).collect()
        }
    };
    let mut parts = Vec::new();
    for root in roots {
        visit(&doc, &buffers, root, Mat4::IDENTITY, &mut parts, 0)?;
    }
    Ok(parts)
}

fn flush(parts: &mut Vec<Part>, current: &mut MeshData, name: &str) {
    if !current.indices.is_empty() {
        parts.push(Part { name: name.to_string(), mesh: mem::take(current), color: [200, 200, 205], material: Material::default() });
    }
}

fn import_obj(text: &str) -> Result<Vec<Part>, String> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut current = MeshData::default();
    let mut name = "Mesh".to_string();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(tag) = words.next() else { continue };
        let numbers: Vec<f32> = words.clone().filter_map(|w| w.parse().ok()).collect();
        match tag {
            "v" if numbers.len() >= 3 => positions.push(Vec3::new(numbers[0], numbers[1], numbers[2])),
            "vn" if numbers.len() >= 3 => normals.push(Vec3::new(numbers[0], numbers[1], numbers[2]).normalize_or_zero()),
            "o" | "g" => {
                flush(&mut parts, &mut current, &name);
                name = words.collect::<Vec<_>>().join("_");
                if name.is_empty() {
                    name = "Mesh".to_string();
                }
            }
            "f" => {
                let mut corners: Vec<(Vec3, Option<Vec3>)> = Vec::new();
                for token in words {
                    let mut fields = token.split('/');
                    let resolve = |text: Option<&str>, len: usize| -> Option<usize> {
                        let value: i64 = text.filter(|t| !t.is_empty())?.parse().ok()?;
                        let index = if value < 0 { len as i64 + value } else { value - 1 };
                        (index >= 0 && (index as usize) < len).then_some(index as usize)
                    };
                    let position = resolve(fields.next(), positions.len()).ok_or("OBJ face refers to a missing vertex")?;
                    let _texture = fields.next();
                    let normal = resolve(fields.next(), normals.len()).map(|i| normals[i]);
                    corners.push((positions[position], normal));
                }
                for i in 1..corners.len().saturating_sub(1) {
                    let tri = [corners[0], corners[i], corners[i + 1]];
                    let flat = (tri[1].0 - tri[0].0).cross(tri[2].0 - tri[0].0).normalize_or_zero();
                    let base = current.positions.len() as u32;
                    for (point, normal) in tri {
                        current.positions.push(point);
                        current.normals.push(normal.unwrap_or(flat));
                    }
                    current.indices.extend([base, base + 1, base + 2]);
                }
            }
            _ => {}
        }
    }
    flush(&mut parts, &mut current, &name);
    Ok(parts)
}

pub fn import_bytes(scene: &mut Scene, format: &str, bytes: &[u8], label: &str, scale: f32) -> Result<String, String> {
    let parts = match format.to_lowercase().as_str() {
        "glb" | "gltf" => import_gltf(bytes)?,
        "obj" => import_obj(&String::from_utf8_lossy(bytes))?,
        other => return Err(format!("Unsupported format '{other}'. Use glb, gltf or obj")),
    };
    if parts.is_empty() {
        return Err("The file contains no triangle meshes".into());
    }
    let count = parts.len();
    let id = scene.add_imported(label, parts, scale.max(0.001));
    Ok(format!("Imported {count} mesh(es) as group id {id}"))
}
