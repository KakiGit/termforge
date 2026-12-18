//! Kitty graphics protocol presentation for smooth, low-bandwidth scenes.
//!
//! Terminals such as Ghostty, Kitty, WezTerm, and Konsole can display true
//! pixel images via the Kitty graphics protocol (`ESC_G ... ESC\`). Termforge
//! encodes the scene framebuffer as a compressed PNG, upscales it gently with
//! bilinear filtering for smooth gradients, and streams it as chunked graphics
//! commands. Supported terminals are detected from the environment; set
//! `HATCHWICK_GRAPHICS=kitty` to force it or `HATCHWICK_GRAPHICS=cell` to
//! disable it.

use std::env;
use std::io::Write;

const KITTY_IMAGE_ID: u32 = 1;
const CHUNK_SIZE: usize = 4096;
const UPSCALE: u32 = 2;

/// A rendered scene image positioned at a terminal cell rectangle.
#[derive(Debug, Clone)]
pub struct SceneImage {
    pub x: i32,
    pub y: i32,
    pub cols: i32,
    pub rows: i32,
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// True when the current terminal supports Kitty graphics and presentation is
/// not disabled by the environment.
pub fn available_from_env() -> bool {
    match env::var("HATCHWICK_GRAPHICS")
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

/// Append commands to show `image` and replace any previous scene image.
pub fn push_scene_image(out: &mut Vec<u8>, image: &SceneImage, replace: bool) {
    let tmux = env::var_os("TMUX").is_some();
    if replace {
        push_apc(out, b"a=d,d=I,i=1,q=2", tmux);
    }
    write_cursor(out, image.x, image.y);
    let png = encode_scene_png(image);
    let encoded = base64_encode(&png);
    let chunks: Vec<&[u8]> = encoded.chunks(CHUNK_SIZE).collect();
    let total = chunks.len().max(1);
    for (index, chunk) in chunks.into_iter().enumerate() {
        let last = index + 1 == total;
        let mut control = if index == 0 {
            format!(
                "a=T,f=100,t=d,q=2,i={KITTY_IMAGE_ID},c={},r={},m={}",
                image.cols.max(1),
                image.rows.max(1),
                u8::from(!last)
            )
        } else {
            format!("m={}", u8::from(!last))
        };
        if index == 0 && chunk.is_empty() {
            control.push_str(",m=0");
        }
        let mut command = Vec::with_capacity(control.len() + chunk.len() + 2);
        command.push(b';');
        command.extend_from_slice(chunk);
        push_apc_with_payload(out, control.as_bytes(), &command, tmux);
    }
}

pub fn push_delete_image(out: &mut Vec<u8>) {
    let tmux = env::var_os("TMUX").is_some();
    push_apc(out, b"a=d,d=I,i=1,q=2", tmux);
}

fn push_apc(out: &mut Vec<u8>, control: &[u8], tmux: bool) {
    let mut sequence = Vec::with_capacity(control.len() + 8);
    sequence.extend_from_slice(b"\x1b_G");
    sequence.extend_from_slice(control);
    sequence.extend_from_slice(b"\x1b\\");
    push_terminal_sequence(out, &sequence, tmux);
}

fn push_apc_with_payload(out: &mut Vec<u8>, control: &[u8], payload: &[u8], tmux: bool) {
    let mut sequence = Vec::with_capacity(control.len() + payload.len() + 8);
    sequence.extend_from_slice(b"\x1b_G");
    sequence.extend_from_slice(control);
    sequence.extend_from_slice(payload);
    sequence.extend_from_slice(b"\x1b\\");
    push_terminal_sequence(out, &sequence, tmux);
}

fn push_terminal_sequence(out: &mut Vec<u8>, sequence: &[u8], tmux: bool) {
    if !tmux {
        out.extend_from_slice(sequence);
        return;
    }
    // tmux passthrough: DCS tmux; ... ST, with ESC bytes doubled.
    out.extend_from_slice(b"\x1bPtmux;");
    for byte in sequence {
        if *byte == 0x1b {
            out.push(0x1b);
        }
        out.push(*byte);
    }
    out.extend_from_slice(b"\x1b\\");
}

fn write_cursor(out: &mut Vec<u8>, x: i32, y: i32) {
    let col = x.max(0) as u16 + 1;
    let row = y.max(0) as u16 + 1;
    let _ = write!(out, "\x1b[{row};{col}H");
}

fn encode_scene_png(image: &SceneImage) -> Vec<u8> {
    let width = image.width.max(0) as u32;
    let height = image.height.max(0) as u32;
    let (rgba, out_w, out_h) = upscale_bilinear(&image.rgba, width, height, UPSCALE);
    encode_png(&rgba, out_w, out_h)
}

fn upscale_bilinear(rgba: &[u8], width: u32, height: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    if width == 0 || height == 0 || factor <= 1 {
        return (rgba.to_vec(), width, height);
    }
    let out_w = width * factor;
    let out_h = height * factor;
    let mut out = vec![0u8; (out_w * out_h * 4) as usize];
    let sample = |x: i32, y: i32, channel: usize| -> f32 {
        let cx = x.clamp(0, width as i32 - 1) as usize;
        let cy = y.clamp(0, height as i32 - 1) as usize;
        f32::from(rgba[(cy * width as usize + cx) * 4 + channel])
    };
    for dy in 0..out_h {
        let fy = (dy as f32 + 0.5) / factor as f32 - 0.5;
        let y0 = fy.floor() as i32;
        let wy = fy - y0 as f32;
        for dx in 0..out_w {
            let fx = (dx as f32 + 0.5) / factor as f32 - 0.5;
            let x0 = fx.floor() as i32;
            let wx = fx - x0 as f32;
            let dest = ((dy * out_w + dx) * 4) as usize;
            for channel in 0..4 {
                let top = sample(x0, y0, channel) * (1.0 - wx) + sample(x0 + 1, y0, channel) * wx;
                let bottom =
                    sample(x0, y0 + 1, channel) * (1.0 - wx) + sample(x0 + 1, y0 + 1, channel) * wx;
                let value = top * (1.0 - wy) + bottom * wy;
                out[dest + channel] = value.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (out, out_w, out_h)
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for row in rgba.chunks_exact(row_bytes.max(1)).take(height as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut png = Vec::with_capacity(compressed.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &compressed);
    push_chunk(&mut png, b"IEND", &[]);
    png
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(kind.len() + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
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
        let rgba = vec![255u8; 4 * 4 * 4];
        let png = encode_png(&rgba, 4, 4);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.windows(4).any(|window| window == b"IHDR"));
        assert!(png.windows(4).any(|window| window == b"IDAT"));
        assert!(png.windows(4).any(|window| window == b"IEND"));
        let ihdr_len = u32::from_be_bytes([png[8], png[9], png[10], png[11]]);
        assert_eq!(ihdr_len, 13);
        // The IDAT zlib stream must inflate to filtered RGBA scanlines.
        let idat_start = 8 + 12 + 13;
        let idat_len = u32::from_be_bytes([
            png[idat_start],
            png[idat_start + 1],
            png[idat_start + 2],
            png[idat_start + 3],
        ]) as usize;
        let idat = &png[idat_start + 8..idat_start + 8 + idat_len];
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(idat).expect("valid zlib");
        assert_eq!(raw.len(), 4 * (1 + 4 * 4));
        assert!(raw.chunks(17).all(|row| row[0] == 0));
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
            rgba: vec![120; 160 * 40 * 4],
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
    fn bilinear_upscale_preserves_dimensions() {
        let rgba = vec![10u8; 2 * 2 * 4];
        let (out, width, height) = upscale_bilinear(&rgba, 2, 2, 2);
        assert_eq!((width, height), (4, 4));
        assert!(out.iter().all(|value| *value == 10));
    }

    #[test]
    fn delete_uses_stable_image_id() {
        let mut out = Vec::new();
        push_delete_image(&mut out);
        assert_eq!(String::from_utf8_lossy(&out), "\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
    }
}
