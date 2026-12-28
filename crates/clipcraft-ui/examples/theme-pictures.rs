//! Draws every theme with sample entries into PNG files, for the README. No
//! window opens and nothing is read from the screen or the clipboard: egui's
//! triangles are filled in memory.
//!
//! `cargo run --release -p clipcraft-ui --example theme-pictures -- docs/themes`

use std::collections::HashMap;
use std::path::Path;

use clipcraft_core::{Captured, Entry, EntryKind, ImageMeta};
use clipcraft_ui::{HistoryPanel, ThemeId, install_theme};
use egui::epaint::{ClippedPrimitive, ImageData, ImageDelta, Mesh, Primitive, Vertex};
use egui::{Color32, ColorImage, Context, Pos2, RawInput, Rect, TextureId, TexturesDelta, Vec2, ViewportId, pos2};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

/// Pixels per point, for sharp text on high-resolution screens.
const SCALE: f32 = 1.5;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args().nth(1).ok_or("usage: theme-pictures <folder>")?;
    std::fs::create_dir_all(&folder)?;
    let photo = sunset(480, 300);
    let photo_png = png(480, 300, &photo)?;
    let entries = samples(photo_png.len() as u64);
    for theme in ThemeId::ALL {
        let size = theme.window_size().0;
        let picture = draw(size, |panel, ctx| panel.set_theme(ctx, theme), &entries, &photo_png);
        let path = Path::new(&folder).join(format!("{}.png", theme.slug()));
        std::fs::write(&path, png(picture.size[0], picture.size[1], &bytes(&picture))?)?;
        println!("{} {}x{}", path.display(), picture.size[0], picture.size[1]);
    }
    Ok(())
}

/// Harmless entries of every kind, newest first.
fn samples(photo_bytes: u64) -> Vec<Entry> {
    let entry = |id, text: &str| Entry {
        id,
        kind: Captured::Text(text.to_owned()).kind(),
        text: text.to_owned(),
        label: None,
        pinned: false,
        created_at: 0,
        used_at: 0,
        image: None,
        rich: false,
        image_text: String::new(),
    };
    let photo = ImageMeta { width: 480, height: 300, bytes: photo_bytes };
    vec![
        Entry { kind: EntryKind::Image, image: Some(photo), ..entry(1, "") },
        entry(2, "#FF6842"),
        Entry { rich: true, ..entry(3, "Autumn poster ideas") },
        entry(4, "https://egui.rs"),
        Entry { pinned: true, label: Some("Reply to clients".into()), ..entry(5, "Thank you, the files are ready.") },
        entry(6, "cargo test --workspace"),
        entry(7, "hsl(199, 89%, 48%)"),
        entry(8, "Print on thick paper"),
        Entry { pinned: true, ..entry(9, "#2B2D42") },
        entry(10, "Chào buổi sáng! Hẹn gặp lúc 9 giờ."),
    ]
}

/// A made-up picture: a sun over hills.
fn sunset(width: usize, height: usize) -> Vec<u8> {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let mut color = mix([64.0, 56.0, 120.0], [255.0, 158.0, 92.0], (v * 1.4).min(1.0));
            if (u - 0.62).hypot((v - 0.52) * height as f32 / width as f32) < 0.09 {
                color = [255.0, 226.0, 150.0];
            }
            for (base, swing, speed, shade) in
                [(0.66, 0.05, 6.0, [140.0, 74.0, 104.0]), (0.8, 0.06, 9.0, [58.0, 40.0, 78.0])]
            {
                if v > base + swing * (u * speed).sin() {
                    color = shade;
                }
            }
            rgba.extend(color.map(|c| c as u8));
            rgba.push(255);
        }
    }
    rgba
}

/// The panel as it looks once nothing moves any more.
fn draw(size: Vec2, set_up: impl Fn(&mut HistoryPanel, &Context), entries: &[Entry], photo: &[u8]) -> ColorImage {
    let ctx = Context::default();
    install_theme(&ctx);
    let mut panel = HistoryPanel::default();
    set_up(&mut panel, &ctx);
    let mut textures = Textures::default();
    let mut last = Vec::new();
    for frame in 0..6 {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(f64::from(frame) * 0.3),
            ..RawInput::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(SCALE);
        let output = ctx.run_ui(input, |ui| {
            panel.show(ui, entries, false, &mut |_, _| Some(photo.to_vec()));
        });
        textures.update(output.textures_delta);
        last = ctx.tessellate(output.shapes, output.pixels_per_point);
    }
    let pixels = size * SCALE;
    let mut picture = ColorImage::filled([pixels.x as usize, pixels.y as usize], Color32::TRANSPARENT);
    for primitive in &last {
        fill(&mut picture, primitive, &textures.0);
    }
    picture
}

#[derive(Default)]
struct Textures(HashMap<TextureId, ColorImage>);

impl Textures {
    fn update(&mut self, mut delta: TexturesDelta) {
        let parts = std::mem::take(&mut delta.set).into_iter().flat_map(|(id, parts)| parts.into_iter().map(move |part| (id, part)));
        for (id, ImageDelta { image: ImageData::Color(image), pos, .. }) in parts {
            let Some([left, top]) = pos else {
                self.0.insert(id, image.as_ref().clone());
                continue;
            };
            let whole = self.0.get_mut(&id).expect("a part of a known texture");
            for (y, row) in image.pixels.chunks(image.size[0]).enumerate() {
                let start = (top + y) * whole.size[0] + left;
                whole.pixels[start..start + row.len()].copy_from_slice(row);
            }
        }
        for id in std::mem::take(&mut delta.free) {
            self.0.remove(&id);
        }
    }
}

