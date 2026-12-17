mod export;
mod icons;
mod icons_list;
mod link;
mod mcp;
mod render;
mod scene;

use android_activity::AndroidApp;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, UiBuilder, Vec2, pos2, vec2,
};
use glam::Vec3;
use icons::Icons;
use link::{Link, Settings, Status};
use render::Rig;
use scene::{Object, PRIMITIVES, Scene, Shape};
use serde_json::json;
use std::{
    collections::HashSet,
    f32::consts::{FRAC_PI_2, PI},
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};

const BG: Color32 = Color32::from_rgb(21, 22, 26);
const PANEL: Color32 = Color32::from_rgb(32, 34, 40);
const PANEL_HI: Color32 = Color32::from_rgb(42, 45, 52);
const FIELD: Color32 = Color32::from_rgb(23, 25, 29);
const POPUP: Color32 = Color32::from_rgb(26, 28, 33);
const BUTTON: Color32 = Color32::from_rgb(52, 56, 65);
const BUTTON_HOVER: Color32 = Color32::from_rgb(68, 73, 84);
const ACCENT: Color32 = Color32::from_rgb(96, 176, 255);
const ACCENT_DIM: Color32 = Color32::from_rgb(36, 66, 104);
const BRAND: Color32 = Color32::from_rgb(150, 206, 255);
const TEXT: Color32 = Color32::from_rgb(232, 236, 242);
const MUTED: Color32 = Color32::from_rgb(138, 147, 160);
const ICON: Color32 = Color32::from_rgb(196, 204, 216);
const GREEN: Color32 = Color32::from_rgb(110, 205, 140);
const DANGER: Color32 = Color32::from_rgb(244, 112, 112);

const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(237, 66, 88),
    Color32::from_rgb(131, 205, 34),
    Color32::from_rgb(56, 140, 240),
];
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const DIRECTIONS: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
const VIEW_NAMES: [&str; 6] = ["Right", "Left", "Top", "Bottom", "Front", "Back"];
const SWATCHES: [[u8; 3]; 10] = [
    [196, 150, 106],
    [128, 158, 128],
    [176, 92, 76],
    [160, 160, 155],
    [92, 128, 176],
    [219, 178, 84],
    [120, 98, 150],
    [226, 226, 222],
    [58, 60, 66],
    [238, 120, 150],
];

const TOOLBAR_WIDTH: f32 = 118.0;
const VIEWPORT_BAR: f32 = 44.0;
const HANDLE_REACH: f32 = 72.0;
const PITCH_LIMIT: f32 = 1.45;
const HEADER_HEIGHT: f32 = 36.0;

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
    SelectParent,
    Toggle(u32),
    Lock(u32),
    Paint([u8; 3]),
    Reset,
    Frame,
    Undo,
    Redo,
    Group,
    Ungroup,
    ToggleAi,
    NewLink,
    CopyLink,
    NewProject,
    SaveProject,
    OpenProject(PathBuf),
    DeleteProject(PathBuf),
    ExportGlb,
    ExportObj,
    ImportFile,
    Collapse(u32),
}

#[derive(Default)]
struct Edit {
    changed: bool,
    ended: bool,
    burst: bool,
}

impl Edit {
    fn track(&mut self, response: &egui::Response) {
        self.changed |= response.changed();
        self.ended |= response.drag_stopped() || response.lost_focus();
    }

    fn tap(&mut self) {
        self.changed = true;
        self.ended = true;
    }

    fn burst(&mut self, response: &egui::Response) {
        if response.changed() {
            self.changed = true;
            self.ended = true;
            self.burst = true;
        }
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

struct Aether {
    scene: Arc<Mutex<Scene>>,
    allowed: Arc<AtomicBool>,
    server_running: bool,
    link: Link,
    settings: Settings,
    settings_file: PathBuf,
    clipboard_file: PathBuf,
    copy_started: Option<f64>,
    import_started: Option<f64>,
    ai_open: bool,
    projects_open: bool,
    project_name: String,
    notice: String,
    notice_until: f64,
    icons: Icons,
    viewport_texture: Option<egui::TextureHandle>,
    render_scale: f32,
    triangles: usize,
    tool: Tool,
    axis_lock: Option<usize>,
    drag: Drag,
    editing: bool,
    last_burst: f64,
    long_done: bool,
    look: Look,
    show_grid: bool,
    snap: bool,
    view_name: Option<&'static str>,
    dock_left: bool,
    sidebar_width: f32,
    split: f32,
    outliner_open: bool,
    properties_open: bool,
    collapsed: HashSet<u32>,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

fn faded(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 7.0);
        style.spacing.interact_size = vec2(38.0, 34.0);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 14.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = POPUP;
        visuals.window_stroke = Stroke::new(1.0, PANEL_HI);
        visuals.extreme_bg_color = FIELD;
        visuals.faint_bg_color = PANEL_HI;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = ACCENT_DIM;
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        let radius = CornerRadius::same(8);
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
        visuals.widgets.active.bg_fill = ACCENT_DIM;
        visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        visuals.widgets.active.corner_radius = radius;
    });
}

fn icon_button_at(ui: &mut egui::Ui, icons: &Icons, name: &str, tip: &str, active: bool, size: Vec2) -> (Rect, bool) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let ctx = ui.ctx().clone();
    let on = ctx.animate_bool_with_time(response.id.with("on"), active, 0.18);
    let hot = ctx.animate_bool_with_time(response.id.with("hot"), response.hovered() || response.is_pointer_button_down_on(), 0.1);
    let painter = ui.painter();
    if on > 0.01 {
        for (grow, strength) in [(5.0, 16.0), (3.0, 32.0), (1.5, 58.0)] {
            painter.rect_filled(rect.expand(grow * on), 11.0 + grow, faded(ACCENT, (strength * on) as u8));
        }
    }
    painter.rect_filled(rect, 11.0, mix(mix(BUTTON, BUTTON_HOVER, hot), ACCENT_DIM, on));
    if on > 0.01 {
        painter.rect_stroke(rect, 11.0, Stroke::new(1.2, faded(ACCENT, (200.0 * on) as u8)), StrokeKind::Inside);
    }
    let tint = mix(mix(ICON, Color32::WHITE, hot), Color32::from_rgb(190, 226, 255), on);
    let side = size.x.min(size.y) * 0.5;
    icons.paint(painter, name, Rect::from_center_size(rect.center(), vec2(side, side)), tint);
    let clicked = response.on_hover_text(tip).clicked();
    (rect, clicked)
}

fn icon_button(ui: &mut egui::Ui, icons: &Icons, name: &str, tip: &str, active: bool, size: Vec2) -> bool {
    icon_button_at(ui, icons, name, tip, active, size).1
}

