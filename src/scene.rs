use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{f32::consts::TAU, fs, mem, path::PathBuf};

const HISTORY_LIMIT: usize = 50;
const TORUS_MAJOR: f32 = 0.35;
const TORUS_MINOR: f32 = 0.15;
const TORUS_RING: usize = 20;
const TORUS_TUBE: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Plane,
    Torus,
}

impl Shape {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cube => "Cube",
            Self::Sphere => "Sphere",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Cone",
            Self::Plane => "Plane",
            Self::Torus => "Torus",
        }
    }

    pub fn triangles(self) -> usize {
        match self {
            Self::Cube => 12,
            Self::Sphere => 288,
            Self::Cylinder => 76,
            Self::Cone => 38,
            Self::Plane => 2,
            Self::Torus => 400,
        }
    }
}

fn visible_by_default() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: u32,
    pub shape: Shape,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub color: [u8; 3],
    #[serde(default = "visible_by_default")]
    pub visible: bool,
}

pub struct Face {
    pub points: Vec<Vec3>,
    pub inside: Option<Vec3>,
    pub normals: Option<Vec<Vec3>>,
}

impl Object {
    pub fn name(&self) -> String {
        format!("{}.{:03}", self.shape.label(), self.id)
    }

    pub fn faces(&self) -> Vec<Face> {
        let [x, y, z] = self.rotation.to_array().map(f32::to_radians);
        let turn = Quat::from_euler(EulerRot::XYZ, x, y, z);
        let place = |p: Vec3| turn * (p * self.scale) + self.position;
        let tilt = |n: Vec3| (turn * (n / self.scale)).normalize_or_zero();
        mesh(self.shape)
            .into_iter()
            .map(|(face, smooth)| {
                let inside = reference(self.shape, &face).map(place);
                let normals = smooth.then(|| {
                    let middle = face.iter().sum::<Vec3>() / face.len() as f32;
                    face.iter().map(|p| tilt(surface_normal(self.shape, *p, middle))).collect()
                });
                Face { points: face.into_iter().map(place).collect(), inside, normals }
            })
            .collect()
    }
}

fn ring(step: usize, sides: usize, radius: f32, height: f32) -> Vec3 {
    let angle = step as f32 / sides as f32 * TAU;
    Vec3::new(angle.cos() * radius, height, angle.sin() * radius)
}

fn reference(shape: Shape, face: &[Vec3]) -> Option<Vec3> {
    match shape {
        Shape::Plane => None,
        Shape::Torus => {
            let middle = face.iter().sum::<Vec3>() / face.len() as f32;
            Some(Vec3::new(middle.x, 0.0, middle.z).normalize_or_zero() * TORUS_MAJOR)
        }
        _ => Some(Vec3::ZERO),
    }
}

fn surface_normal(shape: Shape, point: Vec3, middle: Vec3) -> Vec3 {
    match shape {
        Shape::Sphere => point.normalize_or_zero(),
        Shape::Cylinder => Vec3::new(point.x, 0.0, point.z).normalize_or_zero(),
        Shape::Cone => {
            let flat = Vec3::new(point.x, 0.0, point.z);
            let radial = if flat.length() > 1e-4 { flat } else { Vec3::new(middle.x, 0.0, middle.z) };
            (radial.normalize_or_zero() + Vec3::Y * 0.5).normalize_or_zero()
        }
        Shape::Torus => {
            let center = Vec3::new(point.x, 0.0, point.z).normalize_or_zero() * TORUS_MAJOR;
            (point - center).normalize_or_zero()
        }
        Shape::Cube | Shape::Plane => Vec3::Y,
    }
}

