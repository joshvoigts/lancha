//! Tauri embeds `icons/icon.png` into the binary at compile time and refuses to
//! build without it. Drawing a placeholder here keeps the repo free of committed
//! images; drop your own PNG in place (or run `cargo tauri icon`) to replace it.

fn main() {
    #[cfg(target_os = "macos")]
    {
        ensure_icon();
        tauri_build::build();
    }
}

#[cfg(target_os = "macos")]
fn ensure_icon() {
    use png::{BitDepth, ColorType, Encoder};
    use std::fs::{self, File};
    use std::io::BufWriter;
    use std::path::Path;

    let path = Path::new("icons/icon.png");
    println!("cargo:rerun-if-changed=icons");

    if path.exists() {
        return;
    }

    fs::create_dir_all("icons").expect("could not create icons/");

    let size = 64u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            rgba.extend(icon_pixel(x as f32 + 0.5, y as f32 + 0.5, size as f32));
        }
    }

    let file = File::create(path).expect("could not create icons/icon.png");
    let mut encoder = Encoder::new(BufWriter::new(file), size, size);
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    encoder
        .write_header()
        .expect("could not write PNG header")
        .write_image_data(&rgba)
        .expect("could not write PNG data");
}

/// A dark rounded square holding three job rows — a status dot and a label bar
/// each, the top one running. It reads as a list of jobs, like the window does.
#[cfg(target_os = "macos")]
fn icon_pixel(x: f32, y: f32, size: f32) -> [u8; 4] {
    const BACKGROUND: [u8; 3] = [30, 30, 34];
    const ROW: [u8; 3] = [236, 236, 238];
    const IDLE: [u8; 3] = [104, 104, 112];
    const LIVE: [u8; 3] = [48, 209, 88];

    let center = size / 2.0;

    // Rounded-square coverage, antialiased over roughly one pixel.
    let half = center - size * 0.06;
    let corner = size * 0.22;
    let alpha = coverage(signed_box(x, y, center, center, half, half, corner));
    if alpha <= 0.0 {
        return [0, 0, 0, 0];
    }

    let pitch = size * 0.17;
    let dot_x = size * 0.33;
    let dot_radius = size * 0.055;
    let bar_x = size * 0.595;
    let bar_half_width = size * 0.13;
    let bar_half_height = size * 0.035;

    let mut rgb = BACKGROUND;
    for row in 0..3 {
        let cy = center + (row as f32 - 1.0) * pitch;
        let dot = coverage(signed_circle(x, y, dot_x, cy, dot_radius));
        let bar = coverage(signed_box(
            x,
            y,
            bar_x,
            cy,
            bar_half_width,
            bar_half_height,
            bar_half_height,
        ));
        rgb = blend(rgb, if row == 0 { LIVE } else { IDLE }, dot);
        rgb = blend(rgb, ROW, bar);
    }

    [rgb[0], rgb[1], rgb[2], (alpha * 255.0).round() as u8]
}

/// Signed distance to a circle: negative inside.
#[cfg(target_os = "macos")]
fn signed_circle(x: f32, y: f32, cx: f32, cy: f32, radius: f32) -> f32 {
    (x - cx).hypot(y - cy) - radius
}

/// Signed distance to a rounded box: negative inside.
#[cfg(target_os = "macos")]
fn signed_box(x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32, radius: f32) -> f32 {
    let qx = (x - cx).abs() - (hx - radius);
    let qy = (y - cy).abs() - (hy - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Turns a signed distance into pixel coverage.
#[cfg(target_os = "macos")]
fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

#[cfg(target_os = "macos")]
fn blend(base: [u8; 3], top: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        let base = base[i] as f32;
        (base + (top[i] as f32 - base) * amount).round() as u8
    })
}
