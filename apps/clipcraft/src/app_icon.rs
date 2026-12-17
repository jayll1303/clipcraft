//! The ClipCraft icon, drawn in code: a coral rounded square holding a white
//! clipboard sheet.

pub const SIZE: u32 = 32;

/// RGBA pixels of the icon, `SIZE` × `SIZE`.
pub fn rgba() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            pixels.extend_from_slice(&pixel(x as f32 + 0.5, y as f32 + 0.5));
        }
    }
    pixels
}

pub fn icon_data() -> eframe::egui::IconData {
    eframe::egui::IconData { rgba: rgba(), width: SIZE, height: SIZE }
}

fn pixel(x: f32, y: f32) -> [u8; 4] {
    const CORAL: [u8; 4] = [255, 104, 66, 255];
    const PAPER: [u8; 4] = [255, 255, 255, 255];
    const CLIP: [u8; 4] = [60, 40, 36, 255];
    if !inside_rounded(x, y, 1.0, 1.0, 31.0, 31.0, 7.0) {
        return [0, 0, 0, 0];
    }
    if inside_rounded(x, y, 12.0, 4.5, 20.0, 9.5, 2.0) {
        return CLIP;
    }
    if inside_rounded(x, y, 8.0, 7.0, 24.0, 27.0, 2.5) {
        let line = (13.0..14.5).contains(&y) || (17.0..18.5).contains(&y) || (21.0..22.5).contains(&y);
        return if line && (11.0..21.0).contains(&x) { CORAL } else { PAPER };
    }
    CORAL
}

fn inside_rounded(x: f32, y: f32, left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> bool {
    if x < left || x > right || y < top || y > bottom {
        return false;
    }
    let cx = x.clamp(left + radius, right - radius);
    let cy = y.clamp(top + radius, bottom - radius);
    (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius
}
