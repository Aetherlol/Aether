mod link;
mod mcp;
mod scene;

use android_activity::AndroidApp;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, RichText, Sense,
    Shape as Paint, Stroke, StrokeKind, UiBuilder, Vec2, pos2, vec2,
};
use glam::Vec3;
use link::{Link, Settings, Status};
use scene::{Object, Scene, Shape};
use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, PI},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::Duration,
};

const APP: Color32 = Color32::from_rgb(24, 24, 24);
const PANEL: Color32 = Color32::from_rgb(43, 43, 43);
const HEADER: Color32 = Color32::from_rgb(51, 51, 51);
const FIELD: Color32 = Color32::from_rgb(29, 29, 29);
const BUTTON: Color32 = Color32::from_rgb(84, 84, 84);
const BUTTON_HOVER: Color32 = Color32::from_rgb(104, 104, 104);
const BLUE: Color32 = Color32::from_rgb(71, 114, 179);
const ORANGE: Color32 = Color32::from_rgb(255, 160, 40);
const GREEN: Color32 = Color32::from_rgb(120, 190, 80);
const TEXT: Color32 = Color32::from_rgb(222, 222, 222);
const MUTED: Color32 = Color32::from_rgb(150, 150, 150);
const VIEWPORT: Color32 = Color32::from_rgb(58, 58, 58);
const GRID: Color32 = Color32::from_rgb(68, 68, 68);
const GRID_MAJOR: Color32 = Color32::from_rgb(84, 84, 84);
const WIRE: Color32 = Color32::from_rgb(176, 176, 176);
const OVERLAY: Color32 = Color32::from_rgb(200, 200, 200);

const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(237, 66, 88),
    Color32::from_rgb(131, 205, 34),
    Color32::from_rgb(56, 140, 240),
];
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const DIRECTIONS: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
const SHAPES: [Shape; 6] = [Shape::Cube, Shape::Sphere, Shape::Cylinder, Shape::Cone, Shape::Plane, Shape::Torus];
const SWATCHES: [[u8; 3]; 8] = [
    [196, 150, 106],
    [128, 158, 128],
    [176, 92, 76],
    [160, 160, 155],
    [92, 128, 176],
    [219, 178, 84],
    [120, 98, 150],
    [226, 226, 222],
];

const TOOLBAR_WIDTH: f32 = 112.0;
const SIDEBAR_WIDTH: f32 = 272.0;
const HANDLE_REACH: f32 = 72.0;
const PITCH_LIMIT: f32 = 1.4;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Pan,
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Solid,
    Wire,
}

enum Drag {
    Idle,
    Orbit,
    Pan,
    Transform { axis: Option<usize>, raw: Vec3 },
}

enum Command {
    Add(Shape),
    Duplicate,
    Delete(u32),
    Select(Option<u32>),
    Toggle(u32),
    Paint([u8; 3]),
    Reset,
    Frame,
    Undo,
    Redo,
    ToggleAi,
    NewLink,
    CopyLink,
}

#[derive(Default)]
struct Edit {
    changed: bool,
    ended: bool,
}

impl Edit {
    fn track(&mut self, response: &egui::Response) {
        self.changed |= response.changed();
        self.ended |= response.drag_stopped() || response.lost_focus();
    }

    fn tap(&mut self, response: &egui::Response) {
        self.changed |= response.changed();
        self.ended |= response.changed();
    }
}

#[derive(Clone, Copy)]
struct Spec {
    speed: f64,
    low: f32,
    high: f32,
    suffix: &'static str,
    decimals: usize,
}

#[derive(Clone, Copy)]
struct View {
    rect: Rect,
    eye: Vec3,
    back: Vec3,
    right: Vec3,
    up: Vec3,
    focal: f32,
}

impl View {
    fn project(&self, point: Vec3) -> Option<Pos2> {
        let v = point - self.eye;
        let depth = -v.dot(self.back);
        (depth > 0.1).then(|| self.rect.center() + vec2(v.dot(self.right), -v.dot(self.up)) * self.focal / depth)
    }

    fn depth(&self, point: Vec3) -> f32 {
        (-(point - self.eye).dot(self.back)).max(0.1)
    }
}

struct Drawn {
    depth: f32,
    id: u32,
    points: Vec<Pos2>,
    fill: Color32,
}

