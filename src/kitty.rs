//! Kitty graphics protocol presentation for smooth, low-bandwidth scenes.
//!
//! Terminals such as Ghostty, Kitty, WezTerm, and Konsole can display true
//! pixel images via the Kitty graphics protocol (`ESC_G ... ESC\`). Termforge
//! encodes the scene framebuffer as a compressed PNG and streams it as chunked
//! graphics commands. Supported terminals are detected from the environment;
//! set `TERMFORGE_GRAPHICS=kitty` to force it or `TERMFORGE_GRAPHICS=cell` to
//! disable it.

use std::env;
use std::io::Write;

use crate::caps::cell_pixel_size;

const CHUNK_SIZE: usize = 4096;

/// A rendered scene image positioned at a terminal cell rectangle.
/// Pixels are top-down packed RGB8 (3 bytes/pixel) or RGBA8 (4 bytes/pixel).
#[derive(Debug, Clone)]
pub struct SceneImage {
    pub x: i32,
    pub y: i32,
    pub cols: i32,
    pub rows: i32,
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    pub has_alpha: bool,
    /// When true, a source smaller than the terminal cell rectangle is
    /// nearest-upscaled before encoding. When false, the terminal scales it
    /// (useful for smooth gradients scaled with linear filtering).
    pub upscale: bool,
}

/// One frame of Kitty image layers. Layer 0 is rendered below layer 1.
#[derive(Debug, Clone)]
pub struct SceneFrame {
    pub layers: Vec<SceneImage>,
}

/// True when the current terminal supports Kitty graphics and presentation is
/// not disabled by the environment.
pub fn available_from_env() -> bool {
    match crate::env::string("TERMFORGE_GRAPHICS", "HATCHWICK_GRAPHICS")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "cell" | "cells" | "off" | "0" | "false" | "no" => return false,
        "kitty" | "image" | "graphics" => return true,
        _ => {}
    }
    if env::var_os("TMUX").is_some() {
        return false;
    }
    let term = env::var("TERM").unwrap_or_default().to_ascii_lowercase();
    let program = env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    term.contains("kitty")
        || term.contains("ghostty")
        || term.contains("wezterm")
        || program.contains("kitty")
        || program.contains("ghostty")
        || program.contains("wezterm")
        || env::var_os("KITTY_WINDOW_ID").is_some()
        || env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
        || env::var_os("WEZTERM_EXECUTABLE").is_some()
}

/// True when the terminal supports stacked Kitty image placements with
/// z-index and alpha, enabling a smooth scaled background layer plus a crisp
/// transparent foreground layer.
pub fn layered_available_from_env() -> bool {
    if !available_from_env() {
        return false;
    }
    let term = env::var("TERM").unwrap_or_default().to_ascii_lowercase();
    let program = env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    term.contains("ghostty")
        || program.contains("ghostty")
        || env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
        || term.contains("kitty")
        || program.contains("kitty")
        || env::var_os("KITTY_WINDOW_ID").is_some()
}

/// Append commands to show a single scene image.
pub fn push_scene_image(out: &mut Vec<u8>, image: &SceneImage, replace: bool) {
    push_scene_layers(out, std::slice::from_ref(image), replace);
}

/// Append commands to show all layers of a scene frame.
pub fn push_scene_frame(out: &mut Vec<u8>, frame: &SceneFrame, replace: bool) {
    push_scene_layers(out, &frame.layers, replace);
}