fn small_icon(ui: &mut egui::Ui, icons: &Icons, name: &str, tip: &str, rect: Rect, color: Color32, id: egui::Id) -> bool {
    let response = ui.interact(rect, id, Sense::click());
    let tint = if response.hovered() { Color32::WHITE } else { color };
    icons.paint(ui.painter(), name, Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), tint);
    response.on_hover_text(tip).clicked()
}

fn menu_row(ui: &mut egui::Ui, icons: &Icons, icon: &str, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(210.0, 40.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 8.0, PANEL_HI);
    }
    icons.paint(ui.painter(), icon, Rect::from_center_size(pos2(rect.min.x + 22.0, rect.center().y), vec2(20.0, 20.0)), ACCENT);
    ui.painter().text(pos2(rect.min.x + 46.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(15.0), TEXT);
    response.clicked()
}

fn section_header(ui: &mut egui::Ui, icons: &Icons, icon: &str, title: &str, open: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    ui.painter().rect_filled(rect, 0.0, PANEL_HI);
    let chevron = if open { "chevron-down" } else { "chevron-right" };
    icons.paint(ui.painter(), chevron, Rect::from_center_size(pos2(rect.min.x + 18.0, rect.center().y), vec2(16.0, 16.0)), MUTED);
    icons.paint(ui.painter(), icon, Rect::from_center_size(pos2(rect.min.x + 44.0, rect.center().y), vec2(20.0, 20.0)), ACCENT);
    ui.painter().text(pos2(rect.min.x + 64.0, rect.center().y), Align2::LEFT_CENTER, title, FontId::proportional(14.5), TEXT);
    response.clicked()
}

fn vector_row(ui: &mut egui::Ui, title: &str, value: &mut Vec3, spec: Spec, edit: &mut Edit) {
    ui.label(RichText::new(title).color(MUTED).size(12.0));
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
        for (prefix, number) in [("X ", &mut value.x), ("Y ", &mut value.y), ("Z ", &mut value.z)] {
            let response = ui.add_sized(
                vec2(width, 32.0),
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

fn slider(ui: &mut egui::Ui, label: &str, value: &mut f32, low: f32, high: f32, edit: &mut Edit) {
    ui.horizontal(|ui| {
        ui.add_sized(vec2(74.0, 28.0), egui::Label::new(RichText::new(label).color(MUTED).size(12.0)));
        ui.spacing_mut().slider_width = (ui.available_width() - 74.0).max(60.0);
        let response = ui.add(egui::Slider::new(value, low..=high).fixed_decimals(2));
        edit.track(&response);
    });
}

fn inside_check(point: Pos2, polygon: &[Pos2]) -> bool {
    let sides: Vec<f32> = (0..polygon.len())
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x)
        })
        .collect();
    sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
}

fn snapped(value: Vec3, step: f32) -> Vec3 {
    (value / step).round() * step
}