struct Aether {
    scene: Arc<Mutex<Scene>>,
    allowed: Arc<AtomicBool>,
    server_running: bool,
    link: Link,
    settings: Settings,
    settings_file: PathBuf,
    ai_open: bool,
    notice: String,
    notice_until: f64,
    selected: Option<u32>,
    tool: Tool,
    axis_lock: Option<usize>,
    drag: Drag,
    editing: bool,
    look: Look,
    show_grid: bool,
    snap: bool,
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
}

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(6.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 6.0);
        style.spacing.interact_size = vec2(36.0, 32.0);
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, APP);
        visuals.extreme_bg_color = FIELD;
        visuals.faint_bg_color = HEADER;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = BLUE;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        let radius = CornerRadius::same(3);
        visuals.widgets.noninteractive.bg_fill = PANEL;
        visuals.widgets.noninteractive.corner_radius = radius;
        visuals.widgets.inactive.bg_fill = BUTTON;
        visuals.widgets.inactive.weak_bg_fill = BUTTON;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.inactive.corner_radius = radius;
        visuals.widgets.hovered.bg_fill = BUTTON_HOVER;
        visuals.widgets.hovered.weak_bg_fill = BUTTON_HOVER;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.corner_radius = radius;
        visuals.widgets.active.bg_fill = BLUE;
        visuals.widgets.active.weak_bg_fill = BLUE;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.widgets.active.corner_radius = radius;
    });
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

fn key(point: Vec3) -> [i32; 3] {
    [(point.x * 500.0).round() as i32, (point.y * 500.0).round() as i32, (point.z * 500.0).round() as i32]
}

fn snapped(value: Vec3, step: f32) -> Vec3 {
    (value / step).round() * step
}

fn raw_value(tool: Tool, object: &Object) -> Vec3 {
    match tool {
        Tool::Move => object.position,
        Tool::Rotate => object.rotation,
        _ => object.scale,
    }
}

fn apply_drag(tool: Tool, snap: bool, axis: Option<usize>, object: &mut Object, raw: &mut Vec3, delta: Vec2, view: &View) {
    let depth = view.depth(object.position);
    match tool {
        Tool::Move => {
            let change = match axis {
                Some(i) => {
                    let direction = AXES[i];
                    let screen = vec2(direction.dot(view.right), -direction.dot(view.up)) * view.focal / depth;
                    let span = screen.length_sq();
                    if span < 1.0 { Vec3::ZERO } else { direction * (delta.x * screen.x + delta.y * screen.y) / span }
                }
                None => (view.right * delta.x - view.up * delta.y) * depth / view.focal,
            };
            *raw += change;
            object.position = if snap { snapped(*raw, 0.25) } else { *raw };
        }
        Tool::Rotate => {
            let change = match axis {
                Some(i) => AXES[i] * delta.x * 0.5,
                None => Vec3::new(delta.y, delta.x, 0.0) * 0.5,
            };
            *raw += change;
            object.rotation = if snap { snapped(*raw, 15.0) } else { *raw };
        }
        Tool::Scale => {
            let factor = 1.0 - delta.y * 0.01;
            let mask = match axis {
                Some(i) => AXES[i],
                None => Vec3::ONE,
            };
            *raw *= Vec3::ONE + (Vec3::splat(factor) - Vec3::ONE) * mask;
            *raw = raw.max(Vec3::splat(0.1));
            object.scale = if snap { snapped(*raw, 0.25).max(Vec3::splat(0.25)) } else { *raw };
        }
        Tool::Select | Tool::Pan => {}
    }
}