fn push_scene_layers(out: &mut Vec<u8>, layers: &[SceneImage], replace: bool) {
    let tmux = env::var_os("TMUX").is_some();
    if replace {
        push_delete_ids(out, tmux);
    }
    let total_layers = layers.len().min(2);
    for (index, image) in layers.iter().take(2).enumerate() {
        write_cursor(out, image.x, image.y);
        let png = encode_scene_png(image);
        let encoded = base64_encode(&png);
        let total = encoded.len().div_ceil(CHUNK_SIZE).max(1);
        let image_id = index as u32 + 1;
        let z = if total_layers > 1 {
            if index == 0 { -1 } else { 1 }
        } else {
            0
        };
        for chunk_index in 0..total {
            let start = chunk_index * CHUNK_SIZE;
            let end = (start + CHUNK_SIZE).min(encoded.len());
            let chunk = encoded.get(start.min(encoded.len())..end).unwrap_or(&[]);
            let last = chunk_index + 1 == total;
            let mut control = if chunk_index == 0 {
                format!(
                    "a=T,f=100,t=d,q=2,i={image_id},p={image_id},z={z},c={},r={},m={}",
                    image.cols.max(1),
                    image.rows.max(1),
                    u8::from(!last)
                )
            } else {
                format!("m={}", u8::from(!last))
            };
            if chunk_index == 0 && chunk.is_empty() {
                control.push_str(",m=0");
            }
            push_apc_payload(out, control.as_bytes(), chunk, tmux);
        }
    }
}

pub fn push_delete_image(out: &mut Vec<u8>) {
    let tmux = env::var_os("TMUX").is_some();
    push_delete_ids(out, tmux);
}

fn push_delete_ids(out: &mut Vec<u8>, tmux: bool) {
    for image_id in 1..=2u32 {
        let control = format!("a=d,d=I,i={image_id},q=2");
        push_apc(out, control.as_bytes(), tmux);
    }
}
fn push_apc(out: &mut Vec<u8>, control: &[u8], tmux: bool) {
    if !tmux {
        out.extend_from_slice(b"\x1b_G");
        out.extend_from_slice(control);
        out.extend_from_slice(b"\x1b\\");
        return;
    }
    out.extend_from_slice(b"\x1bPtmux;");
    push_tmux_escaped(out, b"\x1b_G");
    push_tmux_escaped(out, control);
    push_tmux_escaped(out, b"\x1b\\");
    out.extend_from_slice(b"\x1b\\");
}

fn push_apc_payload(out: &mut Vec<u8>, control: &[u8], payload: &[u8], tmux: bool) {
    if !tmux {
        out.reserve(control.len() + payload.len() + 6);
        out.extend_from_slice(b"\x1b_G");
        out.extend_from_slice(control);
        out.push(b';');
        out.extend_from_slice(payload);
        out.extend_from_slice(b"\x1b\\");
        return;
    }
    out.extend_from_slice(b"\x1bPtmux;");
    push_tmux_escaped(out, b"\x1b_G");
    push_tmux_escaped(out, control);
    push_tmux_escaped(out, b";");
    push_tmux_escaped(out, payload);
    push_tmux_escaped(out, b"\x1b\\");
    out.extend_from_slice(b"\x1b\\");
}

fn push_tmux_escaped(out: &mut Vec<u8>, bytes: &[u8]) {
    out.reserve(bytes.len() + bytes.len() / 8);
    for byte in bytes {
        if *byte == 0x1b {
            out.push(0x1b);
        }
        out.push(*byte);
    }
}
fn write_cursor(out: &mut Vec<u8>, x: i32, y: i32) {
    let col = x.max(0) as u16 + 1;
    let row = y.max(0) as u16 + 1;
    let _ = write!(out, "\x1b[{row};{col}H");
}

const MAX_IMAGE_PIXELS: u32 = 1_200_000;

fn encode_scene_png(image: &SceneImage) -> Vec<u8> {
    let width = image.width.max(0) as u32;
    let height = image.height.max(0) as u32;
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let channels = if image.has_alpha { 4 } else { 3 };
    if image.upscale
        && let Some((target_w, target_h)) = target_image_size(image.cols, image.rows)
        && (target_w, target_h) != (width, height)
    {
        let up = upscale_to(&image.pixels, width, height, target_w, target_h, channels);
        return encode_png(&up, target_w, target_h, channels);
    }
    encode_png(&image.pixels, width, height, channels)
}

