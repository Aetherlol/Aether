use crate::scene::{Camera, MeshData, Scene, Shape, normal_matrix};
use glam::{Mat3, Mat4, Vec3};
use std::{collections::HashMap, sync::Arc};

pub const TEXTURES: [&str; 7] = ["checker", "stripes", "grid", "bricks", "noise", "wood", "marble"];
const ACCENT: Vec3 = Vec3::new(0.376, 0.69, 1.0);
const GRID_TONE: Vec3 = Vec3::new(0.62, 0.66, 0.72);
const AXIS_X: Vec3 = Vec3::new(0.93, 0.26, 0.34);
const AXIS_Z: Vec3 = Vec3::new(0.22, 0.55, 0.94);

pub struct Options {
    pub wire: bool,
    pub grid: bool,
    pub highlight: Option<u32>,
    pub supersample: usize,
    pub settled: bool,
}

pub struct Output {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub ids: Vec<u32>,
    pub triangles: usize,
}

#[derive(Clone, Copy)]
pub struct Rig {
    pub eye: Vec3,
    pub back: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub focal: f32,
    pub distance: f32,
    pub ortho: bool,
    pub width: f32,
    pub height: f32,
}

impl Rig {
    pub fn new(camera: &Camera, width: f32, height: f32) -> Self {
        let back = camera.back();
        let right = Vec3::new(camera.yaw.cos(), 0.0, -camera.yaw.sin());
        let up = back.cross(right);
        let focal = 0.5 * height / (camera.fov.clamp(10.0, 120.0).to_radians() * 0.5).tan();
        Self { eye: camera.position(), back, right, up, focal, distance: camera.distance, ortho: camera.ortho, width, height }
    }

    fn scale(&self) -> f32 {
        self.focal / self.distance
    }

    pub fn project(&self, point: Vec3) -> Option<(f32, f32, f32)> {
        let v = point - self.eye;
        let depth = -v.dot(self.back);
        let scale = if self.ortho {
            self.scale()
        } else {
            if depth <= 0.1 {
                return None;
            }
            self.focal / depth
        };
        Some((self.width * 0.5 + v.dot(self.right) * scale, self.height * 0.5 - v.dot(self.up) * scale, depth))
    }

    pub fn depth(&self, point: Vec3) -> f32 {
        if self.ortho { self.distance } else { (-(point - self.eye).dot(self.back)).max(0.1) }
    }

    pub fn ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let sx = x - self.width * 0.5;
        let sy = self.height * 0.5 - y;
        if self.ortho {
            let scale = self.scale();
            (self.eye + self.right * (sx / scale) + self.up * (sy / scale), -self.back)
        } else {
            (self.eye, (self.right * sx + self.up * sy - self.back * self.focal).normalize_or_zero())
        }
    }
}

struct Item {
    mesh: Arc<MeshData>,
    world: Mat4,
    normal: Mat3,
    base: Vec3,
    roughness: f32,
    metallic: f32,
    emissive: f32,
    opacity: f32,
    texture: Option<String>,
    texture_scale: f32,
    texture_color: Vec3,
    stretch: Vec3,
    id: u32,
    two_sided: bool,
}

struct Light {
    position: Vec3,
    color: Vec3,
    range: f32,
}

struct Tri {
    x: [f32; 3],
    y: [f32; 3],
    depth: [f32; 3],
    pos: [Vec3; 3],
    nrm: [Vec3; 3],
    loc: [Vec3; 3],
    flip: bool,
}

struct Shader {
    sun: Vec3,
    sun_color: Vec3,
    ambient: f32,
    sky_top: Vec3,
    sky_bottom: Vec3,
    lights: Vec<Light>,
    eye: Vec3,
    back: Vec3,
    ortho: bool,
}

fn linear(color: [u8; 3]) -> Vec3 {
    let c = Vec3::new(color[0] as f32, color[1] as f32, color[2] as f32) / 255.0;
    c * c
}

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ (z as u32).wrapping_mul(1274126177);
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