fn tool_button(ui: &mut egui::Ui, tool: Tool, active: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 40.0), Sense::click());
    let painter = ui.painter();
    let fill = if active {
        BLUE
    } else if response.hovered() {
        BUTTON_HOVER
    } else {
        BUTTON
    };
    painter.rect_filled(rect, 4.0, fill);
    let c = rect.center();
    let line = Stroke::new(1.6, TEXT);
    match tool {
        Tool::Select => {
            let outline = [(-5.0, -9.0), (-5.0, 7.0), (-1.0, 3.5), (2.5, 10.0), (5.0, 8.5), (1.5, 2.5), (7.0, 2.0)]
                .map(|(x, y)| c + vec2(x, y))
                .to_vec();
            painter.add(Paint::closed_line(outline, line));
        }
        Tool::Pan => {
            painter.rect_stroke(Rect::from_center_size(c + vec2(0.0, 4.0), vec2(12.0, 10.0)), 3.0, line, StrokeKind::Inside);
            for x in [-4.5, -1.5, 1.5, 4.5] {
                painter.line_segment([c + vec2(x, 0.0), c + vec2(x, -8.0)], line);
            }
        }
        Tool::Move => {
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let direction = vec2(dx, dy);
                let side = vec2(-dy, dx);
                let tip = c + direction * 10.0;
                painter.line_segment([c, tip], line);
                painter.add(Paint::convex_polygon(
                    vec![tip + direction * 2.0, tip - direction * 3.0 + side * 3.0, tip - direction * 3.0 - side * 3.0],
                    TEXT,
                    Stroke::NONE,
                ));
            }
        }
        Tool::Rotate => {
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let angle = 0.3 + i as f32 / 16.0 * 4.8;
                    c + vec2(angle.cos(), angle.sin()) * 8.5
                })
                .collect();
            let end_angle: f32 = 5.1;
            let end = c + vec2(end_angle.cos(), end_angle.sin()) * 8.5;
            let radial = vec2(end_angle.cos(), end_angle.sin());
            let tangent = vec2(-end_angle.sin(), end_angle.cos());
            painter.add(Paint::line(arc, line));
            painter.add(Paint::convex_polygon(
                vec![end + tangent * 5.0, end + radial * 4.0, end - radial * 4.0],
                TEXT,
                Stroke::NONE,
            ));
        }
        Tool::Scale => {
            painter.rect_stroke(Rect::from_center_size(c, vec2(18.0, 18.0)), 1.0, line, StrokeKind::Inside);
            painter.rect_filled(Rect::from_center_size(c + vec2(-4.0, 4.0), vec2(7.0, 7.0)), 1.0, TEXT);
            painter.line_segment([c + vec2(-1.0, 1.0), c + vec2(8.0, -8.0)], line);
        }
    }
    response.clicked()
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HEADER);
    ui.painter().text(rect.min + vec2(10.0, 13.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), TEXT);
}

fn vector_row(ui: &mut egui::Ui, title: &str, value: &mut Vec3, spec: Spec, edit: &mut Edit) {
    ui.label(RichText::new(title).color(MUTED).size(12.0));
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
        for (prefix, number) in [("X ", &mut value.x), ("Y ", &mut value.y), ("Z ", &mut value.z)] {
            let response = ui.add_sized(
                vec2(width, 30.0),
                egui::DragValue::new(number)
                    .speed(spec.speed)
                    .range(spec.low..=spec.high)
                    .fixed_decimals(spec.decimals)
                    .prefix(prefix)
                    .suffix(spec.suffix),
            );
            edit.track(&response);
        }
    });
}

impl Aether {
    fn notify(&mut self, ctx: &egui::Context, text: &str) {
        self.notice = text.to_string();
        self.notice_until = ctx.input(|i| i.time) + 4.0;
        ctx.request_repaint_after(Duration::from_secs(5));
    }

    fn toggle_ai(&mut self, ctx: &egui::Context) {
        if self.allowed.load(Ordering::Relaxed) {
            self.allowed.store(false, Ordering::Relaxed);
            return;
        }
        if !self.server_running && mcp::start(self.scene.clone(), self.allowed.clone(), ctx.clone()).is_ok() {
            self.server_running = true;
        }
        self.allowed.store(true, Ordering::Relaxed);
        self.link.start(self.settings.clone(), self.scene.clone(), self.allowed.clone(), ctx.clone());
    }

    fn run(&mut self, command: Command, scene: &mut Scene, ctx: &egui::Context) {
        match command {
            Command::Add(shape) => self.selected = Some(scene.add(shape)),
            Command::Duplicate => {
                if let Some(copy) = self.selected.and_then(|id| scene.duplicate(id)) {
                    self.selected = Some(copy);
                }
            }
            Command::Delete(id) => {
                if scene.delete(id) && self.selected == Some(id) {
                    self.selected = None;
                }
            }
            Command::Select(id) => self.selected = id,
            Command::Toggle(id) => {
                if let Some(object) = scene.get_mut(id) {
                    object.visible = !object.visible;
                    scene.save();
                }
            }
            Command::Paint(color) => {
                if let Some(id) = self.selected.filter(|id| scene.get(*id).is_some()) {
                    scene.checkpoint();
                    if let Some(object) = scene.get_mut(id) {
                        object.color = color;
                    }
                    scene.save();
                }
            }
            Command::Reset => {
                if let Some(id) = self.selected.filter(|id| scene.get(*id).is_some()) {
                    scene.checkpoint();
                    if let Some(object) = scene.get_mut(id) {
                        object.position = Vec3::ZERO;
                        object.rotation = Vec3::ZERO;
                        object.scale = Vec3::ONE;
                    }
                    scene.save();
                }
            }
            Command::Frame => match self.selected.and_then(|id| scene.get(id)) {
                Some(object) => {
                    self.target = object.position;
                    self.distance = (object.scale.max_element() * 2.5 + 2.0).clamp(3.0, 20.0);
                }
                None => {
                    self.target = Vec3::ZERO;
                    self.distance = 7.0;
                }
            },
            Command::Undo => scene.undo(),
            Command::Redo => scene.redo(),
            Command::ToggleAi => self.toggle_ai(ctx),
            Command::NewLink => {
                self.allowed.store(false, Ordering::Relaxed);
                self.settings.renew(&self.settings_file);
                self.notify(ctx, "New link created. Turn AI on again");
            }
            Command::CopyLink => {
                ctx.copy_text(self.settings.ai_url());
                self.notify(ctx, "AI link copied");
            }
        }
    }