/// Pixel dimensions for a scene image rendered into a terminal cell rectangle,
/// or `None` when the terminal has not reported its cell pixel size. The size
/// is capped to keep per-frame encoding and terminal output affordable.
pub fn target_image_size(cols: i32, rows: i32) -> Option<(u32, u32)> {
    let (cell_w, cell_h) = cell_pixel_size()?;
    Some(fit_image_size(cols, rows, cell_w, cell_h))
}

fn fit_image_size(cols: i32, rows: i32, cell_w: u32, cell_h: u32) -> (u32, u32) {
    let cols = cols.max(1) as u32;
    let rows = rows.max(1) as u32;
    let mut width = cols * cell_w;
    let mut height = rows * cell_h;
    if width * height > MAX_IMAGE_PIXELS {
        let scale = ((MAX_IMAGE_PIXELS as f64) / f64::from(width * height)).sqrt();
        width = ((width as f64 * scale).round() as u32).max(1);
        height = ((height as f64 * scale).round() as u32).max(1);
    }
    (width, height)
}

fn upscale_to(
    pixels: &[u8],
    width: u32,
    height: u32,
    target_w: u32,
    target_h: u32,
    channels: usize,
) -> Vec<u8> {
    if width == 0 || height == 0 || target_w == 0 || target_h == 0 || channels == 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; (target_w * target_h) as usize * channels];
    for dy in 0..target_h {
        let sy = dy * height / target_h;
        for dx in 0..target_w {
            let sx = dx * width / target_w;
            let src = ((sy * width + sx) as usize) * channels;
            let dst = ((dy * target_w + dx) as usize) * channels;
            if let (Some(source), Some(target)) = (
                pixels.get(src..src + channels),
                out.get_mut(dst..dst + channels),
            ) {
                target.copy_from_slice(source);
            }
        }
    }
    out
}

