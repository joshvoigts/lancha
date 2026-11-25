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

/// A dark rounded square with a green ring and dot: a service that is up.
#[cfg(target_os = "macos")]
fn icon_pixel(x: f32, y: f32, size: f32) -> [u8; 4] {
    let center = size / 2.0;
    let distance = ((x - center).powi(2) + (y - center).powi(2)).sqrt();

    // Rounded-square coverage, antialiased over roughly one pixel.
    let half = center - size * 0.06;
    let radius = size * 0.22;
    let dx = (x - center).abs() - (half - radius);
    let dy = (y - center).abs() - (half - radius);
    let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
    let alpha = (-outside).clamp(0.0, 1.0);

    let ring = (distance - size * 0.23).abs() <= size * 0.05;
    let dot = distance <= size * 0.10;
    let [r, g, b] = if ring || dot {
        [48u8, 209, 88]
    } else {
        [30u8, 30, 34]
    };

    [r, g, b, (alpha * 255.0) as u8]
}