fn noise(p: Vec3) -> f32 {
    let (ix, iy, iz) = (p.x.floor(), p.y.floor(), p.z.floor());
    let (fx, fy, fz) = (p.x - ix, p.y - iy, p.z - iz);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (smooth(fx), smooth(fy), smooth(fz));
    let (x, y, z) = (ix as i32, iy as i32, iz as i32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c = |dx: i32, dy: i32, dz: i32| hash(x + dx, y + dy, z + dz);
    let a = lerp(lerp(c(0, 0, 0), c(1, 0, 0), u), lerp(c(0, 1, 0), c(1, 1, 0), u), v);
    let b = lerp(lerp(c(0, 0, 1), c(1, 0, 1), u), lerp(c(0, 1, 1), c(1, 1, 1), u), v);
    lerp(a, b, w)
}

fn texture(name: &str, p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    match name {
        "checker" => {
            if ((p.x.floor() + p.y.floor() + p.z.floor()) as i32 & 1) == 0 { a } else { b }
        }
        "stripes" => {
            if ((p.y * 2.0).floor() as i32 & 1) == 0 { a } else { b }
        }
        "grid" => {
            let near = |v: f32| (v - v.round()).abs();
            if near(p.x).min(near(p.y)).min(near(p.z)) < 0.06 { b } else { a }
        }
        "bricks" => {
            let v = p.y * 3.0;
            let row = v.floor();
            let shift = if (row as i32 & 1) == 1 { 0.5 } else { 0.0 };
            let col = (p.x + p.z) * 1.5 + shift;
            if v - row < 0.1 || col - col.floor() < 0.06 {
                b
            } else {
                a * (0.8 + 0.4 * hash(col.floor() as i32, row as i32, 7))
            }
        }
        "noise" => a.lerp(b, noise(p * 2.0)),
        "wood" => {
            let rings = ((p.x * p.x + p.z * p.z).sqrt() * 4.0 + noise(p * 3.0) * 0.8).fract();
            a.lerp(b, (rings * std::f32::consts::PI).sin().abs())
        }
        "marble" => {
            let t = ((p.x + p.y * 0.5 + noise(p * 1.5) * 2.5) * 3.0).sin() * 0.5 + 0.5;
            a.lerp(b, t * t)
        }
        _ => a,
    }
}

impl Shader {
    fn shade(&self, item: &Item, pos: Vec3, normal: Vec3, local: Vec3) -> Vec3 {
        let mut base = item.base;
        if let Some(name) = &item.texture {
            base = texture(name, local * item.stretch * item.texture_scale, base, item.texture_color);
        }
        let view = if self.ortho { self.back } else { (self.eye - pos).normalize_or_zero() };
        let rough = item.roughness.clamp(0.04, 1.0);
        let shininess = (2.0 / rough.powi(4) - 2.0).clamp(2.0, 600.0);
        let spec_color = Vec3::splat(0.25).lerp(base, item.metallic);
        let diffuse = base * (1.0 - item.metallic);
        let hemi = self.sky_bottom.lerp(self.sky_top, 0.5 + 0.5 * normal.y);
        let mut out = diffuse * hemi * self.ambient + spec_color * hemi * self.ambient * 0.35 * (1.0 - rough);
        let sun = std::iter::once((self.sun, self.sun_color));
        let points = self.lights.iter().filter_map(|light| {
            let offset = light.position - pos;
            let distance = offset.length();
            let falloff = (1.0 - distance / light.range).clamp(0.0, 1.0);
            (falloff > 0.0 && distance > 1e-4).then(|| (offset / distance, light.color * falloff * falloff))
        });
        for (l, color) in sun.chain(points) {
            let ndl = normal.dot(l).max(0.0);
            if ndl <= 0.0 {
                continue;
            }
            let half = (l + view).normalize_or_zero();
            let spec = normal.dot(half).max(0.0).powf(shininess) * (0.3 + 0.7 * (1.0 - rough));
            out += (diffuse * ndl + spec_color * spec * ndl) * color;
        }
        out += base * item.emissive;
        let map = |c: f32| 1.0 - (-c * 1.15).exp();
        Vec3::new(map(out.x), map(out.y), map(out.z))
    }
}

fn raster(tri: &Tri, ortho: bool, w: usize, h: usize, mut plot: impl FnMut(usize, usize, f32, [f32; 3])) {
    let area = (tri.x[1] - tri.x[0]) * (tri.y[2] - tri.y[0]) - (tri.y[1] - tri.y[0]) * (tri.x[2] - tri.x[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let lo_x = tri.x.iter().copied().fold(f32::INFINITY, f32::min).floor().max(0.0);
    let hi_x = tri.x.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil().min(w as f32 - 1.0);
    let lo_y = tri.y.iter().copied().fold(f32::INFINITY, f32::min).floor().max(0.0);
    let hi_y = tri.y.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil().min(h as f32 - 1.0);
    if lo_x > hi_x || lo_y > hi_y {
        return;
    }
    let inv = if ortho { [1.0; 3] } else { [1.0 / tri.depth[0], 1.0 / tri.depth[1], 1.0 / tri.depth[2]] };
    for y in lo_y as usize..=hi_y as usize {
        for x in lo_x as usize..=hi_x as usize {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((tri.x[1] - px) * (tri.y[2] - py) - (tri.y[1] - py) * (tri.x[2] - px)) / area;
            let w1 = ((tri.x[2] - px) * (tri.y[0] - py) - (tri.y[2] - py) * (tri.x[0] - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let iw = w0 * inv[0] + w1 * inv[1] + w2 * inv[2];
            let depth = if ortho { w0 * tri.depth[0] + w1 * tri.depth[1] + w2 * tri.depth[2] } else { 1.0 / iw };
            plot(x, y, depth, [w0 * inv[0] / iw, w1 * inv[1] / iw, w2 * inv[2] / iw]);
        }
    }
}

fn line(color: &mut [Vec3], w: usize, h: usize, a: (f32, f32), b: (f32, f32), tone: Vec3) {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().clamp(1.0, 6000.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
            color[y as usize * w + x as usize] = tone;
        }
    }
}

fn make_tri(rig: &Rig, item: &Item, indices: [usize; 3]) -> Option<(Tri, f32)> {
    let mesh = &item.mesh;
    let pos = indices.map(|i| item.world.transform_point3(mesh.positions[i]));
    let nrm = indices.map(|i| (item.normal * mesh.normals[i]).normalize_or_zero());
    let loc = indices.map(|i| mesh.positions[i]);
    let geometric = (pos[1] - pos[0]).cross(pos[2] - pos[0]);
    let to_eye = if rig.ortho { rig.back } else { rig.eye - pos[0] };
    let facing = geometric.dot(to_eye) > 0.0;
    if !facing && !item.two_sided {
        return None;
    }
    let mut x = [0.0; 3];
    let mut y = [0.0; 3];
    let mut depth = [0.0; 3];
    for k in 0..3 {
        let (sx, sy, d) = rig.project(pos[k])?;
        x[k] = sx;
        y[k] = sy;
        depth[k] = d;
    }
    let middle = (depth[0] + depth[1] + depth[2]) / 3.0;
    Some((Tri { x, y, depth, pos, nrm, loc, flip: !facing }, middle))
}

pub fn render(scene: &Scene, width: usize, height: usize, options: &Options) -> Output {
    let ss = options.supersample.max(1);
    let (w, h) = (width * ss, height * ss);
    let rig = Rig::new(&scene.camera, w as f32, h as f32);
    let env = &scene.environment;
    let sun_dir = env.sun_direction.normalize_or_zero();
    let mut shader = Shader {
        sun: -sun_dir,
        sun_color: linear(env.sun_color) * env.sun_intensity * 1.6,
        ambient: env.ambient,
        sky_top: linear(env.sky_top),
        sky_bottom: linear(env.sky_bottom),
        lights: Vec::new(),
        eye: rig.eye,
        back: rig.back,
        ortho: rig.ortho,
    };
    let mut items: Vec<Item> = Vec::new();
    for object in scene.objects.iter().filter(|o| scene.is_visible(o.id)) {
        let live = !options.settled;
        let world = scene.world(object.id, live);
        let tint = if live && object.shown.ready {
            [object.shown.color[0], object.shown.color[1], object.shown.color[2]].map(|c| c.clamp(0.0, 255.0) as u8)
        } else {
            object.color
        };
        match object.shape {
            Shape::Light => shader.lights.push(Light {
                position: world.transform_point3(Vec3::ZERO),
                color: linear(tint) * object.intensity * 2.2,
                range: object.range.max(0.5),
            }),
            _ => {
                let Some(mesh) = object.mesh_data() else { continue };
                let material = &object.material;
                let opacity = if live && object.shown.ready { object.shown.opacity } else { material.opacity };
                items.push(Item {
                    mesh,
                    world,
                    normal: normal_matrix(world),
                    base: linear(tint),
                    roughness: material.roughness,
                    metallic: material.metallic,
                    emissive: material.emissive,
                    opacity: opacity.clamp(0.02, 1.0),
                    texture: material.texture.clone(),
                    texture_scale: material.texture_scale,
                    texture_color: linear(material.texture_color),
                    stretch: Vec3::new(world.x_axis.truncate().length(), world.y_axis.truncate().length(), world.z_axis.truncate().length()),
                    id: object.id,
                    two_sided: object.shape.two_sided(),
                });
            }
        }
    }

    let mut color = vec![Vec3::ZERO; w * h];
    let mut zbuf = vec![f32::INFINITY; w * h];
    let mut ids = vec![0u32; w * h];
    for y in 0..h {
        for x in 0..w {
            let tone = if rig.ortho {
                1.0 - y as f32 / h as f32
            } else {
                let (_, dir) = rig.ray(x as f32 + 0.5, y as f32 + 0.5);
                (dir.y * 0.5 + 0.5).clamp(0.0, 1.0).powf(0.8)
            };
            color[y * w + x] = shader.sky_bottom.lerp(shader.sky_top, tone);
        }
    }

    let mut triangles = 0usize;
    let mut transparent: Vec<(f32, usize, Tri)> = Vec::new();
    if !options.wire {
        for (index, item) in items.iter().enumerate() {
            for chunk in item.mesh.indices.chunks_exact(3) {
                let corners = [chunk[0] as usize, chunk[1] as usize, chunk[2] as usize];
                let Some((tri, middle)) = make_tri(&rig, item, corners) else { continue };
                triangles += 1;
                if item.opacity < 0.995 {
                    transparent.push((middle, index, tri));
                    continue;
                }
                raster(&tri, rig.ortho, w, h, |x, y, depth, b| {
                    let i = y * w + x;
                    if depth >= zbuf[i] {
                        return;
                    }
                    zbuf[i] = depth;
                    ids[i] = item.id;
                    let pos = tri.pos[0] * b[0] + tri.pos[1] * b[1] + tri.pos[2] * b[2];
                    let mut n = (tri.nrm[0] * b[0] + tri.nrm[1] * b[1] + tri.nrm[2] * b[2]).normalize_or_zero();
                    if tri.flip {
                        n = -n;
                    }
                    let local = tri.loc[0] * b[0] + tri.loc[1] * b[1] + tri.loc[2] * b[2];
                    color[i] = shader.shade(item, pos, n, local);
                });
            }
        }
    }

    if options.grid {
        let fade_origin = scene.camera.target;
        for y in 0..h {
            for x in 0..w {
                let (origin, dir) = rig.ray(x as f32 + 0.5, y as f32 + 0.5);
                if dir.y.abs() < 1e-5 {
                    continue;
                }
                let t = -origin.y / dir.y;
                if t <= 0.0 {
                    continue;
                }
                let hit = origin + dir * t;
                let depth = -(hit - rig.eye).dot(rig.back);
                let i = y * w + x;
                if depth <= 0.1 || depth >= zbuf[i] {
                    continue;
                }
                let footprint = if rig.ortho { rig.distance / rig.focal } else { depth / rig.focal };
                let lines = |spacing: f32| {
                    let fx = (hit.x / spacing - (hit.x / spacing).round()).abs() * spacing;
                    let fz = (hit.z / spacing - (hit.z / spacing).round()).abs() * spacing;
                    (1.0 - fx.min(fz) / (footprint * 1.3)).clamp(0.0, 1.0)
                };
                let reach = ((hit.x - fade_origin.x).powi(2) + (hit.z - fade_origin.z).powi(2)).sqrt();
                let fade = (1.0 - reach / 45.0).clamp(0.0, 1.0).powi(2);
                let density = (1.0 - footprint * 2.0).clamp(0.0, 1.0);
                let strength = (lines(1.0) * 0.16 * density).max(lines(5.0) * 0.3) * fade;
                let axis_x = (1.0 - hit.z.abs() / (footprint * 1.6)).clamp(0.0, 1.0) * 0.9 * fade;
                let axis_z = (1.0 - hit.x.abs() / (footprint * 1.6)).clamp(0.0, 1.0) * 0.9 * fade;
                let mut c = color[i].lerp(GRID_TONE * GRID_TONE, strength);
                c = c.lerp(AXIS_X * AXIS_X, axis_x);
                c = c.lerp(AXIS_Z * AXIS_Z, axis_z);
                color[i] = c;
            }
        }
    }

    transparent.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, index, tri) in &transparent {
        let item = &items[*index];
        raster(tri, rig.ortho, w, h, |x, y, depth, b| {
            let i = y * w + x;
            if depth >= zbuf[i] {
                return;
            }
            let pos = tri.pos[0] * b[0] + tri.pos[1] * b[1] + tri.pos[2] * b[2];
            let mut n = (tri.nrm[0] * b[0] + tri.nrm[1] * b[1] + tri.nrm[2] * b[2]).normalize_or_zero();
            if tri.flip {
                n = -n;
            }
            let local = tri.loc[0] * b[0] + tri.loc[1] * b[1] + tri.loc[2] * b[2];
            let lit = shader.shade(item, pos, n, local);
            color[i] = color[i].lerp(lit, item.opacity);
        });
    }

    let mut outlined: Vec<u32> = Vec::new();
    if let Some(selected) = options.highlight {
        outlined.push(selected);
        outlined.extend(scene.descendants(selected));
    }

    if options.wire {
        let mut edges: HashMap<(u32, [i32; 3], [i32; 3]), ((f32, f32), (f32, f32), Vec3, u32)> = HashMap::new();
        let key = |p: Vec3| [(p.x * 400.0).round() as i32, (p.y * 400.0).round() as i32, (p.z * 400.0).round() as i32];
        for item in &items {
            for chunk in item.mesh.indices.chunks_exact(3) {
                let pos = [chunk[0], chunk[1], chunk[2]].map(|i| item.world.transform_point3(item.mesh.positions[i as usize]));
                let normal = (pos[1] - pos[0]).cross(pos[2] - pos[0]).normalize_or_zero();
                let screen = pos.map(|p| rig.project(p));
                triangles += 1;
                for e in 0..3 {
                    let n = (e + 1) % 3;
                    let (Some(a), Some(b)) = (screen[e], screen[n]) else { continue };
                    let (ka, kb) = (key(pos[e]), key(pos[n]));
                    let pair = if ka < kb { (item.id, ka, kb) } else { (item.id, kb, ka) };
                    let entry = edges.entry(pair).or_insert(((a.0, a.1), (b.0, b.1), normal, 0));
                    if entry.3 > 0 && entry.2.dot(normal) > 0.9999 {
                        entry.3 = 100;
                    } else {
                        entry.3 += 1;
                    }
                }
            }
        }
        for (key, (a, b, _, count)) in &edges {
            if *count >= 100 {
                continue;
            }
            let tone = if outlined.contains(&key.0) { ACCENT * ACCENT } else { Vec3::splat(0.012) };
            line(&mut color, w, h, *a, *b, tone);
        }
    } else if !outlined.is_empty() {
        let reach = (ss * 2) as i64;
        let accent = ACCENT * ACCENT;
        let mut marks: Vec<usize> = Vec::new();
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = y as usize * w + x as usize;
                if !outlined.contains(&ids[i]) || ids[i] == 0 {
                    continue;
                }
                let differs = |dx: i64, dy: i64| {
                    let (nx, ny) = (x + dx, y + dy);
                    nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 || !outlined.contains(&ids[ny as usize * w + nx as usize])
                };
                if differs(reach, 0) || differs(-reach, 0) || differs(0, reach) || differs(0, -reach) {
                    marks.push(i);
                }
            }
        }
        for i in marks {
            color[i] = accent;
        }
    }

    let mut rgba = vec![0u8; width * height * 4];
    let samples = (ss * ss) as f32;
    for y in 0..height {
        for x in 0..width {
            let mut sum = Vec3::ZERO;
            for sy in 0..ss {
                for sx in 0..ss {
                    sum += color[(y * ss + sy) * w + x * ss + sx];
                }
            }
            let c = sum / samples;
            let encode = |v: f32| (v.max(0.0).sqrt().min(1.0) * 255.0 + 0.5) as u8;
            let o = (y * width + x) * 4;
            rgba[o] = encode(c.x);
            rgba[o + 1] = encode(c.y);
            rgba[o + 2] = encode(c.z);
            rgba[o + 3] = 255;
        }
    }
    let ids = if ss == 1 { ids } else { Vec::new() };
    Output { width, height, rgba, ids, triangles }
}

pub fn encode_png(output: &Output) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, output.width as u32, output.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&output.rgba).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(data)
}
