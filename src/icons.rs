use crate::icons_list::SOURCES;
use eframe::egui::{self, Color32, Painter, Rect, pos2};
use std::collections::HashMap;

const RASTER_SIZE: u32 = 96;

pub struct Icons {
    textures: HashMap<&'static str, egui::TextureHandle>,
}

fn rasterize(svg: &str) -> Option<egui::ColorImage> {
    let source = svg.replace("currentColor", "#ffffff");
    let tree = resvg::usvg::Tree::from_str(&source, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(RASTER_SIZE, RASTER_SIZE)?;
    let scale = RASTER_SIZE as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(egui::ColorImage::from_rgba_premultiplied([RASTER_SIZE as usize, RASTER_SIZE as usize], pixmap.data()))
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let mut textures = HashMap::new();
        for (name, svg) in SOURCES {
            if let Some(image) = rasterize(svg) {
                textures.insert(*name, ctx.load_texture(*name, image, egui::TextureOptions::LINEAR));
            }
        }
        Self { textures }
    }

    pub fn paint(&self, painter: &Painter, name: &str, rect: Rect, tint: Color32) {
        if let Some(texture) = self.textures.get(name) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, tint);
        }
    }
}
