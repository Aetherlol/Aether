mod link;
mod mcp;
mod scene;

use android_activity::AndroidApp;
use eframe::egui::{self, Button, Color32, Frame, Pos2, Sense, Shape as Paint, Stroke, pos2, vec2};
use glam::Vec3;
use link::{Link, Settings, Status};
use scene::{Scene, Shape};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
};

const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
const BACKDROP: Color32 = Color32::from_rgb(228, 232, 227);
const ACCENT: Color32 = Color32::from_rgb(47, 107, 79);
const GRID: Color32 = Color32::from_rgb(196, 203, 195);

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    View,
    Move,
    Turn,
    Size,
}

struct Aether {
    scene: Arc<Mutex<Scene>>,
    allowed: Arc<AtomicBool>,
    server_running: bool,
    link: Link,
    settings: Settings,
    settings_file: PathBuf,
    panel_open: bool,
    notice: String,
    selected: Option<u32>,
    tool: Tool,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

fn choice(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    ui.add(Button::new(label).selected(active).min_size(vec2(64.0, 48.0))).clicked()
}

fn inside(point: Pos2, polygon: &[Pos2]) -> bool {
    let sides: Vec<f32> = (0..polygon.len())
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x)
        })
        .collect();
    sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
}

impl Aether {
    fn toggle_ai(&mut self, ctx: &egui::Context) {
        if self.allowed.load(Ordering::Relaxed) {
            self.allowed.store(false, Ordering::Relaxed);
            self.notice = String::new();
            return;
        }
        if self.settings.token.trim().is_empty() {
            self.panel_open = true;
            self.notice = "Enter your server token to connect".into();
            return;
        }
        if !self.server_running && mcp::start(self.scene.clone(), self.allowed.clone(), ctx.clone()).is_ok() {
            self.server_running = true;
        }
        self.allowed.store(true, Ordering::Relaxed);
        self.link.start(self.settings.clone(), self.scene.clone(), self.allowed.clone(), ctx.clone());
        self.notice = String::new();
    }

    fn status_text(&self) -> &'static str {
        match self.link.status() {
            Status::Online => "Connected",
            Status::Connecting => "Connecting...",
            Status::Retrying => "Reconnecting...",
            Status::Off => "",
        }
    }

    fn link_window(&mut self, ctx: &egui::Context) {
        let mut open = self.panel_open;
        let mut saved = false;
        egui::Window::new("AI link")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 24.0))
            .show(ctx, |ui| {
                ui.label("Server");
                ui.add(egui::TextEdit::singleline(&mut self.settings.server).desired_width(320.0));
                ui.label("Token");
                ui.add(egui::TextEdit::singleline(&mut self.settings.token).desired_width(320.0));
                ui.horizontal(|ui| {
                    if choice(ui, "Save", false) {
                        saved = true;
                    }
                    if choice(ui, "Copy AI link", false) {
                        ctx.copy_text(self.settings.ai_url());
                    }
                });
            });
        self.panel_open = open;
        if saved {
            self.settings.save(&self.settings_file);
            self.notice = "Saved. Turn AI off and on to reconnect".into();
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, scene: &mut Scene) {
        ui.horizontal_wrapped(|ui| {
            for (label, tool) in [("View", Tool::View), ("Move", Tool::Move), ("Turn", Tool::Turn), ("Size", Tool::Size)] {
                if choice(ui, label, self.tool == tool) {
                    self.tool = tool;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, shape) in [("Add cube", Shape::Cube), ("Add sphere", Shape::Sphere), ("Add cylinder", Shape::Cylinder)] {
                if choice(ui, label, false) {
                    self.selected = Some(scene.add(shape));
                }
            }
            if choice(ui, "Undo", false) {
                scene.undo();
            }
        });
        let Some(id) = self.selected else { return };
        ui.horizontal_wrapped(|ui| {
            for (label, color) in [("Clay", [196, 150, 106]), ("Sage", [128, 158, 128]), ("Brick", [176, 92, 76]), ("Stone", [160, 160, 155])] {
                if choice(ui, label, false) {
                    scene.checkpoint();
                    if let Some(object) = scene.get_mut(id) {
                        object.color = color;
                    }
                    scene.save();
                }
            }
            if choice(ui, "Delete", false) {
                scene.delete(id);
                self.selected = None;
            }
        });
    }

    fn viewport(&mut self, ui: &mut egui::Ui, scene: &mut Scene) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let area = response.rect;
        let back = Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos());
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        let up = back.cross(right);
        let eye = back * self.distance;
        let focal = area.width().min(area.height()) * 1.2;
        let project = |p: Vec3| {
            let v = p - eye;
            let depth = -v.dot(back);
            (depth > 0.1).then(|| area.center() + vec2(v.dot(right), -v.dot(up)) * focal / depth)
        };

        for i in -5..=5 {
            let n = i as f32;
            for (a, b) in [(Vec3::new(n, 0.0, -5.0), Vec3::new(n, 0.0, 5.0)), (Vec3::new(-5.0, 0.0, n), Vec3::new(5.0, 0.0, n))] {
                if let (Some(a), Some(b)) = (project(a), project(b)) {
                    painter.line_segment([a, b], Stroke::new(1.0, GRID));
                }
            }
        }

        let light = Vec3::new(0.4, 0.8, 0.5).normalize();
        let mut drawn = Vec::new();
        for object in &scene.objects {
            for face in object.faces() {
                let middle = face.iter().sum::<Vec3>() / face.len() as f32;
                let mut normal = (face[1] - face[0]).cross(face[2] - face[0]).normalize_or_zero();
                if normal.dot(middle - object.position) < 0.0 {
                    normal = -normal;
                }
                if normal.dot(eye - middle) <= 0.0 {
                    continue;
                }
                let Some(points) = face.iter().map(|p| project(*p)).collect::<Option<Vec<_>>>() else { continue };
                let shade = 0.45 + 0.55 * normal.dot(light).max(0.0);
                let [r, g, b] = object.color.map(|c| (c as f32 * shade) as u8);
                drawn.push((middle.distance_squared(eye), object.id, points, Color32::from_rgb(r, g, b)));
            }
        }
        drawn.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, id, points, fill) in &drawn {
            let edge = if self.selected == Some(*id) { Stroke::new(1.5, ACCENT) } else { Stroke::NONE };
            painter.add(Paint::convex_polygon(points.clone(), *fill, edge));
        }
        if scene.objects.is_empty() {
            painter.text(area.center(), egui::Align2::CENTER_CENTER, "Add a shape to start", egui::FontId::proportional(18.0), ACCENT);
        }

        if response.clicked() {
            let tap = response.interact_pointer_pos().unwrap_or(pos2(0.0, 0.0));
            self.selected = drawn.iter().rev().find(|d| inside(tap, &d.2)).map(|d| d.1);
        }

        let zoom = ui.input(|i| i.zoom_delta());
        self.distance = (self.distance / zoom).clamp(2.0, 30.0);
        if ui.input(|i| i.multi_touch().is_some()) {
            return;
        }
        let delta = response.drag_delta();
        let target = self.selected.filter(|_| self.tool != Tool::View);
        if response.drag_started() && target.is_some() {
            scene.checkpoint();
        }
        if response.dragged() {
            if let Some(object) = target.and_then(|id| scene.get_mut(id)) {
                match self.tool {
                    Tool::Move => object.position += (right * delta.x - up * delta.y) * self.distance / focal,
                    Tool::Turn => object.rotation += Vec3::new(delta.y, delta.x, 0.0) * 0.5,
                    Tool::Size => object.scale = (object.scale * (1.0 - delta.y * 0.01)).max(Vec3::splat(0.1)),
                    Tool::View => {}
                }
            } else {
                self.yaw -= delta.x * 0.01;
                self.pitch = (self.pitch + delta.y * 0.01).clamp(-1.4, 1.4);
            }
        }
        if response.drag_stopped() {
            scene.save();
        }
    }
}

