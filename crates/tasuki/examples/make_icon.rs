//! Renders `assets/tasuki.svg` into `assets/tasuki.ico`, the icon the build
//! script embeds in `tasuki.exe` for Explorer, the taskbar and shortcuts.
//!
//! Run it after changing the SVG: `cargo run --example make_icon`.
//!
//! The images are stored as 32-bit BMPs (an ICO format every Windows version
//! reads) rather than PNGs, so this needs no image-encoding crate.

use eframe::egui;
use std::path::Path;
use std::process::ExitCode;

/// The sizes Windows asks for at 100% to 200% scaling, up to the large
/// Explorer view.
const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let svg = match std::fs::read(root.join("assets/tasuki.svg")) {
        Ok(svg) => svg,
        Err(error) => {
            eprintln!("could not read assets/tasuki.svg: {error}");
            return ExitCode::FAILURE;
        }
    };

    let mut images = Vec::new();
    for size in SIZES {
        let hint = egui::SizeHint::Size {
            width: size,
            height: size,
            maintain_aspect_ratio: true,
        };
        match egui_extras::image::load_svg_bytes_with_size(&svg, hint, &Default::default()) {
            Ok(image) if image.resolution() == [size as usize, size as usize] => {
                images.push((size, bmp(&image)));
            }
            Ok(image) => {
                eprintln!("{size} px came out as {:?}", image.resolution());
                return ExitCode::FAILURE;
            }
            Err(error) => {
                eprintln!("could not render {size} px: {error}");
                return ExitCode::FAILURE;
            }
        }
    }

    let out = root.join("assets/tasuki.ico");
    match std::fs::write(&out, ico(&images)) {
        Ok(()) => {
            println!("wrote {}", out.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("could not write {}: {error}", out.display());
            ExitCode::FAILURE
        }
    }
}

/// One icon image: a BITMAPINFOHEADER, the pixels bottom-up in BGRA, then
/// the 1-bit AND mask (all zero, since the alpha channel does the work).
fn bmp(image: &egui::ColorImage) -> Vec<u8> {
    let [width, height] = image.resolution();
    let mask_row = width.div_ceil(32) * 4;
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes()); // header size
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(2 * height as i32).to_le_bytes()); // image and mask
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&[0; 24]); // BI_RGB, sizes, resolution, palette
    for row in image.pixels().chunks(width).rev() {
        for pixel in row {
            let [r, g, b, a] = pixel.to_srgba_unmultiplied();
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out.resize(out.len() + mask_row * height, 0);
    out
}

/// An ICO file: ICONDIR, one ICONDIRENTRY per image, then the images.
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]); // reserved, type 1 = icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in images {
        // 256 is written as 0, since the field is one byte.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}