/// Encode top-down packed RGB8/RGBA8 as a PNG using the PNG Up filter. The
/// filter turns smooth gradients and repeated horizontal runs into deltas that
/// zlib compresses both smaller and faster than unfiltered rows.
fn encode_png(pixels: &[u8], width: u32, height: u32, channels: usize) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let stride = width as usize * channels;
    let expected = stride * height as usize;
    if pixels.len() < expected {
        return Vec::new();
    }
    let row_len = stride + 1;
    let mut raw = vec![0u8; row_len * height as usize];
    for y in 0..height as usize {
        let out = &mut raw[y * row_len..(y + 1) * row_len];
        out[0] = 2;
        let row = &pixels[y * stride..(y + 1) * stride];
        if y == 0 {
            out[1..].copy_from_slice(row);
        } else {
            let up = &pixels[(y - 1) * stride..y * stride];
            for x in 0..stride {
                out[1 + x] = row[x].wrapping_sub(up[x]);
            }
        }
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 4);
    let mut png = Vec::with_capacity(compressed.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    let color_type = if channels == 4 { 6 } else { 2 };
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &compressed);
    push_chunk(&mut png, b"IEND", &[]);
    png
}
fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFF_u32;
    crc = crc32_update(crc, kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut index = 0usize;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 != 0 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        let index = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC_TABLE[index];
    }
    crc
}
fn base64_encode(bytes: &[u8]) -> Vec<u8> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize]);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize]);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize]);
        } else {
            out.push(b'=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3F) as usize]);
        } else {
            out.push(b'=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_examples() {
        assert_eq!(base64_encode(b"Man"), b"TWFu");
        assert_eq!(base64_encode(b"Ma"), b"TWE=");
        assert_eq!(base64_encode(b"M"), b"TQ==");
    }

    #[test]
    fn png_has_valid_signature_chunks_and_filters() {
        let rgb = vec![255u8; 4 * 4 * 3];
        let png = encode_png(&rgb, 4, 4, 3);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.windows(4).any(|window| window == b"IHDR"));
        assert!(png.windows(4).any(|window| window == b"IDAT"));
        assert!(png.windows(4).any(|window| window == b"IEND"));
        let ihdr_len = u32::from_be_bytes([png[8], png[9], png[10], png[11]]);
        assert_eq!(ihdr_len, 13);
        // The IDAT zlib stream must inflate to filtered RGB scanlines.
        let idat_start = 8 + 12 + 13;
        let idat_len = u32::from_be_bytes([
            png[idat_start],
            png[idat_start + 1],
            png[idat_start + 2],
            png[idat_start + 3],
        ]) as usize;
        let idat = &png[idat_start + 8..idat_start + 8 + idat_len];
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(idat).expect("valid zlib");
        assert_eq!(raw.len(), 4 * (1 + 4 * 3));
        assert!(raw.chunks(13).all(|row| row[0] == 2));
    }

    #[test]
    fn image_chunks_stay_within_kitty_chunk_limit() {
        let mut out = Vec::new();
        let image = SceneImage {
            x: 0,
            y: 1,
            cols: 80,
            rows: 20,
            width: 160,
            height: 40,
            pixels: vec![120; 160 * 40 * 3],
            has_alpha: false,
            upscale: false,
        };
        push_scene_image(&mut out, &image, false);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("a=T"));
        assert!(text.contains("f=100"));
        assert!(text.contains("i=1"));
        // Every transmitted payload chunk must fit within the protocol limit.
        for part in text.split("\x1b_G").skip(1) {
            let payload = part.split('\x1b').next().unwrap_or("");
            if let Some((_, data)) = payload.split_once(';') {
                assert!(data.len() <= CHUNK_SIZE);
            }
        }
    }

    #[test]
    fn image_size_matches_cells_and_respects_pixel_cap() {
        assert_eq!(fit_image_size(95, 45, 10, 21), (950, 945));
        let (width, height) = fit_image_size(400, 200, 10, 21);
        assert!(width * height <= MAX_IMAGE_PIXELS);
        assert!(width > 0 && height > 0);
    }

    #[test]
    fn nearest_upscale_repeats_source_pixels() {
        let rgb = [
            255u8, 0, 0, 0, 255, 0, // red, green
            0, 0, 255, 255, 255, 255, // blue, white
        ];
        let out = upscale_to(&rgb, 2, 2, 6, 4, 3);
        assert_eq!(out.len(), 6 * 4 * 3);
        assert_eq!(&out[0..3], &[255, 0, 0]);
        assert_eq!(&out[3..6], &[255, 0, 0]);
        assert_eq!(&out[9..12], &[0, 255, 0]);
    }

    #[test]
    fn delete_clears_both_layer_image_ids() {
        let mut out = Vec::new();
        push_delete_image(&mut out);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("a=d,d=I,i=1,q=2"));
        assert!(text.contains("a=d,d=I,i=2,q=2"));
    }

    #[test]
    fn rgba_overlay_png_uses_color_type_six_and_up_filter() {
        let rgba = vec![200u8; 4 * 3 * 4];
        let png = encode_png(&rgba, 4, 3, 4);
        assert_eq!(png[25], 6);
        let idat_start = 8 + 12 + 13;
        let idat_len = u32::from_be_bytes([
            png[idat_start],
            png[idat_start + 1],
            png[idat_start + 2],
            png[idat_start + 3],
        ]) as usize;
        let idat = &png[idat_start + 8..idat_start + 8 + idat_len];
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(idat).expect("valid zlib");
        assert_eq!(raw.len(), 3 * (1 + 4 * 4));
        assert!(raw.chunks(17).all(|row| row[0] == 2));
    }

    #[test]
    fn two_layer_frame_emits_distinct_ids_and_z_order() {
        let mut out = Vec::new();
        let layer = |pixels: Vec<u8>, has_alpha: bool| SceneImage {
            x: 0,
            y: 1,
            cols: 10,
            rows: 5,
            width: 4,
            height: 2,
            pixels,
            has_alpha,
            upscale: false,
        };
        let frame = SceneFrame {
            layers: vec![
                layer(vec![10; 4 * 2 * 3], false),
                layer(vec![20; 4 * 2 * 4], true),
            ],
        };
        push_scene_frame(&mut out, &frame, false);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("i=1,p=1,z=-1"));
        assert!(text.contains("i=2,p=2,z=1"));
    }
}
