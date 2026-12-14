use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{f32::consts::TAU, fs, path::PathBuf};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Cube,
    Sphere,
    Cylinder,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: u32,
    pub shape: Shape,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub color: [u8; 3],
}

impl Object {
    pub fn faces(&self) -> Vec<Vec<Vec3>> {
        let [x, y, z] = self.rotation.to_array().map(f32::to_radians);
        let turn = Quat::from_euler(EulerRot::XYZ, x, y, z);
        mesh(self.shape)
            .into_iter()
            .map(|face| face.into_iter().map(|p| turn * (p * self.scale) + self.position).collect())
            .collect()
    }
}

fn ring(step: usize, sides: usize, radius: f32, height: f32) -> Vec3 {
    let angle = step as f32 / sides as f32 * TAU;
    Vec3::new(angle.cos() * radius, height, angle.sin() * radius)
}

fn mesh(shape: Shape) -> Vec<Vec<Vec3>> {
    match shape {
        Shape::Cube => [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .flat_map(|axis| [axis, -axis])
            .map(|n| {
                let side = Vec3::new(n.y, n.z, n.x);
                let up = n.cross(side);
                [-side - up, side - up, side + up, up - side].map(|c| (n + c) * 0.5).to_vec()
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
                    face
                })
            })
            .collect(),
        Shape::Cylinder => {
            let mut faces: Vec<Vec<Vec3>> = (0..20)
                .map(|i| vec![ring(i, 20, 0.5, -0.5), ring(i + 1, 20, 0.5, -0.5), ring(i + 1, 20, 0.5, 0.5), ring(i, 20, 0.5, 0.5)])
                .collect();
            faces.extend([-0.5, 0.5].map(|h| (0..20).map(|i| ring(i, 20, 0.5, h)).collect()));
            faces
        }
    }
}

#[derive(Default)]
pub struct Scene {
    pub objects: Vec<Object>,
    history: Vec<Vec<Object>>,
    file: PathBuf,
}

impl Scene {
    pub fn load(file: PathBuf) -> Self {
        let objects = fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok());
        let mut scene = Self { objects: Vec::new(), history: Vec::new(), file };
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

    pub fn checkpoint(&mut self) {
        self.history.push(self.objects.clone());
        if self.history.len() > 50 {
            self.history.remove(0);
        }
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.history.pop() {
            self.objects = previous;
            self.save();
        }
    }

    pub fn add(&mut self, shape: Shape) -> u32 {
        self.checkpoint();
        let id = self.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
        self.objects.push(Object {
            id,
            shape,
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            color: [196, 150, 106],
        });
        self.save();
        id
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn delete(&mut self, id: u32) -> bool {
        if self.get_mut(id).is_none() {
            return false;
        }
        self.checkpoint();
        self.objects.retain(|o| o.id != id);
        self.save();
        true
    }
}