fn fill(picture: &mut ColorImage, primitive: &ClippedPrimitive, textures: &HashMap<TextureId, ColorImage>) {
    let Primitive::Mesh(mesh) = &primitive.primitive else { return };
    let Some(texture) = textures.get(&mesh.texture_id) else { return };
    let whole = Rect::from_min_size(Pos2::ZERO, Vec2::new(picture.size[0] as f32, picture.size[1] as f32));
    let clip = (primitive.clip_rect * SCALE).round().intersect(whole);
    for corners in mesh.indices.chunks(3) {
        fill_triangle(picture, clip, corner_vertices(mesh, corners), texture);
    }
}

fn corner_vertices(mesh: &Mesh, corners: &[u32]) -> [Vertex; 3] {
    let mut vertices = [0, 1, 2].map(|i| {
        let vertex = mesh.vertices[corners[i] as usize];
        Vertex { pos: vertex.pos * SCALE, ..vertex }
    });
    if doubled_area(vertices[0].pos, vertices[1].pos, vertices[2].pos) < 0.0 {
        vertices.swap(1, 2);
    }
    vertices
}

/// Positive if the corners run clockwise. In double precision, so that long
/// thin triangles do not claim pixels beside them.
fn doubled_area(a: Pos2, b: Pos2, c: Pos2) -> f64 {
    let [ax, ay, bx, by, cx, cy] = [a.x, a.y, b.x, b.y, c.x, c.y].map(f64::from);
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn fill_triangle(picture: &mut ColorImage, clip: Rect, corners: [Vertex; 3], texture: &ColorImage) {
    let [a, b, c] = corners.map(|vertex| vertex.pos);
    let area = doubled_area(a, b, c);
    let bounds = Rect::from_points(&[a, b, c]).intersect(clip);
    if area <= 0.0 || !bounds.is_positive() {
        return;
    }
    // A pixel on the edge two triangles share belongs to one of them only.
    let edges = [(b, c), (c, a), (a, b)].map(|(from, to)| {
        let owns_edge = (from.y == to.y && to.x > from.x) || to.y < from.y;
        (from, to, owns_edge)
    });
    for y in bounds.top().floor() as usize..(bounds.bottom().ceil() as usize).min(clip.bottom() as usize) {
        for x in bounds.left().floor() as usize..(bounds.right().ceil() as usize).min(clip.right() as usize) {
            let center = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let weights = edges.map(|(from, to, owns_edge)| {
                let weight = doubled_area(from, to, center);
                (weight > 0.0 || (weight == 0.0 && owns_edge)).then_some((weight / area) as f32)
            });
            let [Some(u), Some(v), Some(w)] = weights else { continue };
            if !clip.contains(center) {
                continue;
            }
            let source = shade(&corners, [u, v, w], texture);
            let pixel = &mut picture.pixels[y * picture.size[0] + x];
            *pixel = over(source, *pixel);
        }
    }
}

/// The colour of a point in a triangle: its vertices' colours times the
/// texture, both with premultiplied alpha.
fn shade(corners: &[Vertex; 3], weights: [f32; 3], texture: &ColorImage) -> [f32; 4] {
    let mut color = [0.0; 4];
    let mut uv = Vec2::ZERO;
    for (vertex, weight) in corners.iter().zip(weights) {
        uv += vertex.uv.to_vec2() * weight;
        for (sum, channel) in color.iter_mut().zip(vertex.color.to_array()) {
            *sum += f32::from(channel) * weight;
        }
    }
    let texel = sample(texture, uv);
    [0, 1, 2, 3].map(|i| color[i] * texel[i] / 255.0)
}

/// The texture at `uv`, blended between the four nearest pixels.
fn sample(texture: &ColorImage, uv: Vec2) -> [f32; 4] {
    let [width, height] = texture.size;
    let (x, y) = (uv.x * width as f32 - 0.5, uv.y * height as f32 - 0.5);
    let (left, top) = (x.floor(), y.floor());
    let mut color = [0.0; 4];
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let weight = (1.0 - (x - left - dx).abs()) * (1.0 - (y - top - dy).abs());
        let column = (left + dx).clamp(0.0, width as f32 - 1.0) as usize;
        let row = (top + dy).clamp(0.0, height as f32 - 1.0) as usize;
        for (sum, channel) in color.iter_mut().zip(texture.pixels[row * width + column].to_array()) {
            *sum += f32::from(channel) * weight;
        }
    }
    color
}

fn over(source: [f32; 4], below: Color32) -> Color32 {
    let rest = 1.0 - source[3] / 255.0;
    let below = below.to_array();
    let [r, g, b, a] = [0, 1, 2, 3].map(|i| (source[i] + f32::from(below[i]) * rest).round().min(255.0) as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

fn bytes(picture: &ColorImage) -> Vec<u8> {
    picture.pixels.iter().flat_map(Color32::to_srgba_unmultiplied).collect()
}

fn png(width: usize, height: usize, rgba: &[u8]) -> image::ImageResult<Vec<u8>> {
    let mut file = Vec::new();
    PngEncoder::new_with_quality(&mut file, CompressionType::Best, FilterType::Adaptive).write_image(
        rgba,
        width as u32,
        height as u32,
        ExtendedColorType::Rgba8,
    )?;
    Ok(file)
}