fn raw_value(tool: Tool, object: &Object, world: Vec3) -> Vec3 {
    match tool {
        Tool::Move => world,
        Tool::Rotate => object.rotation,
        _ => object.scale,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_drag(tool: Tool, snap: bool, axis: Option<usize>, object: &mut Object, raw: &mut Vec3, delta: Vec2, rig: &Rig, parent_inverse: glam::Mat4) {
    match tool {
        Tool::Move => {
            let depth = rig.depth(*raw);
            let change = match axis {
                Some(i) => {
                    let direction = AXES[i];
                    let screen = vec2(direction.dot(rig.right), -direction.dot(rig.up)) * rig.focal / depth;
                    let span = screen.length_sq();
                    if span < 1.0 { Vec3::ZERO } else { direction * (delta.x * screen.x + delta.y * screen.y) / span }
                }
                None => (rig.right * delta.x - rig.up * delta.y) * depth / rig.focal,
            };
            *raw += change;
            let world = if snap { snapped(*raw, 0.25) } else { *raw };
            object.position = parent_inverse.transform_point3(world);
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
            *raw = raw.max(Vec3::splat(0.05));
            object.scale = if snap { snapped(*raw, 0.25).max(Vec3::splat(0.25)) } else { *raw };
        }
        Tool::Select | Tool::Pan => {}
    }
}

fn tree_rows(scene: &Scene, collapsed: &HashSet<u32>) -> Vec<(u32, usize, bool)> {
    fn walk(scene: &Scene, collapsed: &HashSet<u32>, id: u32, depth: usize, rows: &mut Vec<(u32, usize, bool)>) {
        if depth > 32 {
            return;
        }
        let children = scene.children(id);
        rows.push((id, depth, !children.is_empty()));
        if !collapsed.contains(&id) {
            for child in children {
                walk(scene, collapsed, child, depth + 1, rows);
            }
        }
    }
    let known: HashSet<u32> = scene.objects.iter().map(|o| o.id).collect();
    let mut rows = Vec::new();
    for object in &scene.objects {
        if object.parent.is_none_or(|p| !known.contains(&p)) {
            walk(scene, collapsed, object.id, 0, &mut rows);
        }
    }
    rows
}

fn clean_name(text: &str) -> String {
    let cleaned: String = text.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if cleaned.is_empty() { "Untitled".into() } else { cleaned }
}

impl Aether {
    fn notify(&mut self, ctx: &egui::Context, text: &str) {
        self.notice = text.to_string();
        self.notice_until = ctx.input(|i| i.time) + 4.5;
        ctx.request_repaint_after(Duration::from_secs(5));
    }

    fn watch_copy(&mut self, ctx: &egui::Context) {
        let Some(started) = self.copy_started else { return };
        if !self.clipboard_file.exists() {
            self.copy_started = None;
            self.notify(ctx, "AI link copied");
        } else if ctx.input(|i| i.time) - started > 3.0 {
            self.copy_started = None;
            let _ = fs::remove_file(&self.clipboard_file);
            self.notify(ctx, "Copy failed");
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn watch_import(&mut self, ctx: &egui::Context, scene: &mut Scene) {
        let Some(started) = self.import_started else { return };
        let inbox = scene.dir().join("inbox");
        let mut handled = false;
        if let Ok(entries) = fs::read_dir(&inbox) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "tmp") {
                    continue;
                }
                let format = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let label = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into());
                let bytes = fs::read(&path).unwrap_or_default();
                let _ = fs::remove_file(&path);
                handled = true;
                let message = match export::import_bytes(scene, &format, &bytes, &label, 1.0) {
                    Ok(done) => done,
                    Err(error) => error,
                };
                self.notify(ctx, &message);
            }
        }
        if handled || ctx.input(|i| i.time) - started > 180.0 {
            self.import_started = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    fn start_copy(&mut self, ctx: &egui::Context) {
        let temp = self.clipboard_file.with_extension("tmp");
        let written = fs::write(&temp, self.settings.ai_url()).and_then(|_| fs::rename(&temp, &self.clipboard_file)).is_ok();
        if written {
            self.copy_started = Some(ctx.input(|i| i.time));
            ctx.request_repaint_after(Duration::from_millis(200));
        } else {
            self.notify(ctx, "Could not copy the link");
        }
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

    fn project_path(&self, scene: &Scene, name: &str) -> PathBuf {
        scene.dir().join("projects").join(format!("{}.json", clean_name(name)))
    }

    fn run(&mut self, command: Command, scene: &mut Scene, ctx: &egui::Context) {
        let locked = |scene: &Scene, id: u32| scene.get(id).is_some_and(|o| o.locked);
        match command {
            Command::Add(shape) => scene.selected = Some(scene.add(shape)),
            Command::Duplicate => {
                if let Some(copy) = scene.selected.and_then(|id| scene.duplicate(id, None)) {
                    scene.selected = Some(copy);
                }
            }
            Command::Delete(id) => {
                if locked(scene, id) {
                    self.notify(ctx, "Object is locked");
                } else {
                    scene.delete(id);
                }
            }
            Command::Select(id) => scene.selected = id,
            Command::SelectParent => {
                if let Some(parent) = scene.selected.and_then(|id| scene.get(id)).and_then(|o| o.parent) {
                    scene.selected = Some(parent);
                }
            }
            Command::Toggle(id) => {
                if let Some(object) = scene.get_mut(id) {
                    object.visible = !object.visible;
                    scene.save();
                }
            }
            Command::Lock(id) => {
                if let Some(object) = scene.get_mut(id) {
                    object.locked = !object.locked;
                    scene.save();
                }
            }
            Command::Paint(color) => {
                if let Some(id) = scene.selected.filter(|id| scene.get(*id).is_some() && !locked(scene, *id)) {
                    scene.checkpoint();
                    if let Some(object) = scene.get_mut(id) {
                        object.color = color;
                    }
                    scene.save();
                }
            }
            Command::Reset => {
                if let Some(id) = scene.selected.filter(|id| scene.get(*id).is_some() && !locked(scene, *id)) {
                    scene.checkpoint();
                    if let Some(object) = scene.get_mut(id) {
                        object.position = Vec3::ZERO;
                        object.rotation = Vec3::ZERO;
                        object.scale = Vec3::ONE;
                    }
                    scene.save();
                }
            }
            Command::Frame => match scene.selected.and_then(|id| scene.bounds(id)) {
                Some((min, max)) => {
                    scene.camera.target = (min + max) * 0.5;
                    scene.camera.distance = ((max - min).length() * 1.7).clamp(2.5, 80.0);
                }
                None => {
                    scene.camera.target = Vec3::ZERO;
                    scene.camera.distance = 8.0;
                }
            },
            Command::Undo => scene.undo(),
            Command::Redo => scene.redo(),
            Command::Group => {
                if let Some(id) = scene.selected {
                    if let Ok(group) = scene.group(&[id], None) {
                        scene.selected = Some(group);
                    }
                }
            }
            Command::Ungroup => {
                if let Some(id) = scene.selected.filter(|id| scene.get(*id).is_some_and(|o| o.shape == Shape::Group)) {
                    if scene.ungroup(id).is_err() {
                        self.notify(ctx, "Could not ungroup");
                    }
                }
            }
            Command::ToggleAi => self.toggle_ai(ctx),
            Command::NewLink => {
                self.allowed.store(false, Ordering::Relaxed);
                self.settings.renew(&self.settings_file);
                self.notify(ctx, "New link created. Turn AI on again");
            }
            Command::CopyLink => self.start_copy(ctx),
            Command::NewProject => {
                scene.clear();
                scene.name.clear();
                self.project_name = "Untitled".into();
                self.notify(ctx, "New project");
            }
            Command::SaveProject => {
                let name = clean_name(&self.project_name);
                let path = self.project_path(scene, &name);
                if let Some(folder) = path.parent() {
                    let _ = fs::create_dir_all(folder);
                }
                if scene.write_to(&path) {
                    scene.name = name.clone();
                    self.project_name = name.clone();
                    self.notify(ctx, &format!("Saved {name}"));
                } else {
                    self.notify(ctx, "Could not save the project");
                }
            }
            Command::OpenProject(path) => match scene.open_from(&path) {
                Ok(()) => {
                    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    scene.name = stem.clone();
                    self.project_name = stem.clone();
                    self.projects_open = false;
                    self.notify(ctx, &format!("Opened {stem}"));
                }
                Err(error) => self.notify(ctx, &error),
            },
            Command::DeleteProject(path) => {
                let _ = fs::remove_file(path);
            }
            Command::ExportGlb | Command::ExportObj => {
                let format = if matches!(command, Command::ExportGlb) { "glb" } else { "obj" };
                let args = json!({ "format": format, "name": clean_name(&self.project_name) });
                let message = match mcp::call(scene, "export_model", &args) {
                    Ok(blocks) => blocks.first().and_then(|b| b["text"].as_str()).unwrap_or("Exported").to_string(),
                    Err(error) => error,
                };
                self.notify(ctx, &message);
            }
            Command::ImportFile => {
                let request = scene.dir().join("import_request.txt");
                if fs::write(request, "pick").is_ok() {
                    self.import_started = Some(ctx.input(|i| i.time));
                    self.notify(ctx, "Choose a glb, gltf or obj file");
                }
            }
            Command::Collapse(id) => {
                if !self.collapsed.remove(&id) {
                    self.collapsed.insert(id);
                }
            }
        }
    }

    fn look_along(&mut self, scene: &mut Scene, index: usize) {
        let camera = &mut scene.camera;
        match index {
            0 => {
                camera.yaw = FRAC_PI_2;
                camera.pitch = 0.0;
            }
            1 => {
                camera.yaw = -FRAC_PI_2;
                camera.pitch = 0.0;
            }
            2 => camera.pitch = PITCH_LIMIT,
            3 => camera.pitch = -PITCH_LIMIT,
            4 => {
                camera.yaw = 0.0;
                camera.pitch = 0.0;
            }
            _ => {
                camera.yaw = PI;
                camera.pitch = 0.0;
            }
        }
        camera.ortho = true;
        self.view_name = Some(VIEW_NAMES[index.min(5)]);
    }

    fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "Long press or tap to select, drag to orbit, two fingers pan and zoom",
            Tool::Pan => "Drag to pan, pinch to zoom",
            Tool::Move => "Drag the object or a handle to move",
            Tool::Rotate => "Drag the object or a handle to rotate",
            Tool::Scale => "Drag up or down on the object to scale",
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, scene: &Scene, commands: &mut Vec<Command>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Aether").size(22.0).color(BRAND).extra_letter_spacing(1.6));
            ui.add_space(10.0);
            ui.menu_button("File", |ui| {
                if menu_row(ui, &self.icons, "file-plus", "New project") {
                    commands.push(Command::NewProject);
                }
                if menu_row(ui, &self.icons, "save", "Save project") {
                    commands.push(Command::SaveProject);
                }
                if menu_row(ui, &self.icons, "folder-open", "Projects") {
                    self.projects_open = true;
                }
                if menu_row(ui, &self.icons, "download", "Export GLB") {
                    commands.push(Command::ExportGlb);
                }
                if menu_row(ui, &self.icons, "download", "Export OBJ") {
                    commands.push(Command::ExportObj);
                }
                if menu_row(ui, &self.icons, "upload", "Import model") {
                    commands.push(Command::ImportFile);
                }
            });
            ui.menu_button("Add", |ui| {
                for shape in PRIMITIVES {
                    if menu_row(ui, &self.icons, shape.icon(), shape.label()) {
                        commands.push(Command::Add(shape));
                    }
                }
                if menu_row(ui, &self.icons, "group", "Group") {
                    commands.push(Command::Add(Shape::Group));
                }
                if menu_row(ui, &self.icons, "lightbulb", "Light") {
                    commands.push(Command::Add(Shape::Light));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = self.allowed.load(Ordering::Relaxed);
                let size = vec2(40.0, 34.0);
                let (rect, clicked) = icon_button_at(ui, &self.icons, "bot", "AI connection", on || self.ai_open, size);
                if clicked {
                    self.ai_open = !self.ai_open;
                }
                if on {
                    let dot = match self.link.status() {
                        Status::Online => GREEN,
                        _ => Color32::from_rgb(255, 190, 90),
                    };
                    ui.painter().circle_filled(rect.right_top() + vec2(-5.0, 6.0), 4.5, dot);
                }
                let dock = if self.dock_left { "panel-right" } else { "panel-left" };
                if icon_button(ui, &self.icons, dock, "Move panels to the other side", false, size) {
                    self.dock_left = !self.dock_left;
                }
                ui.add_enabled_ui(scene.can_redo(), |ui| {
                    if icon_button(ui, &self.icons, "redo-2", "Redo", false, size) {
                        commands.push(Command::Redo);
                    }
                });
                ui.add_enabled_ui(scene.can_undo(), |ui| {
                    if icon_button(ui, &self.icons, "undo-2", "Undo", false, size) {
                        commands.push(Command::Undo);
                    }
                });
            });
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui, scene: &Scene) {
        ui.horizontal(|ui| {
            let name = scene.selected.and_then(|id| scene.get(id)).map_or_else(|| "None".to_string(), |o| o.name.clone());
            ui.label(RichText::new(format!("Objects {}", scene.objects.len())).color(MUTED).size(12.0));
            ui.separator();
            ui.label(RichText::new(format!("Tris {}", self.triangles)).color(MUTED).size(12.0));
            ui.separator();
            ui.label(RichText::new(format!("Selected {name}")).color(MUTED).size(12.0));
            ui.separator();
            ui.label(RichText::new(self.hint()).color(MUTED).size(12.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.input(|i| i.time) < self.notice_until {
                    ui.label(RichText::new(&self.notice).color(ACCENT).size(12.5));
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
            .anchor(Align2::RIGHT_TOP, vec2(-8.0, 56.0))
            .show(ctx, |ui| {
                ui.set_width(250.0);
                let on = self.allowed.load(Ordering::Relaxed);
                let line = match (on, self.link.status()) {
                    (false, _) => "Off",
                    (true, Status::Online) => "Connected",
                    (true, Status::Connecting) => "Connecting...",
                    (true, _) => "Reconnecting...",
                };
                ui.label(RichText::new(line).size(16.0).color(if on { ACCENT } else { MUTED }));
                let wide = vec2(250.0, 42.0);
                let rows = [
                    (if on { "x" } else { "bot" }, if on { "Stop AI" } else { "Allow AI" }, Command::ToggleAi),
                    ("link", "Copy AI link", Command::CopyLink),
                    ("refresh-cw", "New link", Command::NewLink),
                ];
                for (icon, label, command) in rows {
                    let (rect, response) = ui.allocate_exact_size(wide, Sense::click());
                    ui.painter().rect_filled(rect, 10.0, if response.hovered() { BUTTON_HOVER } else { BUTTON });
                    self.icons.paint(ui.painter(), icon, Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), vec2(20.0, 20.0)), ACCENT);
                    ui.painter().text(pos2(rect.min.x + 50.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(15.0), TEXT);
                    if response.clicked() {
                        commands.push(command);
                    }
                }
                ui.label(RichText::new("Paste the AI link into any AI that supports MCP connectors. Treat it like a password.").color(MUTED).size(12.0));
            });
        self.ai_open = open;
    }

    fn projects_window(&mut self, ctx: &egui::Context, scene: &Scene, commands: &mut Vec<Command>) {
        let mut open = self.projects_open;
        egui::Window::new("Projects")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.project_name).desired_width(210.0));
                    if icon_button(ui, &self.icons, "save", "Save with this name", false, vec2(44.0, 36.0)) {
                        commands.push(Command::SaveProject);
                    }
                    if icon_button(ui, &self.icons, "file-plus", "New project", false, vec2(44.0, 36.0)) {
                        commands.push(Command::NewProject);
                    }
                });
                let folder = scene.dir().join("projects");
                let mut files: Vec<PathBuf> = fs::read_dir(folder)
                    .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect())
                    .unwrap_or_default();
                files.sort();
                if files.is_empty() {
                    ui.label(RichText::new("No saved projects yet").color(MUTED));
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for path in files {
                        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                        ui.painter().rect_filled(rect, 10.0, if response.hovered() { BUTTON_HOVER } else { BUTTON });
                        self.icons.paint(ui.painter(), "folder", Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), vec2(20.0, 20.0)), ACCENT);
                        ui.painter().text(pos2(rect.min.x + 48.0, rect.center().y), Align2::LEFT_CENTER, &name, FontId::proportional(15.0), TEXT);
                        let trash = Rect::from_center_size(pos2(rect.max.x - 24.0, rect.center().y), vec2(32.0, 32.0));
                        if small_icon(ui, &self.icons, "trash-2", "Delete project", trash, DANGER, response.id.with("delete")) {
                            commands.push(Command::DeleteProject(path.clone()));
                        } else if response.clicked() {
                            commands.push(Command::OpenProject(path.clone()));
                        }
                    }
                });
            });
        self.projects_open = open;
    }

    fn workspace(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        let area = ui.max_rect();
        self.sidebar_width = self.sidebar_width.clamp(210.0, (area.width() * 0.55).max(240.0));
        let width = self.sidebar_width;
        let (sidebar, toolbar, stage) = if self.dock_left {
            let sidebar = Rect::from_min_max(area.min, pos2(area.min.x + width, area.max.y));
            let toolbar = Rect::from_min_max(pos2(sidebar.max.x, area.min.y), pos2(sidebar.max.x + TOOLBAR_WIDTH, area.max.y));
            let stage = Rect::from_min_max(pos2(toolbar.max.x + 1.0, area.min.y), area.max);
            (sidebar, toolbar, stage)
        } else {
            let toolbar = Rect::from_min_max(area.min, pos2(area.min.x + TOOLBAR_WIDTH, area.max.y));
            let sidebar = Rect::from_min_max(pos2(area.max.x - width, area.min.y), area.max);
            let stage = Rect::from_min_max(pos2(toolbar.max.x + 1.0, area.min.y), pos2(sidebar.min.x - 1.0, area.max.y));
            (sidebar, toolbar, stage)
        };
        let bar = Rect::from_min_max(stage.min, pos2(stage.max.x, stage.min.y + VIEWPORT_BAR));
        let viewport = Rect::from_min_max(pos2(stage.min.x, bar.max.y), stage.max);
        ui.painter().rect_filled(toolbar, 0.0, PANEL);
        ui.painter().rect_filled(sidebar, 0.0, PANEL);
        ui.scope_builder(UiBuilder::new().max_rect(toolbar.shrink(8.0)), |ui| self.toolbar(ui, commands));
        ui.scope_builder(UiBuilder::new().max_rect(sidebar), |ui| self.sidebar(ui, scene, commands));
        self.viewport(ui, viewport, scene);
        self.viewport_bar(ui, bar, scene);
        let edge = if self.dock_left { sidebar.max.x } else { sidebar.min.x };
        let handle = Rect::from_center_size(pos2(edge, area.center().y), vec2(18.0, area.height()));
        let response = ui.interact(handle, egui::Id::new("sidebar-edge"), Sense::drag());
        if response.dragged() {
            let direction = if self.dock_left { 1.0 } else { -1.0 };
            self.sidebar_width += response.drag_delta().x * direction;
        }
        let grip = Rect::from_center_size(pos2(edge, area.center().y), vec2(4.0, 54.0));
        let hot = response.hovered() || response.dragged();
        ui.painter().rect_filled(grip, 2.0, if hot { ACCENT } else { faded(MUTED, 140) });
    }

    fn viewport_bar(&mut self, ui: &mut egui::Ui, rect: Rect, scene: &mut Scene) {
        ui.painter().rect_filled(rect, 0.0, PANEL_HI);
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 4.0))), |ui| {
            ui.horizontal(|ui| {
                self.icons.paint(ui.painter(), "box", Rect::from_center_size(pos2(rect.min.x + 24.0, rect.center().y), vec2(18.0, 18.0)), ACCENT);
                ui.add_space(26.0);
                ui.label(RichText::new("Object Mode").color(TEXT).size(14.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let size = vec2(38.0, 34.0);
                    let solid = self.look == Look::Solid;
                    if icon_button(ui, &self.icons, "box", "Solid shading", solid, size) {
                        self.look = Look::Solid;
                    }
                    if icon_button(ui, &self.icons, "grid-3x3", "Wireframe", !solid, size) {
                        self.look = Look::Wire;
                    }
                    ui.add_space(6.0);
                    let ortho = scene.camera.ortho;
                    let tip = if ortho { "Orthographic (tap for perspective)" } else { "Perspective (tap for orthographic)" };
                    if icon_button(ui, &self.icons, if ortho { "square" } else { "camera" }, tip, ortho, size) {
                        scene.camera.ortho = !ortho;
                        self.view_name = None;
                    }
                    if icon_button(ui, &self.icons, "crosshair", "Snap to grid and angles", self.snap, size) {
                        self.snap = !self.snap;
                    }
                    if icon_button(ui, &self.icons, "layout-grid", "Floor grid", self.show_grid, size) {
                        self.show_grid = !self.show_grid;
                    }
                });
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let size = vec2(46.0, 46.0);
                ui.vertical(|ui| {
                    let tools = [
                        (Tool::Select, "mouse-pointer-2", "Select"),
                        (Tool::Pan, "hand", "Pan"),
                        (Tool::Move, "move", "Move"),
                        (Tool::Rotate, "rotate-3d", "Rotate"),
                        (Tool::Scale, "maximize-2", "Scale"),
                    ];
                    for (tool, icon, tip) in tools {
                        if icon_button(ui, &self.icons, icon, tip, self.tool == tool, size) {
                            self.tool = tool;
                        }
                    }
                    if icon_button(ui, &self.icons, "focus", "Frame selection", false, size) {
                        commands.push(Command::Frame);
                    }
                });
                ui.vertical(|ui| {
                    for (index, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                        let active = self.axis_lock == Some(index);
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        let on = ui.ctx().animate_bool_with_time(response.id.with("axis"), active, 0.16);
                        if on > 0.01 {
                            ui.painter().rect_filled(rect.expand(3.0 * on), 13.0, faded(AXIS_COLORS[index], (46.0 * on) as u8));
                        }
                        ui.painter().rect_filled(rect, 11.0, mix(BUTTON, faded_mix(AXIS_COLORS[index]), on * 0.55));
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(18.0), AXIS_COLORS[index]);
                        if response.on_hover_text("Lock to this axis").clicked() {
                            self.axis_lock = if active { None } else { Some(index) };
                        }
                    }
                });
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        let area = ui.max_rect();
        let header = 38.0;
        let both = self.outliner_open && self.properties_open;
        let top_height = match (self.outliner_open, self.properties_open) {
            (true, true) => (area.height() * self.split).clamp(header + 60.0, area.height() - header - 80.0),
            (true, false) => area.height() - header,
            _ => header,
        };
        let top = Rect::from_min_max(area.min, pos2(area.max.x, area.min.y + top_height));
        let bottom = Rect::from_min_max(pos2(area.min.x, top.max.y + 1.0), area.max);
        ui.painter().rect_filled(top, 0.0, FIELD);
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| self.outliner(ui, scene, commands));
        ui.scope_builder(UiBuilder::new().max_rect(bottom), |ui| self.properties(ui, scene, commands));
        if both {
            let handle = Rect::from_center_size(pos2(area.center().x, top.max.y), vec2(area.width(), 18.0));
            let response = ui.interact(handle, egui::Id::new("split-handle"), Sense::drag());
            if response.dragged() {
                self.split = ((top_height + response.drag_delta().y) / area.height()).clamp(0.2, 0.75);
            }
            let hot = response.hovered() || response.dragged();
            ui.painter().rect_filled(Rect::from_center_size(handle.center(), vec2(46.0, 4.0)), 2.0, if hot { ACCENT } else { faded(MUTED, 140) });
        }
    }

    fn outliner(&mut self, ui: &mut egui::Ui, scene: &Scene, commands: &mut Vec<Command>) {
        if section_header(ui, &self.icons, "layers", "Explorer", self.outliner_open) {
            self.outliner_open = !self.outliner_open;
        }
        if !self.outliner_open {
            return;
        }
        let rows = tree_rows(scene, &self.collapsed);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if rows.is_empty() {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("The scene is empty").color(MUTED)));
            }
            for (id, depth, has_children) in rows {
                let Some(object) = scene.get(id) else { continue };
                let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let chosen = scene.selected == Some(id);
                if chosen {
                    ui.painter().rect_filled(row.shrink2(vec2(4.0, 1.0)), 8.0, ACCENT_DIM);
                    ui.painter().rect_filled(Rect::from_min_size(pos2(row.min.x + 4.0, row.min.y + 7.0), vec2(3.0, 24.0)), 2.0, ACCENT);
                } else if response.hovered() {
                    ui.painter().rect_filled(row.shrink2(vec2(4.0, 1.0)), 8.0, PANEL);
                }
                let indent = 12.0 + depth as f32 * 18.0;
                if has_children {
                    let chevron = Rect::from_center_size(pos2(row.min.x + indent + 8.0, row.center().y), vec2(28.0, 32.0));
                    let name = if self.collapsed.contains(&id) { "chevron-right" } else { "chevron-down" };
                    if small_icon(ui, &self.icons, name, "Expand or collapse", chevron, MUTED, response.id.with("fold")) {
                        commands.push(Command::Collapse(id));
                    }
                }
                let dim = if object.visible { 1.0 } else { 0.45 };
                self.icons.paint(
                    ui.painter(),
                    object.shape.icon(),
                    Rect::from_center_size(pos2(row.min.x + indent + 34.0, row.center().y), vec2(18.0, 18.0)),
                    faded(if object.shape == Shape::Group { ACCENT } else { ICON }, (255.0 * dim) as u8),
                );
                let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.max.x - 108.0, row.max.y)));
                clip.text(
                    pos2(row.min.x + indent + 52.0, row.center().y),
                    Align2::LEFT_CENTER,
                    &object.name,
                    FontId::proportional(14.0),
                    faded(TEXT, (255.0 * dim) as u8),
                );
                let slot = |n: f32| Rect::from_center_size(pos2(row.max.x - 20.0 - 34.0 * n, row.center().y), vec2(32.0, 32.0));
                if small_icon(ui, &self.icons, "trash-2", "Delete", slot(0.0), faded(DANGER, 200), response.id.with("del")) {
                    commands.push(Command::Delete(id));
                }
                let (lock_icon, lock_tint) = if object.locked { ("lock", ACCENT) } else { ("lock-open", MUTED) };
                if small_icon(ui, &self.icons, lock_icon, "Lock", slot(1.0), lock_tint, response.id.with("lock")) {
                    commands.push(Command::Lock(id));
                }
                let (eye_icon, eye_tint) = if object.visible { ("eye", ICON) } else { ("eye-off", MUTED) };
                if small_icon(ui, &self.icons, eye_icon, "Show or hide", slot(2.0), eye_tint, response.id.with("eye")) {
                    commands.push(Command::Toggle(id));
                }
                if response.clicked() {
                    commands.push(Command::Select(Some(id)));
                }
            }
            ui.add_space(8.0);
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, scene: &mut Scene, commands: &mut Vec<Command>) {
        if section_header(ui, &self.icons, "sliders-horizontal", "Properties", self.properties_open) {
            self.properties_open = !self.properties_open;
        }
        if !self.properties_open {
            return;
        }
        let Some(id) = scene.selected.filter(|id| scene.get(*id).is_some()) else {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Select an object to edit it").color(MUTED)));
            return;
        };
        let snapshot = scene.objects.clone();
        let mut edit = Edit::default();
        let has_parent = scene.get(id).is_some_and(|o| o.parent.is_some());
        if let Some(object) = scene.get_mut(id) {
            let locked = object.locked;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    Frame::new().inner_margin(12).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.icons.paint(ui.painter(), object.shape.icon(), Rect::from_center_size(ui.cursor().min + vec2(14.0, 17.0), vec2(22.0, 22.0)), ACCENT);
                            ui.add_space(32.0);
                            let response = ui.add(egui::TextEdit::singleline(&mut object.name).desired_width(f32::INFINITY));
                            edit.track(&response);
                        });
                        ui.add_enabled_ui(!locked, |ui| {
                            let location = Spec { speed: 0.02, low: -1000.0, high: 1000.0, suffix: "", decimals: 2 };
                            let rotation = Spec { speed: 0.5, low: -100000.0, high: 100000.0, suffix: "°", decimals: 1 };
                            let size = Spec { speed: 0.01, low: 0.01, high: 1000.0, suffix: "", decimals: 2 };
                            vector_row(ui, "Location", &mut object.position, location, &mut edit);
                            vector_row(ui, "Rotation", &mut object.rotation, rotation, &mut edit);
                            vector_row(ui, "Scale", &mut object.scale, size, &mut edit);
                            ui.add_space(4.0);
                            ui.label(RichText::new("Color").color(MUTED).size(12.0));
                            ui.horizontal_wrapped(|ui| {
                                for color in SWATCHES {
                                    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                                    ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(color[0], color[1], color[2]));
                                    if object.color == color {
                                        ui.painter().rect_stroke(rect.expand(2.0), 9.0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
                                    }
                                    if response.clicked() {
                                        commands.push(Command::Paint(color));
                                    }
                                }
                                let picker = ui.color_edit_button_srgb(&mut object.color);
                                edit.burst(&picker);
                            });
                            if object.shape == Shape::Light {
                                ui.add_space(4.0);
                                slider(ui, "Intensity", &mut object.intensity, 0.0, 10.0, &mut edit);
                                slider(ui, "Range", &mut object.range, 0.5, 50.0, &mut edit);
                            } else if object.shape != Shape::Group {
                                ui.add_space(6.0);
                                ui.label(RichText::new("Material").color(ACCENT).size(13.0));
                                slider(ui, "Roughness", &mut object.material.roughness, 0.0, 1.0, &mut edit);
                                slider(ui, "Metallic", &mut object.material.metallic, 0.0, 1.0, &mut edit);
                                slider(ui, "Glow", &mut object.material.emissive, 0.0, 4.0, &mut edit);
                                slider(ui, "Opacity", &mut object.material.opacity, 0.05, 1.0, &mut edit);
                                ui.label(RichText::new("Texture").color(MUTED).size(12.0));
                                ui.horizontal_wrapped(|ui| {
                                    let none = object.material.texture.is_none();
                                    if ui.add(Button::new("None").selected(none)).clicked() {
                                        object.material.texture = None;
                                        edit.tap();
                                    }
                                    for name in render::TEXTURES {
                                        let current = object.material.texture.as_deref() == Some(name);
                                        if ui.add(Button::new(name).selected(current)).clicked() {
                                            object.material.texture = Some(name.to_string());
                                            edit.tap();
                                        }
                                    }
                                });
                                if object.material.texture.is_some() {
                                    slider(ui, "Pattern size", &mut object.material.texture_scale, 0.2, 20.0, &mut edit);
                                    ui.label(RichText::new("Pattern color").color(MUTED).size(12.0));
                                    ui.horizontal_wrapped(|ui| {
                                        for color in SWATCHES {
                                            let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                            ui.painter().rect_filled(rect, 7.0, Color32::from_rgb(color[0], color[1], color[2]));
                                            if object.material.texture_color == color {
                                                ui.painter().rect_stroke(rect.expand(2.0), 8.0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
                                            }
                                            if response.clicked() {
                                                object.material.texture_color = color;
                                                edit.tap();
                                            }
                                        }
                                    });
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            let size = vec2(44.0, 40.0);
                            if icon_button(ui, &self.icons, "copy", "Duplicate", false, size) {
                                commands.push(Command::Duplicate);
                            }
                            if icon_button(ui, &self.icons, "group", "Group", false, size) {
                                commands.push(Command::Group);
                            }
                            if object.shape == Shape::Group && icon_button(ui, &self.icons, "x", "Ungroup", false, size) {
                                commands.push(Command::Ungroup);
                            }
                            if has_parent && icon_button(ui, &self.icons, "folder-open", "Select parent", false, size) {
                                commands.push(Command::SelectParent);
                            }
                            if icon_button(ui, &self.icons, "rotate-ccw", "Reset transform", false, size) {
                                commands.push(Command::Reset);
                            }
                            if icon_button(ui, &self.icons, "trash-2", "Delete", false, size) {
                                commands.push(Command::Delete(id));
                            }
                        });
                    });
                });
        }
        let now = ui.input(|i| i.time);
        if edit.changed {
            if edit.burst {
                if now - self.last_burst > 0.8 {
                    scene.remember(snapshot);
                }
                self.last_burst = now;
            } else if !self.editing {
                scene.remember(snapshot);
                self.editing = true;
            }
        }
        if edit.ended && (self.editing || edit.burst) {
            scene.save();
            self.editing = false;
        }
    }

    fn begin_drag(&self, press: Option<Pos2>, rig: &Rig, rect: Rect, picked: Option<u32>, scene: &mut Scene) -> Drag {
        if self.tool == Tool::Pan {
            return Drag::Pan;
        }
        let transforming = matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale);
        let Some(press) = press else { return Drag::Orbit };
        let Some(id) = scene.selected.filter(|_| transforming) else { return Drag::Orbit };
        if scene.get(id).is_none_or(|o| o.locked) {
            return Drag::Orbit;
        }
        let origin = scene.world_position(id, true);
        let reach = HANDLE_REACH * rig.depth(origin) / rig.focal;
        let axis = AXES.iter().position(|direction| {
            rig.project(origin + *direction * reach).is_some_and(|(x, y, _)| (rect.min + vec2(x, y)).distance(press) < 28.0)
        });
        let on_object = picked.is_some_and(|p| scene.is_inside(p, id));
        if axis.is_none() && !on_object {
            return Drag::Orbit;
        }
        let world = scene.world_position(id, false);
        let raw = scene.get(id).map(|o| raw_value(self.tool, o, world)).unwrap_or(Vec3::ZERO);
        scene.checkpoint();
        Drag::Transform { axis, raw }
    }

    fn advance(&mut self, delta: Vec2, rig: &Rig, scene: &mut Scene) {
        match &mut self.drag {
            Drag::Orbit => {
                if self.view_name.take().is_some() {
                    scene.camera.ortho = false;
                }
                scene.camera.yaw -= delta.x * 0.01;
                scene.camera.pitch = (scene.camera.pitch + delta.y * 0.01).clamp(-PITCH_LIMIT, PITCH_LIMIT);
            }
            Drag::Pan => {
                let per_pixel = scene.camera.distance / rig.focal;
                scene.camera.target += (rig.up * delta.y - rig.right * delta.x) * per_pixel;
            }
            Drag::Transform { axis, raw } => {
                let chosen = (*axis).or(self.axis_lock);
                if let Some(id) = scene.selected {
                    let parent_inverse = scene.parent_world(id, false).inverse();
                    if let Some(object) = scene.get_mut(id) {
                        apply_drag(self.tool, self.snap, chosen, object, raw, delta, rig, parent_inverse);
                    }
                }
            }
            Drag::Idle => {}
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui, rect: Rect, scene: &mut Scene) {
        let response = ui.interact(rect, egui::Id::new("viewport"), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let scale = self.render_scale;
        let (w, h) = (((rect.width() * scale) as usize).max(48), ((rect.height() * scale) as usize).max(48));
        let started = Instant::now();
        let output = render::render(
            scene,
            w,
            h,
            &render::Options { wire: self.look == Look::Wire, grid: self.show_grid, highlight: scene.selected, supersample: 1, settled: false },
        );
        let seconds = started.elapsed().as_secs_f32();
        if seconds > 0.055 {
            self.render_scale = (self.render_scale * 0.88).max(0.5);
        } else if seconds < 0.022 {
            self.render_scale = (self.render_scale * 1.04).min(1.6);
        }
        self.triangles = output.triangles;
        let image = egui::ColorImage::from_rgba_unmultiplied([output.width, output.height], &output.rgba);
        match &mut self.viewport_texture {
            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
            None => self.viewport_texture = Some(ui.ctx().load_texture("viewport", image, egui::TextureOptions::LINEAR)),
        }
        if let Some(texture) = &self.viewport_texture {
            painter.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        let rig = Rig::new(&scene.camera, rect.width(), rect.height());
        let project = |p: Vec3| rig.project(p).map(|(x, y, _)| rect.min + vec2(x, y));
        let pick = |pos: Pos2| -> Option<u32> {
            if output.ids.is_empty() {
                return None;
            }
            let x = ((pos.x - rect.min.x) / rect.width() * output.width as f32) as usize;
            let y = ((pos.y - rect.min.y) / rect.height() * output.height as f32) as usize;
            if x < output.width && y < output.height { Some(output.ids[y * output.width + x]).filter(|id| *id != 0) } else { None }
        };

        let mut light_hits: Vec<(u32, Pos2)> = Vec::new();
        for object in scene.objects.iter().filter(|o| o.shape == Shape::Light && scene.is_visible(o.id)) {
            if let Some(at) = project(scene.world_position(object.id, true)) {
                let tint = Color32::from_rgb(object.color[0], object.color[1], object.color[2]);
                let chosen = scene.selected == Some(object.id);
                painter.circle_filled(at, 17.0, faded(tint, 40));
                if chosen {
                    painter.circle_stroke(at, 19.0, Stroke::new(2.0, ACCENT));
                }
                self.icons.paint(&painter, "lightbulb", Rect::from_center_size(at, vec2(22.0, 22.0)), tint);
                light_hits.push((object.id, at));
            }
        }

        if let Some(id) = scene.selected.filter(|id| scene.get(*id).is_some()) {
            let position = scene.world_position(id, true);
            if let Some(origin) = project(position) {
                if matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale) {
                    let reach = HANDLE_REACH * rig.depth(position) / rig.focal;
                    for (index, direction) in AXES.iter().enumerate() {
                        let Some(tip) = project(position + *direction * reach) else { continue };
                        let dim = self.axis_lock.is_some_and(|locked| locked != index);
                        let color = if dim { faded(AXIS_COLORS[index], 90) } else { AXIS_COLORS[index] };
                        painter.line_segment([origin, tip], Stroke::new(2.4, color));
                        match self.tool {
                            Tool::Scale => painter.rect_filled(Rect::from_center_size(tip, vec2(13.0, 13.0)), 2.0, color),
                            Tool::Rotate => painter.circle_stroke(tip, 9.0, Stroke::new(2.8, color)),
                            _ => painter.circle_filled(tip, 9.0, color),
                        };
                    }
                }
                painter.circle_filled(origin, 4.5, ACCENT);
                painter.circle_stroke(origin, 7.5, Stroke::new(1.2, faded(ACCENT, 140)));
            }
        }

        let name = scene.selected.and_then(|id| scene.get(id)).map_or_else(String::new, |o| o.name.clone());
        let kind = if scene.camera.ortho { "Orthographic" } else { "Perspective" };
        let title = format!("{} {kind}", self.view_name.unwrap_or("User"));
        painter.text(rect.min + vec2(14.0, 12.0), Align2::LEFT_TOP, title, FontId::proportional(14.0), Color32::from_rgba_unmultiplied(235, 240, 248, 220));
        let caption = if name.is_empty() { "Scene".to_string() } else { format!("Scene | {name}") };
        painter.text(rect.min + vec2(14.0, 32.0), Align2::LEFT_TOP, caption, FontId::proportional(12.0), faded(MUTED, 230));

        let center = pos2(rect.max.x - 64.0, rect.min.y + 70.0);
        let radius = 40.0;
        painter.circle_filled(center, radius + 18.0, Color32::from_black_alpha(50));
        let mut balls: Vec<(f32, usize, Pos2)> = DIRECTIONS
            .iter()
            .enumerate()
            .map(|(index, direction)| {
                let at = center + vec2(direction.dot(rig.right), -direction.dot(rig.up)) * radius;
                (direction.dot(rig.back), index, at)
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
                painter.circle_filled(*at, 11.5, color);
                painter.text(*at, Align2::CENTER_CENTER, ["X", "Y", "Z"][index / 2], FontId::proportional(12.0), Color32::from_rgb(18, 20, 24));
            } else {
                painter.circle_filled(*at, 8.5, color.gamma_multiply(0.45));
                painter.circle_stroke(*at, 8.5, Stroke::new(1.0, color));
            }
        }

        if response.clicked() {
            if let Some(tap) = response.interact_pointer_pos() {
                if let Some((_, index, _)) = balls.iter().rev().find(|(_, _, at)| at.distance(tap) < 17.0) {
                    self.look_along(scene, *index);
                } else if let Some((id, _)) = light_hits.iter().find(|(_, at)| at.distance(tap) < 20.0) {
                    scene.selected = Some(*id);
                } else {
                    scene.selected = pick(tap);
                }
            }
        }

        let (down, still, press_start, origin, now) =
            ui.input(|i| (i.pointer.primary_down(), i.pointer.is_still(), i.pointer.press_start_time(), i.pointer.press_origin(), i.time));
        if !down {
            self.long_done = false;
        } else if response.is_pointer_button_down_on() && still && !self.long_done && matches!(self.drag, Drag::Idle) {
            if let (Some(start), Some(at)) = (press_start, origin) {
                if now - start > 0.5 {
                    self.long_done = true;
                    scene.selected = pick(at);
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                }
            }
        }

        let zoom = ui.input(|i| i.zoom_delta());
        scene.camera.distance = (scene.camera.distance / zoom).clamp(1.0, 80.0);
        if let Some(touch) = ui.input(|i| i.multi_touch()) {
            self.drag = Drag::Idle;
            let per_pixel = scene.camera.distance / rig.focal;
            scene.camera.target += (rig.up * touch.translation_delta.y - rig.right * touch.translation_delta.x) * per_pixel;
            return;
        }
        if response.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin());
            let picked = press.and_then(pick);
            self.drag = self.begin_drag(press, &rig, rect, picked, scene);
        }
        if response.dragged() {
            self.advance(response.drag_delta(), &rig, scene);
        }
        if response.drag_stopped() {
            if matches!(self.drag, Drag::Transform { .. }) {
                scene.save();
            }
            self.drag = Drag::Idle;
        }
    }
}

