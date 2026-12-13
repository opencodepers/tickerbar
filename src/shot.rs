//! `--render-shot`: draw the bar (and panel) with egui, then rasterise the
//! tessellated triangles to a PNG. No window, no GPU and no display needed.

use crate::app::App;
use eframe::egui::{
    self, Color32, Pos2, Rect,
    epaint::{ClippedPrimitive, Primitive, TextureId, Vertex},
};
use std::collections::HashMap;
use std::path::Path;

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

/// Draw one offscreen frame to learn how many rows the strip needs at this
/// width, so a bar render is never cut in half.
pub fn bar_rows(app: &mut App, width: f32) -> usize {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 160.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.draw_ui(ui, &ctx);
    });
    out.textures_delta.clear();
    app.bar_rows
}

/// Render three frames (so fonts and the panel's animation settle) and write
/// the last one to `path`, on a neutral backdrop.
pub fn render_png(app: &mut App, path: &Path, width: f32, height: f32, ppp: f32) -> Result<(), String> {
    let ppp = if ppp > 0.0 { ppp } else { 2.0 };
    let backdrop = Color32::from_rgb(0x2E, 0x32, 0x38);
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut textures: HashMap<TextureId, Tex> = HashMap::new();
    let mut prims = Vec::new();
    for frame in 0..3 {
        let time = 1.0 + frame as f64 * 0.4;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
            time: Some(time),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0.0, backdrop);
            app.now = time;
            let ctx = ui.ctx().clone();
            app.draw_ui(ui, &ctx);
        });
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                upload(&mut textures, *id, delta);
            }
        }
        out.textures_delta.clear(); // the atlas now lives in `textures`
        prims = ctx.tessellate(std::mem::take(&mut out.shapes), ppp);
    }
    let pixels = rasterize(&prims, &textures, width, height, ppp);
    write_png(
        path,
        (width * ppp).round() as u32,
        (height * ppp).round() as u32,
        &pixels,
    )
}

/// Copy a texture delta into the software texture cache (full or partial update).
fn upload(map: &mut HashMap<TextureId, Tex>, id: TextureId, delta: &egui::epaint::ImageDelta) {
    let [w, h] = delta.image.resolution();
    if w == 0 || h == 0 {
        return;
    }
    let egui::epaint::ImageData::Color(image) = &delta.image;
    let tex = map.entry(id).or_insert_with(|| Tex {
        w,
        h,
        px: vec![Color32::TRANSPARENT; w * h],
    });
    if delta.pos.is_none() {
        tex.w = w;
        tex.h = h;
        tex.px = vec![Color32::TRANSPARENT; w * h];
    }
    let [ox, oy] = delta.pos.unwrap_or([0, 0]);
    for row in 0..h {
        for col in 0..w {
            let (x, y) = (ox + col, oy + row);
            if x < tex.w && y < tex.h {
                tex.px[y * tex.w + x] = image.pixels()[row * w + col];
            }
        }
    }
}

fn edge(a: Pos2, b: Pos2, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}

/// Bilinear coverage from the glyph atlas (white pixels, coverage in alpha).
fn sample(tex: &Tex, u: f32, v: f32) -> f32 {
    let (x, y) = (u * tex.w as f32 - 0.5, v * tex.h as f32 - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |ix: f32, iy: f32| {
        let cx = (ix as i32).clamp(0, tex.w as i32 - 1) as usize;
        let cy = (iy as i32).clamp(0, tex.h as i32 - 1) as usize;
        tex.px[cy * tex.w + cx].a() as f32 / 255.0
    };
    let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
    let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn rasterize(
    prims: &[ClippedPrimitive],
    textures: &HashMap<TextureId, Tex>,
    width: f32,
    height: f32,
    ppp: f32,
) -> Vec<u8> {
    let (w, h) = ((width * ppp).round() as usize, (height * ppp).round() as usize);
    let mut buf = vec![0.0f32; w * h * 4]; // premultiplied RGBA
    for prim in prims {
        let Primitive::Mesh(mesh) = &prim.primitive else {
            continue;
        };
        let tex = textures.get(&mesh.texture_id);
        for tri in mesh.indices.chunks_exact(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            fill(&mut buf, w, h, &v, tex, prim.clip_rect, ppp);
        }
    }
    // Un-premultiply, because PNG stores straight alpha.
    let mut out = Vec::with_capacity(w * h * 4);
    for p in buf.chunks_exact(4) {
        let a = p[3].clamp(0.0, 1.0);
        let to_byte = |v: f32| (v / a.max(1e-5) * 255.0).clamp(0.0, 255.0) as u8;
        out.extend([to_byte(p[0]), to_byte(p[1]), to_byte(p[2]), (a * 255.0) as u8]);
    }
    out
}

/// Fill one triangle with interpolated colour and atlas coverage, clipped.
fn fill(buf: &mut [f32], w: usize, h: usize, v: &[&Vertex; 3], tex: Option<&Tex>, clip: Rect, ppp: f32) {
    let p: Vec<Pos2> = v.iter().map(|v| v.pos * ppp).collect();
    let area = edge(p[0], p[1], p[2].x, p[2].y);
    if area.abs() < 1e-7 {
        return;
    }
    let x0 = p
        .iter()
        .map(|q| q.x)
        .fold(f32::MAX, f32::min)
        .max(clip.left() * ppp)
        .floor()
        .max(0.0) as usize;
    let x1 = p
        .iter()
        .map(|q| q.x)
        .fold(f32::MIN, f32::max)
        .min(clip.right() * ppp)
        .ceil()
        .min(w as f32) as usize;
    let y0 = p
        .iter()
        .map(|q| q.y)
        .fold(f32::MAX, f32::min)
        .max(clip.top() * ppp)
        .floor()
        .max(0.0) as usize;
    let y1 = p
        .iter()
        .map(|q| q.y)
        .fold(f32::MIN, f32::max)
        .min(clip.bottom() * ppp)
        .ceil()
        .min(h as f32) as usize;
    let inv = 1.0 / area;
    for y in y0..y1 {
        for x in x0..x1 {
            let (sx, sy) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = edge(p[1], p[2], sx, sy) * inv;
            let w1 = edge(p[2], p[0], sx, sy) * inv;
            let w2 = edge(p[0], p[1], sx, sy) * inv;
            if w0 < -0.002 || w1 < -0.002 || w2 < -0.002 {
                continue;
            }
            let mix = |f: fn(&Vertex) -> u8| -> f32 {
                (f(v[0]) as f32 * w0 + f(v[1]) as f32 * w1 + f(v[2]) as f32 * w2) / 255.0
            };
            let mut alpha = mix(|c| c.color.a());
            if let Some(tex) = tex {
                let u = v[0].uv.x * w0 + v[1].uv.x * w1 + v[2].uv.x * w2;
                let vv = v[0].uv.y * w0 + v[1].uv.y * w1 + v[2].uv.y * w2;
                alpha *= sample(tex, u, vv);
            }
            if alpha <= 0.001 {
                continue;
            }
            let keep = 1.0 - alpha;
            let o = (y * w + x) * 4;
            let (r, g, b) = (mix(|c| c.color.r()), mix(|c| c.color.g()), mix(|c| c.color.b()));
            buf[o] = r * alpha + buf[o] * keep;
            buf[o + 1] = g * alpha + buf[o + 1] * keep;
            buf[o + 2] = b * alpha + buf[o + 2] * keep;
            buf[o + 3] = alpha + buf[o + 3] * keep;
        }
    }
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {dir:?}: {e}"))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("could not create the PNG: {e}"))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("PNG header failed: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("PNG write failed: {e}"))
}
