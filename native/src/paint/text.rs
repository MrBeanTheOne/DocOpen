//! The text tool: an ordinary text field over the picture while typing, then the same
//! letters in the picture itself.
use super::view::View;
use crate::canvas::{Area, Canvas, Ink, Px};
use crate::shell::raster::Raster;
use egui::epaint::text::{Fonts, LayoutJob, TextOptions};
use egui::epaint::{ClippedPrimitive, ClippedShape, ImageDelta, TessellationOptions, Tessellator, TextShape};
use egui::*;

/// Name shown, file in Windows' font folder.
pub const FONTS: [(&str, &str); 7] = [
    ("Segoe UI", ""), ("Arial", "arial.ttf"), ("Georgia", "georgia.ttf"), ("Times New Roman", "times.ttf"),
    ("Courier New", "cour.ttf"), ("Comic Sans", "comic.ttf"), ("Impact", "impact.ttf"),
];

/// Text being typed; not in the picture yet.
pub struct TextBox {
    /// Top left corner, in picture pixels.
    pub at: (f32, f32),
    pub text: String,
    pub focus: bool,
}

/// How the letters look; the tool's current settings.
pub struct Look {
    pub font: usize,
    /// In picture pixels.
    pub size: f32,
    pub color: Px,
}

fn family(ctx: &Context, font: usize) -> FontFamily {
    if font == 0 {
        return FontFamily::Proportional; // the font of the window itself
    }
    let (name, file) = FONTS[font];
    let family = FontFamily::Name(name.into());
    if !ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        crate::theme::add_font(ctx, family.clone(), file);
    }
    family
}

impl TextBox {
    /// Returns true when the field was left, which finishes the text.
    pub fn show(&mut self, ui: &mut Ui, id: Id, view: View, width: usize, look: &Look, accent: Color32) -> bool {
        let family = family(ui.ctx(), look.font);
        if !ui.fonts(|f| f.definitions().families.contains_key(&family)) {
            ui.request_repaint();
            return false; // a new font is there from the next frame on
        }
        let room = ((width as f32 - self.at.0) * view.unit()).max(40.0);
        let field = TextEdit::multiline(&mut self.text)
            .id(id)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .font(FontId::new(look.size * view.unit(), family))
            .text_color(Color32::from_rgb(look.color[0], look.color[1], look.color[2]))
            .desired_rows(1)
            .desired_width(room);
        let place = Rect::from_min_size(view.to_screen(self.at.0, self.at.1), vec2(room, f32::INFINITY));
        let r = ui.scope_builder(UiBuilder::new().max_rect(place), |ui| ui.add(field)).inner;
        ui.painter().rect_stroke(r.rect.expand(3.0), 2.0, Stroke::new(1.0, accent), StrokeKind::Outside);
        if std::mem::take(&mut self.focus) {
            r.request_focus();
            return false;
        }
        r.lost_focus()
    }

    /// Draws the letters into the picture.
    pub fn draw(&self, ctx: &Context, canvas: &mut Canvas, look: &Look) {
        let family = family(ctx, look.font);
        let known = ctx.fonts(|f| f.definitions().clone());
        if self.text.trim().is_empty() || !known.families.contains_key(&family) {
            return;
        }
        // Its own set of fonts, because the picture has its own scale: one point is one pixel.
        let mut fonts = Fonts::new(TextOptions::default(), known);
        let room = (canvas.pixels().w as f32 - self.at.0).max(1.0);
        let job = LayoutJob::simple(self.text.clone(), FontId::new(look.size, family), Color32::WHITE, room);
        let galley = fonts.with_pixels_per_point(1.0).layout_job(job);
        let (dx, dy) = (self.at.0.floor(), self.at.1.floor());
        // Letters may lean out of their box a little.
        let pad = (look.size / 2.0).ceil();
        let size = galley.rect.size() + Vec2::splat(pad * 2.0);
        let (w, h) = (size.x.ceil() as usize, size.y.ceil() as usize);

        // White on black: what comes out is how much of each pixel the letters cover.
        let clip_rect = Rect::from_min_size(Pos2::ZERO, size);
        let shape = Shape::Text(TextShape::new(pos2(pad, pad) - galley.rect.min.to_vec2(), galley, Color32::WHITE));
        let atlas = fonts.image();
        let options = TessellationOptions { feathering: false, ..Default::default() };
        let shapes = vec![ClippedShape::new(clip_rect, shape)];
        let meshes: Vec<ClippedPrimitive> = Tessellator::new(1.0, options, atlas.resolution(), vec![]).tessellate_shapes(shapes);
        let mut raster = Raster::default();
        raster.set_texture(TextureId::default(), &ImageDelta::full(atlas, TextureOptions::LINEAR));
        let mut cover = vec![0u32; w * h];
        raster.paint(&mut cover, w, 1.0, &meshes);

        let area = Area { x: (dx - pad) as i32, y: (dy - pad) as i32, w: w as i32, h: h as i32 };
        canvas.draw(area, Ink::Color(look.color), |x, y| {
            let (x, y) = ((x as i32 - area.x) as usize, (y as i32 - area.y) as usize);
            if x < w && y < h { (cover[y * w + x] & 0xff) as f32 / 255.0 } else { 0.0 }
        });
    }
}