fn faded_mix(color: Color32) -> Color32 {
    mix(Color32::from_rgb(26, 28, 33), color, 0.45)
}

impl eframe::App for Aether {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.watch_copy(&ctx);
        let shared = self.scene.clone();
        let mut scene = shared.lock().unwrap_or_else(|e| e.into_inner());
        self.watch_import(&ctx, &mut scene);
        if scene.tick(ctx.input(|i| i.stable_dt)) {
            ctx.request_repaint();
        }
        let mut commands: Vec<Command> = Vec::new();
        egui::Panel::top("header")
            .frame(Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(12, 5)))
            .show(ui, |ui| {
                ui.set_height(HEADER_HEIGHT + 6.0);
                self.header(ui, &scene, &mut commands);
            });
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.status_bar(ui, &scene));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| self.workspace(ui, &mut scene, &mut commands));
        self.ai_window(&ctx, &mut commands);
        self.projects_window(&ctx, &scene, &mut commands);
        for command in commands {
            self.run(command, &mut scene, &ctx);
        }
        if scene.selected.is_some_and(|id| scene.get(id).is_none()) {
            scene.selected = None;
        }
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let folder = app.internal_data_path().unwrap_or_default();
    let file = folder.join("scene.json");
    let settings_file = folder.join("link.json");
    let clipboard_file = folder.join("clipboard.txt");
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let result = eframe::run_native(
        "Aether",
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            let icons = Icons::load(&cc.egui_ctx);
            Ok(Box::new(Aether {
                scene: Arc::new(Mutex::new(Scene::load(file))),
                allowed: Arc::default(),
                server_running: false,
                link: Link::default(),
                settings: Settings::load(&settings_file),
                settings_file,
                clipboard_file,
                copy_started: None,
                import_started: None,
                ai_open: false,
                projects_open: false,
                project_name: "Untitled".into(),
                notice: String::new(),
                notice_until: 0.0,
                icons,
                viewport_texture: None,
                render_scale: 1.2,
                triangles: 0,
                tool: Tool::Select,
                axis_lock: None,
                drag: Drag::Idle,
                editing: false,
                last_burst: 0.0,
                long_done: false,
                look: Look::Solid,
                show_grid: true,
                snap: false,
                view_name: None,
                dock_left: false,
                sidebar_width: 300.0,
                split: 0.4,
                outliner_open: true,
                properties_open: true,
                collapsed: HashSet::new(),
            }))
        }),
    );
    if let Err(error) = result {
        panic!("{error}");
    }
}
