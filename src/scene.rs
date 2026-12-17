use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, PI, TAU},
    fs, mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

const HISTORY_LIMIT: usize = 60;
const TORUS_MAJOR: f32 = 0.35;
const TORUS_MINOR: f32 = 0.15;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Group,
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Plane,
    Torus,
    Capsule,
    Pyramid,
    Wedge,
    Ramp,
    Stairs,
    Ring,
    Hemisphere,
    Custom,
    Light,
}

pub const PRIMITIVES: [Shape; 13] = [
    Shape::Cube,
    Shape::Sphere,
    Shape::Cylinder,
    Shape::Cone,
    Shape::Plane,
    Shape::Torus,
    Shape::Capsule,
    Shape::Pyramid,
    Shape::Wedge,
    Shape::Ramp,
    Shape::Stairs,
    Shape::Ring,
    Shape::Hemisphere,
];

impl Shape {
    pub fn label(self) -> &'static str {
        match self {
            Self::Group => "Group",
            Self::Cube => "Cube",
            Self::Sphere => "Sphere",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Cone",
            Self::Plane => "Plane",
            Self::Torus => "Torus",
            Self::Capsule => "Capsule",
            Self::Pyramid => "Pyramid",
            Self::Wedge => "Wedge",
            Self::Ramp => "Ramp",
            Self::Stairs => "Stairs",
            Self::Ring => "Ring",
            Self::Hemisphere => "Hemisphere",
            Self::Custom => "Mesh",
            Self::Light => "Light",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Group => "group",
            Self::Cube => "box",
            Self::Sphere => "circle",
            Self::Cylinder => "cylinder",
            Self::Cone => "cone",
            Self::Plane => "square",
            Self::Torus => "torus",
            Self::Capsule => "pill",
            Self::Pyramid => "pyramid",
            Self::Wedge => "triangle-right",
            Self::Ramp => "trending-up",
            Self::Stairs => "chart-no-axes-column-increasing",
            Self::Ring => "circle-dot",
            Self::Hemisphere => "contrast",
            Self::Custom => "layers",
            Self::Light => "lightbulb",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let key = text.trim().to_lowercase().replace([' ', '-'], "_");
        Some(match key.as_str() {
            "cube" | "box" => Self::Cube,
            "sphere" | "ball" => Self::Sphere,
            "cylinder" => Self::Cylinder,
            "cone" => Self::Cone,
            "plane" | "quad" | "floor" => Self::Plane,
            "torus" | "donut" => Self::Torus,
            "capsule" | "pill" => Self::Capsule,
            "pyramid" => Self::Pyramid,
            "wedge" => Self::Wedge,
            "ramp" => Self::Ramp,
            "stairs" | "steps" | "staircase" => Self::Stairs,
            "ring" | "washer" => Self::Ring,
            "hemisphere" | "dome" => Self::Hemisphere,
            "group" | "empty" => Self::Group,
            _ => return None,
        })
    }