    fn look_along(&mut self, index: usize) {
        match index {
            0 => {
                self.yaw = FRAC_PI_2;
                self.pitch = 0.0;
            }
            1 => {
                self.yaw = -FRAC_PI_2;
                self.pitch = 0.0;
            }
            2 => self.pitch = PITCH_LIMIT,
            3 => self.pitch = -PITCH_LIMIT,
            4 => {
                self.yaw = 0.0;
                self.pitch = 0.0;
            }
            _ => {
                self.yaw = PI;
                self.pitch = 0.0;
            }
        }
    }

    fn camera(&self, rect: Rect) -> View {
        let back = Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos());
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        View {
            rect,
            eye: self.target + back * self.distance,
            back,
            right,
            up: back.cross(right),
            focal: rect.width().min(rect.height()) * 1.2,
        }
    }

    fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "Tap to select, drag to orbit, two fingers to pan and zoom",
            Tool::Pan => "Drag to pan, pinch to zoom",
            Tool::Move => "Drag the object or a handle to move",
            Tool::Rotate => "Drag the object or a handle to rotate",
            Tool::Scale => "Drag up or down on the object to scale",
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, scene: &Scene, commands: &mut Vec<Command>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Aether").strong().size(17.0).color(ORANGE));
            ui.add_space(8.0);
            ui.menu_button("Add", |ui| {
                for shape in SHAPES {
                    if ui.button(shape.label()).clicked() {
                        commands.push(Command::Add(shape));
                    }
                }
            });
            ui.menu_button("Object", |ui| {
                let has = self.selected.is_some();
                if ui.add_enabled(has, Button::new("Duplicate")).clicked() {
                    commands.push(Command::Duplicate);
                }
                if ui.add_enabled(has, Button::new("Delete")).clicked() {
                    if let Some(id) = self.selected {
                        commands.push(Command::Delete(id));
                    }
                }
                if ui.add_enabled(has, Button::new("Reset transform")).clicked() {
                    commands.push(Command::Reset);
                }
                if ui.button("Frame selected").clicked() {
                    commands.push(Command::Frame);
                }
            });
            ui.menu_button("View", |ui| {
                ui.radio_value(&mut self.look, Look::Solid, "Solid");
                ui.radio_value(&mut self.look, Look::Wire, "Wireframe");
                ui.checkbox(&mut self.show_grid, "Floor grid");
                ui.checkbox(&mut self.snap, "Snap");
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = self.allowed.load(Ordering::Relaxed);
                let (fill, ink) = match (on, self.link.status()) {
                    (false, _) => (BUTTON, TEXT),
                    (true, Status::Online) => (GREEN, Color32::BLACK),
                    (true, _) => (ORANGE, Color32::BLACK),
                };
                if ui.add(Button::new(RichText::new("AI").strong().color(ink)).fill(fill)).clicked() {
                    self.ai_open = !self.ai_open;
                }
                if ui.add_enabled(scene.can_redo(), Button::new("Redo")).clicked() {
                    commands.push(Command::Redo);
                }
                if ui.add_enabled(scene.can_undo(), Button::new("Undo")).clicked() {
                    commands.push(Command::Undo);
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui, scene: &Scene) {
        ui.horizontal(|ui| {
            let name = self.selected.and_then(|id| scene.get(id)).map_or_else(|| "None".to_string(), Object::name);
            ui.label(RichText::new(format!("Objects {}", scene.objects.len())).color(MUTED).size(12.0));
            ui.separator();
            ui.label(RichText::new(format!("Selected {name}")).color(MUTED).size(12.0));
            ui.separator();
            ui.label(RichText::new(self.hint()).color(MUTED).size(12.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.input(|i| i.time) < self.notice_until {
                    ui.label(RichText::new(&self.notice).color(ORANGE).size(12.0));
                }
            });
        });
    }

    fn ai_window(&mut self, ctx: &egui::Context, commands: &mut Vec<Command>) {
        let mut open = self.ai_open;
        egui::Window::new("AI connection")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::RIGHT_TOP, vec2(-8.0, 52.0))
            .show(ctx, |ui| {
                ui.set_width(240.0);
                let on = self.allowed.load(Ordering::Relaxed);
                let line = match (on, self.link.status()) {
                    (false, _) => "Off",
                    (true, Status::Online) => "Connected",
                    (true, Status::Connecting) => "Connecting...",
                    (true, _) => "Reconnecting...",
                };
                ui.label(RichText::new(line).strong());
                let wide = vec2(240.0, 40.0);
                if ui.add(Button::new(if on { "Stop AI" } else { "Allow AI" }).selected(on).min_size(wide)).clicked() {
                    commands.push(Command::ToggleAi);
                }
                if ui.add(Button::new("Copy AI link").min_size(wide)).clicked() {
                    commands.push(Command::CopyLink);
                }
                if ui.add(Button::new("New link").min_size(wide)).clicked() {
                    commands.push(Command::NewLink);
                }
                ui.label(
                    RichText::new("Paste the AI link into any AI that supports MCP connectors. Treat it like a password.")
                        .color(MUTED)
                        .size(12.0),
                );
            });
        self.ai_open = open;
    }

    fn workspace(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        let area = ui.max_rect();
        let toolbar = Rect::from_min_max(area.min, pos2(area.min.x + TOOLBAR_WIDTH, area.max.y));
        let sidebar = Rect::from_min_max(pos2(area.max.x - SIDEBAR_WIDTH, area.min.y), area.max);
        let viewport = Rect::from_min_max(pos2(toolbar.max.x + 1.0, area.min.y), pos2(sidebar.min.x - 1.0, area.max.y));
        ui.painter().rect_filled(toolbar, 0.0, PANEL);
        ui.painter().rect_filled(sidebar, 0.0, PANEL);
        ui.scope_builder(UiBuilder::new().max_rect(toolbar.shrink(6.0)), |ui| self.toolbar(ui));
        ui.scope_builder(UiBuilder::new().max_rect(sidebar), |ui| self.sidebar(ui, scene, commands));
        self.viewport(ui, viewport, scene);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    for tool in [Tool::Select, Tool::Pan, Tool::Move, Tool::Rotate, Tool::Scale] {
                        if tool_button(ui, tool, self.tool == tool) {
                            self.tool = tool;
                        }
                    }
                });
                ui.vertical(|ui| {
                    for (index, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                        let active = self.axis_lock == Some(index);
                        let text = RichText::new(label).color(AXIS_COLORS[index]).strong();
                        if ui.add(Button::new(text).selected(active).min_size(vec2(44.0, 40.0))).clicked() {
                            self.axis_lock = if active { None } else { Some(index) };
                        }
                    }
                    if ui.add(Button::new("Snap").selected(self.snap).min_size(vec2(44.0, 40.0))).clicked() {
                        self.snap = !self.snap;
                    }
                    let wire = self.look == Look::Wire;
                    if ui.add(Button::new("Wire").selected(wire).min_size(vec2(44.0, 40.0))).clicked() {
                        self.look = if wire { Look::Solid } else { Look::Wire };
                    }
                });
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        let area = ui.max_rect();
        let split = area.min.y + (area.height() * 0.38).max(110.0);
        let top = Rect::from_min_max(area.min, pos2(area.max.x, split));
        let bottom = Rect::from_min_max(pos2(area.min.x, split + 1.0), area.max);
        ui.painter().rect_filled(Rect::from_min_max(pos2(area.min.x, split), pos2(area.max.x, split + 1.0)), 0.0, APP);
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| self.outliner(ui, scene, commands));
        ui.scope_builder(UiBuilder::new().max_rect(bottom), |ui| self.properties(ui, scene, commands));
    }

    fn outliner(&mut self, ui: &mut egui::Ui, scene: &Scene, commands: &mut Vec<Command>) {
        section_header(ui, "Outliner");
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for object in &scene.objects {
                ui.horizontal(|ui| {
                    let dot = if object.visible { "●" } else { "○" };
                    let ink = if object.visible { TEXT } else { MUTED };
                    if ui.add(Button::new(RichText::new(dot).color(ink)).frame(false).min_size(vec2(30.0, 30.0))).clicked() {
                        commands.push(Command::Toggle(object.id));
                    }
                    let chosen = self.selected == Some(object.id);
                    let room = (ui.available_width() - 40.0).max(60.0);
                    let name = RichText::new(object.name()).color(if object.visible { TEXT } else { MUTED });
                    let fill = if chosen { BLUE } else { Color32::TRANSPARENT };
                    if ui.add(Button::new(name).fill(fill).min_size(vec2(room, 30.0))).clicked() {
                        commands.push(Command::Select(Some(object.id)));
                    }
                    if ui.add(Button::new("×").frame(false).min_size(vec2(30.0, 30.0))).clicked() {
                        commands.push(Command::Delete(object.id));
                    }
                });
            }
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        section_header(ui, "Properties");
        let Some(id) = self.selected else {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("No object selected").color(MUTED)));
            return;
        };
        let snapshot = scene.objects.clone();
        let mut edit = Edit::default();
        if let Some(object) = scene.get_mut(id) {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                Frame::new().inner_margin(10).show(ui, |ui| {
                    ui.label(RichText::new(object.name()).strong().size(15.0));
                    ui.label(RichText::new(format!("{} mesh", object.shape.label())).color(MUTED).size(12.0));
                    ui.add_space(6.0);
                    let location = Spec { speed: 0.02, low: -1000.0, high: 1000.0, suffix: "", decimals: 2 };
                    let rotation = Spec { speed: 0.5, low: -100000.0, high: 100000.0, suffix: "°", decimals: 1 };
                    let size = Spec { speed: 0.01, low: 0.1, high: 100.0, suffix: "", decimals: 2 };
                    vector_row(ui, "Location", &mut object.position, location, &mut edit);
                    vector_row(ui, "Rotation", &mut object.rotation, rotation, &mut edit);
                    vector_row(ui, "Scale", &mut object.scale, size, &mut edit);
                    ui.add_space(4.0);
                    let visible = ui.checkbox(&mut object.visible, "Visible in viewport");
                    edit.tap(&visible);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Color").color(MUTED).size(12.0));
                    ui.horizontal_wrapped(|ui| {
                        for color in SWATCHES {
                            let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                            ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(color[0], color[1], color[2]));
                            if object.color == color {
                                ui.painter().rect_stroke(rect.expand(1.0), 3.0, Stroke::new(2.0, ORANGE), StrokeKind::Outside);
                            }
                            if response.clicked() {
                                commands.push(Command::Paint(color));
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
                        for (label, command) in [("Duplicate", Command::Duplicate), ("Delete", Command::Delete(id)), ("Reset", Command::Reset)] {
                            if ui.add(Button::new(label).min_size(vec2(width, 34.0))).clicked() {
                                commands.push(command);
                            }
                        }
                    });
                });
            });
        }
        if edit.changed && !self.editing {
            scene.remember(snapshot);
            self.editing = true;
        }
        if edit.ended && self.editing {
            scene.save();
            self.editing = false;
        }
    }

    fn begin_drag(&self, press: Option<Pos2>, view: &View, drawn: &[Drawn], scene: &mut Scene) -> Drag {
        if self.tool == Tool::Pan {
            return Drag::Pan;
        }
        let transforming = matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale);
        let Some(press) = press else { return Drag::Orbit };
        let Some(object) = self.selected.filter(|_| transforming).and_then(|id| scene.get(id)) else {
            return Drag::Orbit;
        };
        let reach = HANDLE_REACH * view.depth(object.position) / view.focal;
        let axis = AXES
            .iter()
            .position(|direction| view.project(object.position + *direction * reach).is_some_and(|tip| tip.distance(press) < 26.0));
        let on_object = drawn.iter().any(|face| face.id == object.id && inside(press, &face.points));
        if axis.is_none() && !on_object {
            return Drag::Orbit;
        }
        let raw = raw_value(self.tool, object);
        scene.checkpoint();
        Drag::Transform { axis, raw }
    }

    fn advance(&mut self, delta: Vec2, view: &View, scene: &mut Scene) {
        match &mut self.drag {
            Drag::Orbit => {
                self.yaw -= delta.x * 0.01;
                self.pitch = (self.pitch + delta.y * 0.01).clamp(-PITCH_LIMIT, PITCH_LIMIT);
            }
            Drag::Pan => {
                let per_pixel = self.distance / view.focal;
                self.target += (view.up * delta.y - view.right * delta.x) * per_pixel;
            }
            Drag::Transform { axis, raw } => {
                let chosen = (*axis).or(self.axis_lock);
                if let Some(object) = self.selected.and_then(|id| scene.get_mut(id)) {
                    apply_drag(self.tool, self.snap, chosen, object, raw, delta, view);
                }
            }
            Drag::Idle => {}
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui, rect: Rect, scene: &mut Scene) {
        let response = ui.interact(rect, egui::Id::new("viewport"), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, VIEWPORT);
        let view = self.camera(rect);
        let focus = self.selected.and_then(|id| scene.get(id)).map(|object| object.position);

        if self.show_grid {
            for i in -10..=10 {
                let n = i as f32;
                let tone = if i % 5 == 0 { GRID_MAJOR } else { GRID };
                let (along_z, along_x) = if i == 0 {
                    (AXIS_COLORS[2].gamma_multiply(0.7), AXIS_COLORS[0].gamma_multiply(0.7))
                } else {
                    (tone, tone)
                };
                let width = if i == 0 { 1.6 } else { 1.0 };
                for (a, b, color) in [
                    (Vec3::new(n, 0.0, -10.0), Vec3::new(n, 0.0, 10.0), along_z),
                    (Vec3::new(-10.0, 0.0, n), Vec3::new(10.0, 0.0, n), along_x),
                ] {
                    if let (Some(a), Some(b)) = (view.project(a), view.project(b)) {
                        painter.line_segment([a, b], Stroke::new(width, color));
                    }
                }
            }
        }

        let light = Vec3::new(0.4, 0.8, 0.5).normalize();
        let mut drawn: Vec<Drawn> = Vec::new();
        let mut wires: Vec<(Vec<Pos2>, bool)> = Vec::new();
        let mut edges: HashMap<([i32; 3], [i32; 3]), (Pos2, Pos2, u32)> = HashMap::new();
        for object in scene.objects.iter().filter(|object| object.visible) {
            let chosen = self.selected == Some(object.id);
            for face in object.faces() {
                let count = face.points.len();
                let middle = face.points.iter().sum::<Vec3>() / count as f32;
                let mut normal = (face.points[1] - face.points[0]).cross(face.points[2] - face.points[0]).normalize_or_zero();
                let outward = face.inside.map_or(view.eye - middle, |inside| middle - inside);
                if normal.dot(outward) < 0.0 {
                    normal = -normal;
                }
                let facing = normal.dot(view.eye - middle) > 0.0;
                if !facing && self.look == Look::Solid {
                    continue;
                }
                let Some(points) = face.points.iter().map(|p| view.project(*p)).collect::<Option<Vec<_>>>() else {
                    continue;
                };
                if self.look == Look::Wire {
                    wires.push((points.clone(), chosen));
                }
                if !facing {
                    continue;
                }
                if chosen {
                    for i in 0..count {
                        let next = (i + 1) % count;
                        let (ka, kb) = (key(face.points[i]), key(face.points[next]));
                        let pair = if ka < kb { (ka, kb) } else { (kb, ka) };
                        edges.entry(pair).or_insert((points[i], points[next], 0)).2 += 1;
                    }
                }
                let shade = 0.45 + 0.55 * normal.dot(light).max(0.0);
                let [r, g, b] = object.color.map(|c| (c as f32 * shade) as u8);
                drawn.push(Drawn { depth: middle.distance_squared(view.eye), id: object.id, points, fill: Color32::from_rgb(r, g, b) });
            }
        }
        drawn.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        if self.look == Look::Solid {
            for face in &drawn {
                painter.add(Paint::convex_polygon(face.points.clone(), face.fill, Stroke::new(0.6, face.fill)));
            }
        }
        for (points, chosen) in wires {
            let (width, color) = if chosen { (1.6, ORANGE) } else { (1.0, WIRE) };
            painter.add(Paint::closed_line(points, Stroke::new(width, color)));
        }
        for (a, b, count) in edges.values() {
            if *count == 1 {
                painter.line_segment([*a, *b], Stroke::new(2.2, ORANGE));
            }
        }

        if let Some(position) = focus {
            if let Some(origin) = view.project(position) {
                if matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale) {
                    let reach = HANDLE_REACH * view.depth(position) / view.focal;
                    for (index, direction) in AXES.iter().enumerate() {
                        let Some(tip) = view.project(position + *direction * reach) else { continue };
                        let dim = self.axis_lock.is_some_and(|locked| locked != index);
                        let color = if dim { AXIS_COLORS[index].gamma_multiply(0.35) } else { AXIS_COLORS[index] };
                        painter.line_segment([origin, tip], Stroke::new(2.0, color));
                        match self.tool {
                            Tool::Scale => painter.rect_filled(Rect::from_center_size(tip, vec2(12.0, 12.0)), 1.0, color),
                            Tool::Rotate => painter.circle_stroke(tip, 8.0, Stroke::new(2.5, color)),
                            _ => painter.circle_filled(tip, 8.0, color),
                        };
                    }
                }
                painter.circle_filled(origin, 4.0, ORANGE);
            }
        }

        let name = self.selected.and_then(|id| scene.get(id)).map_or_else(String::new, Object::name);
        painter.text(rect.min + vec2(14.0, 12.0), Align2::LEFT_TOP, "User Perspective", FontId::proportional(14.0), OVERLAY);
        let caption = if name.is_empty() { "(1) Collection".to_string() } else { format!("(1) Collection | {name}") };
        painter.text(rect.min + vec2(14.0, 32.0), Align2::LEFT_TOP, caption, FontId::proportional(12.0), MUTED);

        let center = pos2(rect.max.x - 62.0, rect.min.y + 66.0);
        let radius = 38.0;
        painter.circle_filled(center, radius + 16.0, Color32::from_black_alpha(46));
        let mut balls: Vec<(f32, usize, Pos2)> = DIRECTIONS
            .iter()
            .enumerate()
            .map(|(index, direction)| {
                let at = center + vec2(direction.dot(view.right), -direction.dot(view.up)) * radius;
                (direction.dot(view.back), index, at)
            })
            .collect();
        balls.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, index, at) in &balls {
            if index % 2 == 0 {
                painter.line_segment([center, *at], Stroke::new(2.0, AXIS_COLORS[index / 2]));
            }
        }
        for (_, index, at) in &balls {
            let color = AXIS_COLORS[index / 2];
            if index % 2 == 0 {
                painter.circle_filled(*at, 11.0, color);
                painter.text(*at, Align2::CENTER_CENTER, ["X", "Y", "Z"][index / 2], FontId::proportional(12.0), Color32::from_rgb(20, 20, 20));
            } else {
                painter.circle_filled(*at, 8.0, color.gamma_multiply(0.45));
                painter.circle_stroke(*at, 8.0, Stroke::new(1.0, color));
            }
        }

        if response.clicked() {
            if let Some(tap) = response.interact_pointer_pos() {
                match balls.iter().rev().find(|(_, _, at)| at.distance(tap) < 16.0) {
                    Some((_, index, _)) => self.look_along(*index),
                    None => self.selected = drawn.iter().rev().find(|face| inside(tap, &face.points)).map(|face| face.id),
                }
            }
        }

        let zoom = ui.input(|i| i.zoom_delta());
        self.distance = (self.distance / zoom).clamp(1.5, 40.0);
        if let Some(touch) = ui.input(|i| i.multi_touch()) {
            self.drag = Drag::Idle;
            let per_pixel = self.distance / view.focal;
            self.target += (view.up * touch.translation_delta.y - view.right * touch.translation_delta.x) * per_pixel;
            return;
        }
        if response.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin());
            self.drag = self.begin_drag(press, &view, &drawn, scene);
        }
        if response.dragged() {
            self.advance(response.drag_delta(), &view, scene);
        }
        if response.drag_stopped() {
            if matches!(self.drag, Drag::Transform { .. }) {
                scene.save();
            }
            self.drag = Drag::Idle;
        }
    }
}