impl eframe::App for Aether {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shared = self.scene.clone();
        let mut scene = shared.lock().unwrap_or_else(|e| e.into_inner());
        let bar = Frame::new().fill(SURFACE).inner_margin(12);
        let mut toggle = false;
        egui::Panel::top("top").frame(bar).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Aether");
                let on = self.allowed.load(Ordering::Relaxed);
                toggle = choice(ui, if on { "Stop AI" } else { "Allow AI" }, on);
                if choice(ui, "AI link", self.panel_open) {
                    self.panel_open = !self.panel_open;
                }
                if on {
                    ui.label(self.status_text());
                }
            });
            if !self.notice.is_empty() {
                ui.label(&self.notice);
            }
        });
        egui::Panel::bottom("tools").frame(bar).show(ui, |ui| self.toolbar(ui, &mut scene));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKDROP))
            .show(ui, |ui| self.viewport(ui, &mut scene));
        drop(scene);
        let ctx = ui.ctx().clone();
        self.link_window(&ctx);
        if toggle {
            self.toggle_ai(&ctx);
        }
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let folder = app.internal_data_path().unwrap_or_default();
    let file = folder.join("scene.json");
    let settings_file = folder.join("link.json");
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let result = eframe::run_native(
        "Aether",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Light);
            cc.egui_ctx.all_styles_mut(|style| {
                style.spacing.item_spacing = vec2(8.0, 8.0);
                style.visuals.selection.bg_fill = Color32::from_rgb(203, 226, 212);
                style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
            });
            Ok(Box::new(Aether {
                scene: Arc::new(Mutex::new(Scene::load(file))),
                allowed: Arc::default(),
                server_running: false,
                link: Link::default(),
                settings: Settings::load(&settings_file),
                settings_file,
                panel_open: false,
                notice: String::new(),
                selected: None,
                tool: Tool::View,
                yaw: 0.7,
                pitch: 0.5,
                distance: 7.0,
            }))
        }),
    );
    if let Err(error) = result {
        panic!("{error}");
    }
}