fn mesh(shape: Shape) -> Vec<(Vec<Vec3>, bool)> {
    match shape {
        Shape::Cube => [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .flat_map(|axis| [axis, -axis])
            .map(|n| {
                let side = Vec3::new(n.y, n.z, n.x);
                let up = n.cross(side);
                ([-side - up, side - up, side + up, up - side].map(|c| (n + c) * 0.5).to_vec(), false)
            })
            .collect(),
        Shape::Sphere => (0..10)
            .flat_map(|row| {
                (0..16).map(move |col| {
                    let at = |r: usize, c: usize| {
                        let tilt = r as f32 / 10.0 * TAU / 2.0;
                        ring(c, 16, tilt.sin() * 0.5, tilt.cos() * 0.5)
                    };
                    let mut face = vec![at(row, col), at(row, col + 1), at(row + 1, col + 1), at(row + 1, col)];
                    if row == 0 {
                        face.remove(1);
                    } else if row == 9 {
                        face.pop();
                    }
                    (face, true)
                })
            })
            .collect(),
        Shape::Cylinder => {
            let mut faces: Vec<(Vec<Vec3>, bool)> = (0..20)
                .map(|i| {
                    (vec![ring(i, 20, 0.5, -0.5), ring(i + 1, 20, 0.5, -0.5), ring(i + 1, 20, 0.5, 0.5), ring(i, 20, 0.5, 0.5)], true)
                })
                .collect();
            faces.extend([-0.5, 0.5].map(|h| ((0..20).map(|i| ring(i, 20, 0.5, h)).collect::<Vec<Vec3>>(), false)));
            faces
        }
        Shape::Cone => {
            let mut faces: Vec<(Vec<Vec3>, bool)> = (0..20)
                .map(|i| (vec![ring(i, 20, 0.5, -0.5), ring(i + 1, 20, 0.5, -0.5), Vec3::new(0.0, 0.5, 0.0)], true))
                .collect();
            faces.push(((0..20).map(|i| ring(i, 20, 0.5, -0.5)).collect(), false));
            faces
        }
        Shape::Plane => vec![(
            vec![
                Vec3::new(-0.5, 0.0, -0.5),
                Vec3::new(0.5, 0.0, -0.5),
                Vec3::new(0.5, 0.0, 0.5),
                Vec3::new(-0.5, 0.0, 0.5),
            ],
            false,
        )],
        Shape::Torus => (0..TORUS_RING)
            .flat_map(|u| {
                (0..TORUS_TUBE).map(move |v| {
                    let at = |a: usize, b: usize| {
                        let around = a as f32 / TORUS_RING as f32 * TAU;
                        let tube = b as f32 / TORUS_TUBE as f32 * TAU;
                        let reach = TORUS_MAJOR + TORUS_MINOR * tube.cos();
                        Vec3::new(reach * around.cos(), TORUS_MINOR * tube.sin(), reach * around.sin())
                    };
                    (vec![at(u, v), at(u + 1, v), at(u + 1, v + 1), at(u, v + 1)], true)
                })
            })
            .collect(),
    }
}

#[derive(Default)]
pub struct Scene {
    pub objects: Vec<Object>,
    history: Vec<Vec<Object>>,
    future: Vec<Vec<Object>>,
    file: PathBuf,
}

impl Scene {
    pub fn load(file: PathBuf) -> Self {
        let objects = fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok());
        let mut scene = Self { objects: Vec::new(), history: Vec::new(), future: Vec::new(), file };
        match objects {
            Some(saved) => scene.objects = saved,
            None => {
                scene.add(Shape::Cube);
            }
        }
        scene
    }

    pub fn save(&self) -> bool {
        let temp = self.file.with_extension("tmp");
        serde_json::to_vec(&self.objects)
            .ok()
            .is_some_and(|data| fs::write(&temp, data).and_then(|_| fs::rename(&temp, &self.file)).is_ok())
    }

    pub fn remember(&mut self, snapshot: Vec<Object>) {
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
            let current = mem::replace(&mut self.objects, previous);
            self.future.push(current);
            self.save();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            let current = mem::replace(&mut self.objects, next);
            self.history.push(current);
            self.save();
        }
    }

    fn next_id(&self) -> u32 {
        self.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1
    }

    pub fn add(&mut self, shape: Shape) -> u32 {
        self.checkpoint();
        let id = self.next_id();
        self.objects.push(Object {
            id,
            shape,
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            color: [196, 150, 106],
            visible: true,
        });
        self.save();
        id
    }

    pub fn duplicate(&mut self, id: u32) -> Option<u32> {
        let source = self.get(id)?.clone();
        self.checkpoint();
        let copy = self.next_id();
        self.objects.push(Object { id: copy, position: source.position + Vec3::new(0.5, 0.0, 0.5), ..source });
        self.save();
        Some(copy)
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn delete(&mut self, id: u32) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        self.checkpoint();
        self.objects.retain(|o| o.id != id);
        self.save();
        true
    }
}