    pub fn two_sided(self) -> bool {
        matches!(self, Self::Plane | Self::Custom)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: f32,
    pub opacity: f32,
    pub texture: Option<String>,
    pub texture_scale: f32,
    pub texture_color: [u8; 3],
}

impl Default for Material {
    fn default() -> Self {
        Self {
            roughness: 0.6,
            metallic: 0.0,
            emissive: 0.0,
            opacity: 1.0,
            texture: None,
            texture_scale: 2.0,
            texture_color: [40, 40, 44],
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct MeshData {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

pub struct Part {
    pub name: String,
    pub mesh: MeshData,
    pub color: [u8; 3],
    pub material: Material,
}

#[derive(Clone, Default)]
pub struct Shown {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub color: [f32; 3],
    pub opacity: f32,
    pub ready: bool,
    pub spawn: bool,
    pub slow: f32,
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

fn ten() -> f32 {
    10.0
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    pub shape: Shape,
    #[serde(default)]
    pub parent: Option<u32>,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub color: [u8; 3],
    #[serde(default)]
    pub material: Material,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "one")]
    pub intensity: f32,
    #[serde(default = "ten")]
    pub range: f32,
    #[serde(default)]
    pub mesh: Option<Arc<MeshData>>,
    #[serde(skip)]
    pub shown: Shown,
}

fn euler_matrix(position: Vec3, rotation: Vec3, scale: Vec3) -> Mat4 {
    let [x, y, z] = rotation.to_array().map(f32::to_radians);
    Mat4::from_scale_rotation_translation(scale, Quat::from_euler(EulerRot::XYZ, x, y, z), position)
}

impl Object {
    pub fn matrix(&self, use_shown: bool) -> Mat4 {
        if use_shown && self.shown.ready {
            euler_matrix(self.shown.position, self.shown.rotation, self.shown.scale)
        } else {
            euler_matrix(self.position, self.rotation, self.scale)
        }
    }

    pub fn mesh_data(&self) -> Option<Arc<MeshData>> {
        match self.shape {
            Shape::Group | Shape::Light => None,
            Shape::Custom => self.mesh.clone(),
            shape => Some(builtin(shape)),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov: f32,
    pub ortho: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: Vec3::ZERO, yaw: 0.7, pitch: 0.5, distance: 8.0, fov: 45.0, ortho: false }
    }
}

impl Camera {
    pub fn back(&self) -> Vec3 {
        Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos())
    }

    pub fn position(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    pub fn look_from(&mut self, position: Vec3) {
        let offset = position - self.target;
        let length = offset.length().max(0.05);
        self.distance = length;
        self.pitch = (offset.y / length).clamp(-1.0, 1.0).asin().clamp(-1.5, 1.5);
        self.yaw = offset.x.atan2(offset.z);
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Environment {
    pub sky_top: [u8; 3],
    pub sky_bottom: [u8; 3],
    pub sun_direction: Vec3,
    pub sun_color: [u8; 3],
    pub sun_intensity: f32,
    pub ambient: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            sky_top: [58, 70, 92],
            sky_bottom: [132, 142, 156],
            sun_direction: Vec3::new(-0.45, -0.8, -0.4),
            sun_color: [255, 244, 229],
            sun_intensity: 1.0,
            ambient: 0.55,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Project {
    objects: Vec<Object>,
    #[serde(default)]
    environment: Environment,
    #[serde(default)]
    camera: Camera,
}

#[derive(Clone)]
struct Snapshot {
    objects: Vec<Object>,
    environment: Environment,
}

#[derive(Default)]
pub struct Scene {
    pub objects: Vec<Object>,
    pub environment: Environment,
    pub camera: Camera,
    pub selected: Option<u32>,
    pub name: String,
    pub batching: bool,
    history: Vec<Snapshot>,
    future: Vec<Snapshot>,
    file: PathBuf,
}

struct Builder {
    mesh: MeshData,
}

fn clean(corners: &[(Vec3, Vec3)]) -> Vec<(Vec3, Vec3)> {
    let mut list: Vec<(Vec3, Vec3)> = Vec::new();
    for corner in corners {
        if list.last().is_none_or(|last| last.0.distance(corner.0) > 1e-5) {
            list.push(*corner);
        }
    }
    if list.len() > 1 && list[0].0.distance(list[list.len() - 1].0) <= 1e-5 {
        list.pop();
    }
    list
}

impl Builder {
    fn new() -> Self {
        Self { mesh: MeshData::default() }
    }

    fn triangle(&mut self, points: [Vec3; 3], normals: [Vec3; 3]) {
        let base = self.mesh.positions.len() as u32;
        for i in 0..3 {
            self.mesh.positions.push(points[i]);
            self.mesh.normals.push(normals[i]);
        }
        self.mesh.indices.extend([base, base + 1, base + 2]);
    }

    fn flat(&mut self, polygon: &[Vec3], inside: Option<Vec3>) {
        let mut ordered = polygon.to_vec();
        if ordered.len() < 3 {
            return;
        }
        let mut normal = (ordered[1] - ordered[0]).cross(ordered[2] - ordered[0]).normalize_or_zero();
        if let Some(inside) = inside {
            let middle = ordered.iter().sum::<Vec3>() / ordered.len() as f32;
            if normal.dot(middle - inside) < 0.0 {
                ordered.reverse();
                normal = -normal;
            }
        }
        for i in 1..ordered.len() - 1 {
            self.triangle([ordered[0], ordered[i], ordered[i + 1]], [normal; 3]);
        }
    }

    fn smooth(&mut self, corners: &[(Vec3, Vec3)]) {
        let mut list = clean(corners);
        if list.len() < 3 {
            return;
        }
        let geometric = (list[1].0 - list[0].0).cross(list[2].0 - list[0].0);
        let average: Vec3 = list.iter().map(|c| c.1).sum();
        if geometric.dot(average) < 0.0 {
            list.reverse();
        }
        for i in 1..list.len() - 1 {
            self.triangle([list[0].0, list[i].0, list[i + 1].0], [list[0].1, list[i].1, list[i + 1].1]);
        }
    }

    fn boxed(&mut self, min: Vec3, max: Vec3) {
        let inside = Some((min + max) * 0.5);
        let c = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { max.x } else { min.x }, if y { max.y } else { min.y }, if z { max.z } else { min.z })
        };
        let faces = [
            [c(false, false, false), c(false, true, false), c(false, true, true), c(false, false, true)],
            [c(true, false, false), c(true, true, false), c(true, true, true), c(true, false, true)],
            [c(false, false, false), c(true, false, false), c(true, false, true), c(false, false, true)],
            [c(false, true, false), c(true, true, false), c(true, true, true), c(false, true, true)],
            [c(false, false, false), c(true, false, false), c(true, true, false), c(false, true, false)],
            [c(false, false, true), c(true, false, true), c(true, true, true), c(false, true, true)],
        ];
        for face in faces {
            self.flat(&face, inside);
        }
    }

    fn disc(&mut self, y: f32, radius: f32, cols: usize) {
        let points: Vec<Vec3> = (0..cols).map(|i| ring(i, cols, radius, y)).collect();
        self.flat(&points, Some(Vec3::ZERO));
    }

    fn lathe(&mut self, profile: &[(f32, f32, f32, f32)], cols: usize) {
        for pair in profile.windows(2) {
            let ((r0, y0, nr0, ny0), (r1, y1, nr1, ny1)) = (pair[0], pair[1]);
            for col in 0..cols {
                let a = col as f32 / cols as f32 * TAU;
                let c = (col + 1) as f32 / cols as f32 * TAU;
                let point = |r: f32, y: f32, angle: f32| Vec3::new(r * angle.cos(), y, r * angle.sin());
                let normal = |nr: f32, ny: f32, angle: f32| Vec3::new(nr * angle.cos(), ny, nr * angle.sin());
                self.smooth(&[
                    (point(r0, y0, a), normal(nr0, ny0, a)),
                    (point(r0, y0, c), normal(nr0, ny0, c)),
                    (point(r1, y1, c), normal(nr1, ny1, c)),
                    (point(r1, y1, a), normal(nr1, ny1, a)),
                ]);
            }
        }
    }

    fn prism(&mut self, profile: [(f32, f32); 3]) {
        let front: Vec<Vec3> = profile.iter().map(|(x, y)| Vec3::new(*x, *y, 0.5)).collect();
        let back: Vec<Vec3> = profile.iter().map(|(x, y)| Vec3::new(*x, *y, -0.5)).collect();
        let inside = Some(front.iter().chain(back.iter()).sum::<Vec3>() / 6.0);
        self.flat(&front, inside);
        self.flat(&back, inside);
        for i in 0..3 {
            let j = (i + 1) % 3;
            self.flat(&[front[i], front[j], back[j], back[i]], inside);
        }
    }
}

fn ring(step: usize, sides: usize, radius: f32, height: f32) -> Vec3 {
    let angle = step as f32 / sides as f32 * TAU;
    Vec3::new(angle.cos() * radius, height, angle.sin() * radius)
}

fn generate(shape: Shape) -> MeshData {
    let mut b = Builder::new();
    match shape {
        Shape::Cube => b.boxed(Vec3::splat(-0.5), Vec3::splat(0.5)),
        Shape::Sphere => {
            let profile: Vec<_> = (0..=14)
                .map(|i| {
                    let a = i as f32 / 14.0 * PI;
                    (a.sin() * 0.5, a.cos() * 0.5, a.sin(), a.cos())
                })
                .collect();
            b.lathe(&profile, 28);
        }
        Shape::Hemisphere => {
            let profile: Vec<_> = (0..=8)
                .map(|i| {
                    let a = i as f32 / 8.0 * FRAC_PI_2;
                    (a.sin() * 0.5, a.cos() * 0.5 - 0.25, a.sin(), a.cos())
                })
                .collect();
            b.lathe(&profile, 28);
            b.disc(-0.25, 0.5, 28);
        }
        Shape::Cylinder => {
            b.lathe(&[(0.5, 0.5, 1.0, 0.0), (0.5, -0.5, 1.0, 0.0)], 28);
            b.disc(0.5, 0.5, 28);
            b.disc(-0.5, 0.5, 28);
        }
        Shape::Cone => {
            b.lathe(&[(0.0, 0.5, 0.894, 0.447), (0.5, -0.5, 0.894, 0.447)], 28);
            b.disc(-0.5, 0.5, 28);
        }
        Shape::Capsule => {
            let mut profile = Vec::new();
            for i in 0..=6 {
                let a = i as f32 / 6.0 * FRAC_PI_2;
                profile.push((a.sin() * 0.25, 0.25 + a.cos() * 0.25, a.sin(), a.cos()));
            }
            for i in 0..=6 {
                let a = FRAC_PI_2 + i as f32 / 6.0 * FRAC_PI_2;
                profile.push((a.sin() * 0.25, -0.25 + a.cos() * 0.25, a.sin(), a.cos()));
            }
            b.lathe(&profile, 24);
        }
        Shape::Plane => b.flat(
            &[Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 0.0, -0.5), Vec3::new(0.5, 0.0, 0.5), Vec3::new(-0.5, 0.0, 0.5)],
            None,
        ),
        Shape::Torus => {
            let (rings, tubes) = (28usize, 12usize);
            for u in 0..rings {
                for v in 0..tubes {
                    let at = |a: usize, c: usize| {
                        let around = a as f32 / rings as f32 * TAU;
                        let tube = c as f32 / tubes as f32 * TAU;
                        let reach = TORUS_MAJOR + TORUS_MINOR * tube.cos();
                        let p = Vec3::new(reach * around.cos(), TORUS_MINOR * tube.sin(), reach * around.sin());
                        let center = Vec3::new(TORUS_MAJOR * around.cos(), 0.0, TORUS_MAJOR * around.sin());
                        (p, (p - center).normalize_or_zero())
                    };
                    b.smooth(&[at(u, v), at(u + 1, v), at(u + 1, v + 1), at(u, v + 1)]);
                }
            }
        }
        Shape::Pyramid => {
            let apex = Vec3::new(0.0, 0.5, 0.0);
            let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(x, z)| Vec3::new(x, -0.5, z));
            let inside = Some(Vec3::new(0.0, -0.2, 0.0));
            for i in 0..4 {
                b.flat(&[corners[i], corners[(i + 1) % 4], apex], inside);
            }
            b.flat(&corners, inside);
        }
        Shape::Wedge => b.prism([(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5)]),
        Shape::Ramp => b.prism([(-0.5, -0.25), (0.5, -0.25), (0.5, 0.25)]),
        Shape::Stairs => {
            for k in 0..5 {
                let x0 = -0.5 + k as f32 * 0.2;
                b.boxed(Vec3::new(x0, -0.5, -0.5), Vec3::new(x0 + 0.2, -0.5 + (k + 1) as f32 * 0.2, 0.5));
            }
        }
        Shape::Ring => {
            let (outer, inner, half, cols) = (0.5f32, 0.3f32, 0.08f32, 36usize);
            for i in 0..cols {
                let a = i as f32 / cols as f32 * TAU;
                let c = (i + 1) as f32 / cols as f32 * TAU;
                let rim = |angle: f32, y: f32| Vec3::new(angle.cos() * outer, y, angle.sin() * outer);
                let hole = |angle: f32, y: f32| Vec3::new(angle.cos() * inner, y, angle.sin() * inner);
                let radial = |angle: f32| Vec3::new(angle.cos(), 0.0, angle.sin());
                for y in [half, -half] {
                    let face = [rim(a, y), rim(c, y), hole(c, y), hole(a, y)];
                    let middle = face.iter().sum::<Vec3>() / 4.0;
                    b.flat(&face, Some(Vec3::new(middle.x, 0.0, middle.z)));
                }
                b.smooth(&[(rim(a, half), radial(a)), (rim(c, half), radial(c)), (rim(c, -half), radial(c)), (rim(a, -half), radial(a))]);
                b.smooth(&[(hole(a, half), -radial(a)), (hole(c, half), -radial(c)), (hole(c, -half), -radial(c)), (hole(a, -half), -radial(a))]);
            }
        }
        Shape::Group | Shape::Light | Shape::Custom => {}
    }
    b.mesh
}

fn builtin(shape: Shape) -> Arc<MeshData> {
    static CACHE: OnceLock<Mutex<HashMap<Shape, Arc<MeshData>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(shape).or_insert_with(|| Arc::new(generate(shape))).clone()
}

impl Scene {
    pub fn load(file: PathBuf) -> Self {
        let mut scene = Self { file, ..Self::default() };
        let data = fs::read(&scene.file).ok();
        let project = data.as_deref().and_then(|d| serde_json::from_slice::<Project>(d).ok());
        if let Some(project) = project {
            scene.objects = project.objects;
            scene.environment = project.environment;
            scene.camera = project.camera;
        } else if let Some(objects) = data.as_deref().and_then(|d| serde_json::from_slice::<Vec<Object>>(d).ok()) {
            scene.objects = objects;
        } else {
            scene.add(Shape::Cube);
        }
        scene.ensure_names();
        scene
    }

    fn ensure_names(&mut self) {
        let missing: Vec<u32> = self.objects.iter().filter(|o| o.name.is_empty()).map(|o| o.id).collect();
        for id in missing {
            let base = self.get(id).map(|o| o.shape.label()).unwrap_or("Object");
            let name = self.unique_name(base);
            if let Some(object) = self.get_mut(id) {
                object.name = name;
            }
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.file.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    fn project(&self) -> Project {
        Project { objects: self.objects.clone(), environment: self.environment.clone(), camera: self.camera.clone() }
    }

    pub fn write_to(&self, path: &Path) -> bool {
        let temp = path.with_extension("tmp");
        serde_json::to_vec(&self.project())
            .ok()
            .is_some_and(|data| fs::write(&temp, data).and_then(|_| fs::rename(&temp, path)).is_ok())
    }

    pub fn save(&self) -> bool {
        self.write_to(&self.file)
    }

    pub fn open_from(&mut self, path: &Path) -> Result<(), String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let project = serde_json::from_slice::<Project>(&data).map_err(|e| e.to_string())?;
        self.checkpoint();
        self.objects = project.objects;
        self.environment = project.environment;
        self.camera = project.camera;
        self.selected = None;
        self.ensure_names();
        self.save();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.checkpoint();
        self.objects.clear();
        self.selected = None;
        self.save();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { objects: self.objects.clone(), environment: self.environment.clone() }
    }

    pub fn remember(&mut self, objects: Vec<Object>) {
        if self.batching {
            return;
        }
        let snapshot = Snapshot { objects, environment: self.environment.clone() };
        self.history.push(snapshot);
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.future.clear();
    }

    pub fn checkpoint(&mut self) {
        self.remember(self.objects.clone());
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.history.pop() {
            let current = mem::replace(&mut self.objects, previous.objects);
            let environment = mem::replace(&mut self.environment, previous.environment);
            self.future.push(Snapshot { objects: current, environment });
            self.save();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            let current = mem::replace(&mut self.objects, next.objects);
            let environment = mem::replace(&mut self.environment, next.environment);
            self.history.push(Snapshot { objects: current, environment });
            self.save();
        }
    }

    pub fn checkpoint_all(&mut self) {
        let snapshot = self.snapshot();
        if !self.batching {
            self.history.push(snapshot);
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
            self.future.clear();
        }
    }

    fn next_id(&self) -> u32 {
        self.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1
    }

    pub fn unique_name(&self, base: &str) -> String {
        if !self.objects.iter().any(|o| o.name == base) {
            return base.to_string();
        }
        (1..)
            .map(|n| format!("{base}.{n:03}"))
            .find(|candidate| !self.objects.iter().any(|o| o.name == *candidate))
            .unwrap_or_default()
    }

    pub fn find(&self, query: &str) -> Option<u32> {
        let trimmed = query.trim();
        self.objects
            .iter()
            .find(|o| o.name == trimmed)
            .or_else(|| self.objects.iter().find(|o| o.name.eq_ignore_ascii_case(trimmed)))
            .map(|o| o.id)
    }

    fn push(&mut self, mut object: Object) -> u32 {
        object.shown = Shown { spawn: true, ..Shown::default() };
        let id = object.id;
        self.objects.push(object);
        id
    }

    pub fn add(&mut self, shape: Shape) -> u32 {
        self.checkpoint();
        let id = self.next_id();
        let name = self.unique_name(shape.label());
        let color = if shape == Shape::Light { [255, 236, 200] } else { [196, 150, 106] };
        let object = Object {
            id,
            name,
            shape,
            parent: None,
            position: if shape == Shape::Light { Vec3::new(0.0, 3.0, 0.0) } else { Vec3::ZERO },
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            color,
            material: Material::default(),
            visible: true,
            locked: false,
            intensity: 1.0,
            range: 10.0,
            mesh: None,
            shown: Shown::default(),
        };
        self.push(object);
        self.save();
        id
    }

    pub fn add_imported(&mut self, label: &str, parts: Vec<Part>, scale: f32) -> u32 {
        self.checkpoint();
        let group = self.add_quiet(Shape::Group, label);
        for part in parts {
            let id = self.next_id();
            let mut mesh = part.mesh;
            for position in &mut mesh.positions {
                *position *= scale;
            }
            let name = self.unique_name(&part.name);
            self.push(Object {
                id,
                name,
                shape: Shape::Custom,
                parent: Some(group),
                position: Vec3::ZERO,
                rotation: Vec3::ZERO,
                scale: Vec3::ONE,
                color: part.color,
                material: part.material,
                visible: true,
                locked: false,
                intensity: 1.0,
                range: 10.0,
                mesh: Some(Arc::new(mesh)),
                shown: Shown::default(),
            });
        }
        self.save();
        group
    }

    fn add_quiet(&mut self, shape: Shape, name: &str) -> u32 {
        let id = self.next_id();
        let name = self.unique_name(name);
        self.push(Object {
            id,
            name,
            shape,
            parent: None,
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            color: [196, 150, 106],
            material: Material::default(),
            visible: true,
            locked: false,
            intensity: 1.0,
            range: 10.0,
            mesh: None,
            shown: Shown::default(),
        })
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn children(&self, id: u32) -> Vec<u32> {
        self.objects.iter().filter(|o| o.parent == Some(id)).map(|o| o.id).collect()
    }

    pub fn descendants(&self, id: u32) -> Vec<u32> {
        let mut found = Vec::new();
        let mut stack = self.children(id);
        while let Some(current) = stack.pop() {
            if found.contains(&current) || found.len() > 4096 {
                continue;
            }
            found.push(current);
            stack.extend(self.children(current));
        }
        found
    }

    pub fn is_inside(&self, id: u32, ancestor: u32) -> bool {
        id == ancestor || self.descendants(ancestor).contains(&id)
    }

    pub fn is_visible(&self, id: u32) -> bool {
        let mut current = Some(id);
        for _ in 0..32 {
            let Some(object) = current.and_then(|c| self.get(c)) else { return true };
            if !object.visible {
                return false;
            }
            current = object.parent;
        }
        true
    }

    pub fn world(&self, id: u32, use_shown: bool) -> Mat4 {
        let mut chain = Vec::new();
        let mut current = Some(id);
        while let Some(c) = current {
            if chain.len() > 32 {
                break;
            }
            match self.get(c) {
                Some(object) => {
                    chain.push(object);
                    current = object.parent;
                }
                None => break,
            }
        }
        chain.iter().rev().fold(Mat4::IDENTITY, |matrix, object| matrix * object.matrix(use_shown))
    }

    pub fn parent_world(&self, id: u32, use_shown: bool) -> Mat4 {
        self.get(id).and_then(|o| o.parent).map_or(Mat4::IDENTITY, |p| self.world(p, use_shown))
    }

    pub fn world_position(&self, id: u32, use_shown: bool) -> Vec3 {
        self.world(id, use_shown).transform_point3(Vec3::ZERO)
    }

    pub fn set_parent(&mut self, id: u32, parent: Option<u32>) -> Result<(), String> {
        if self.get(id).is_none() {
            return Err("No such object".into());
        }
        if let Some(parent) = parent {
            if self.get(parent).is_none() {
                return Err("No such parent".into());
            }
            if self.is_inside(parent, id) {
                return Err("An object cannot be its own parent or a child of its descendant".into());
            }
        }
        let world = self.world(id, false);
        let parent_world = parent.map_or(Mat4::IDENTITY, |p| self.world(p, false));
        let local = parent_world.inverse() * world;
        let (scale, rotation, position) = local.to_scale_rotation_translation();
        let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
        if let Some(object) = self.get_mut(id) {
            object.parent = parent;
            object.position = position;
            object.rotation = Vec3::new(x, y, z).to_array().map(f32::to_degrees).into();
            object.scale = scale.max(Vec3::splat(0.01));
            object.shown.slow = 0.6;
        }
        Ok(())
    }

    pub fn group(&mut self, ids: &[u32], name: Option<String>) -> Result<u32, String> {
        if ids.is_empty() || ids.iter().any(|id| self.get(*id).is_none()) {
            return Err("group_objects needs existing objects".into());
        }
        self.checkpoint();
        let center = ids.iter().map(|id| self.world_position(*id, false)).sum::<Vec3>() / ids.len() as f32;
        let shared = self.get(ids[0]).and_then(|o| o.parent).filter(|p| ids.iter().all(|id| self.get(*id).is_some_and(|o| o.parent == Some(*p))));
        let label = name.unwrap_or_else(|| "Group".to_string());
        let group = self.add_quiet(Shape::Group, &label);
        if let Some(parent) = shared {
            self.set_parent(group, Some(parent))?;
        }
        let parent_inverse = self.parent_world(group, false).inverse();
        let local = parent_inverse.transform_point3(center);
        if let Some(object) = self.get_mut(group) {
            object.position = local;
        }
        for id in ids {
            self.set_parent(*id, Some(group))?;
        }
        self.save();
        Ok(group)
    }

    pub fn ungroup(&mut self, id: u32) -> Result<(), String> {
        let parent = self.get(id).ok_or("No such object")?.parent;
        self.checkpoint();
        for child in self.children(id) {
            self.set_parent(child, parent)?;
        }
        self.objects.retain(|o| o.id != id);
        if self.selected == Some(id) {
            self.selected = None;
        }
        self.save();
        Ok(())
    }

    pub fn duplicate(&mut self, id: u32, name: Option<String>) -> Option<u32> {
        self.get(id)?;
        self.checkpoint();
        let mut family = vec![id];
        family.extend(self.descendants(id));
        let mut map: HashMap<u32, u32> = HashMap::new();
        let mut next = self.next_id();
        for old in &family {
            map.insert(*old, next);
            next += 1;
        }
        for old in &family {
            let Some(source) = self.get(*old).cloned() else { continue };
            let mut copy = source.clone();
            copy.id = map[old];
            copy.parent = if *old == id { source.parent } else { source.parent.and_then(|p| map.get(&p).copied()) };
            copy.name = if *old == id {
                name.clone().map(|n| self.unique_name(&n)).unwrap_or_else(|| self.unique_name(&source.name))
            } else {
                self.unique_name(&source.name)
            };
            if *old == id {
                copy.position += Vec3::new(0.5, 0.0, 0.5);
            }
            self.push(copy);
        }
        self.save();
        map.get(&id).copied()
    }

    pub fn delete(&mut self, id: u32) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        self.checkpoint();
        let mut doomed = self.descendants(id);
        doomed.push(id);
        self.objects.retain(|o| !doomed.contains(&o.id));
        if self.selected.is_some_and(|s| doomed.contains(&s)) {
            self.selected = None;
        }
        self.save();
        true
    }

    pub fn rename(&mut self, id: u32, name: &str) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Name cannot be empty".into());
        }
        if let Some(existing) = self.find(trimmed) {
            if existing != id {
                let unique = self.unique_name(trimmed);
                return self.rename_exact(id, unique);
            }
        }
        self.rename_exact(id, trimmed.to_string())
    }

    fn rename_exact(&mut self, id: u32, name: String) -> Result<(), String> {
        let object = self.get_mut(id).ok_or("No such object")?;
        object.name = name;
        Ok(())
    }

    pub fn bounds(&self, id: u32) -> Option<(Vec3, Vec3)> {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let mut any = false;
        let mut stack = vec![id];
        let mut guard = 0;
        while let Some(current) = stack.pop() {
            guard += 1;
            if guard > 4096 {
                break;
            }
            let Some(object) = self.get(current) else { continue };
            stack.extend(self.children(current));
            let world = self.world(current, false);
            match object.shape {
                Shape::Group => {}
                Shape::Light => {
                    let p = world.transform_point3(Vec3::ZERO);
                    min = min.min(p);
                    max = max.max(p);
                    any = true;
                }
                _ => {
                    if let Some(mesh) = object.mesh_data() {
                        for position in &mesh.positions {
                            let p = world.transform_point3(*position);
                            min = min.min(p);
                            max = max.max(p);
                            any = true;
                        }
                    }
                }
            }
        }
        any.then_some((min, max))
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let mut busy = false;
        for object in &mut self.objects {
            let color = object.color.map(f32::from);
            if !object.shown.ready {
                let spawn = object.shown.spawn;
                object.shown = Shown {
                    position: object.position,
                    rotation: object.rotation,
                    scale: if spawn { Vec3::splat(0.001) } else { object.scale },
                    color,
                    opacity: object.material.opacity,
                    ready: true,
                    spawn: false,
                    slow: if spawn { 0.9 } else { 0.0 },
                };
                busy = true;
                continue;
            }
            let rate = if object.shown.slow > 0.0 { 8.0 } else { 45.0 };
            object.shown.slow = (object.shown.slow - dt).max(0.0);
            let k = 1.0 - (-rate * dt.clamp(0.0, 0.1)).exp();
            let shown = &mut object.shown;
            shown.position += (object.position - shown.position) * k;
            shown.rotation += (object.rotation - shown.rotation) * k;
            shown.scale += (object.scale - shown.scale) * k;
            shown.opacity += (object.material.opacity - shown.opacity) * k;
            for i in 0..3 {
                shown.color[i] += (color[i] - shown.color[i]) * k;
            }
            let close = (object.position - shown.position).abs().max_element() < 0.0004
                && (object.rotation - shown.rotation).abs().max_element() < 0.01
                && (object.scale - shown.scale).abs().max_element() < 0.0004
                && (object.material.opacity - shown.opacity).abs() < 0.002
                && (0..3).all(|i| (color[i] - shown.color[i]).abs() < 0.4);
            if close {
                shown.position = object.position;
                shown.rotation = object.rotation;
                shown.scale = object.scale;
                shown.opacity = object.material.opacity;
                shown.color = color;
            } else {
                busy = true;
            }
        }
        busy
    }
}

pub fn normal_matrix(world: Mat4) -> Mat3 {
    Mat3::from_mat4(world).inverse().transpose()
}