impl eframe::App for Aether {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let shared = self.scene.clone();
        let mut scene = shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut commands: Vec<Command> = Vec::new();
        egui::Panel::top("header")
            .frame(Frame::new().fill(HEADER).inner_margin(6))
            .show(ui, |ui| self.header(ui, &scene, &mut commands));
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(HEADER).inner_margin(4))
            .show(ui, |ui| self.status_bar(ui, &scene));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(APP))
            .show(ui, |ui| self.workspace(ui, &mut scene, &mut commands));
        self.ai_window(&ctx, &mut commands);
        for command in commands {
            self.run(command, &mut scene, &ctx);
        }
        if self.selected.is_some_and(|id| scene.get(id).is_none()) {
            self.selected = None;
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
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(Aether {
                scene: Arc::new(Mutex::new(Scene::load(file))),
                allowed: Arc::default(),
                server_running: false,
                link: Link::default(),
                settings: Settings::load(&settings_file),
                settings_file,
                ai_open: false,
                notice: String::new(),
                notice_until: 0.0,
                selected: None,
                tool: Tool::Select,
                axis_lock: None,
                drag: Drag::Idle,
                editing: false,
                look: Look::Solid,
                show_grid: true,
                snap: false,
                yaw: 0.7,
                pitch: 0.5,
                distance: 8.0,
                target: Vec3::ZERO,
            }))
        }),
    );
    if let Err(error) = result {
        panic!("{error}");
    }
}
