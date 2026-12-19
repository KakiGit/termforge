//! Deterministic 3D mesh -> Termforge projection -> pixel-art sprite pipeline.
//!
//! Reads a `.tmesh` export written by the Blender model script, renders each
//! sprite with Termforge's software 3D viewport, converts the frame with the
//! `pixel_art` module, and writes sprite `.txt` assets.
//!
//! Usage: `cargo run --example sprite_pipeline -- <model.tmesh> <out_dir>`

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use termforge::pixel_art::{ArtClass, QuantizeOptions, quantize_render};
use termforge::{Camera, Mesh, PixelMode, Rgb, Vec3, Vertex, Viewport};

#[derive(Default)]
struct Source {
    grid: (i32, i32, i32),
    background: Rgb,
    classes: Vec<ArtClass>,
    sprites: Vec<SpriteSource>,
}

struct SpriteSource {
    name: String,
    view: String,
    target_y: f32,
    frame_height: f32,
    triangles: Vec<Triangle>,
}

struct Triangle {
    class: char,
    points: [Vec3; 3],
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: sprite_pipeline <model.tmesh> <out_dir>");
        return ExitCode::FAILURE;
    }
    match run(&args[1], &args[2]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("sprite_pipeline: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(source_path: &str, out_dir: &str) -> Result<(), String> {
    let text = fs::read_to_string(source_path).map_err(|e| format!("read {source_path}: {e}"))?;
    let source = parse(&text)?;
    let out = Path::new(out_dir);
    fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let colors: HashMap<char, Rgb> = source
        .classes
        .iter()
        .map(|class| (class.symbol, class.color))
        .collect();
    for sprite in &source.sprites {
        let rendered = render_sprite(&source, sprite, &colors)?;
        let path = out.join(format!("{}.txt", sprite.name));
        fs::write(&path, rendered.to_text())
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        println!(
            "{:<16} {:>2}x{:<2} -> {}",
            sprite.name,
            rendered.width,
            rendered.height,
            path.display()
        );
    }
    Ok(())
}

fn render_sprite(
    source: &Source,
    sprite: &SpriteSource,
    colors: &HashMap<char, Rgb>,
) -> Result<termforge::PixelSprite, String> {
    let (grid_w, grid_h, supersample) = source.grid;
    let mut mesh = Mesh::new();
    for triangle in &sprite.triangles {
        let color = *colors.get(&triangle.class).ok_or_else(|| {
            format!(
                "sprite {} uses unknown class {}",
                sprite.name, triangle.class
            )
        })?;
        let [a, b, c] = triangle.points;
        let normal = (b - a).cross(c - a).normalize();
        if normal.length() < 1e-4 {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for point in [a, b, c] {
            mesh.vertices.push(Vertex::new(point, normal, color));
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    let camera = camera_for(sprite, source.grid);
    let pixel_w = grid_w * supersample;
    let pixel_h = grid_h * supersample;
    if pixel_h % 2 != 0 {
        return Err("supersampled grid height must be even".to_string());
    }
    let cells_w = pixel_w;
    let cells_h = pixel_h / 2;
    let mut viewport = Viewport::new_software(cells_w, cells_h, PixelMode::HalfBlock);
    viewport.render(&mesh, &camera, source.background);
    Ok(quantize_render(
        viewport.framebuffer(),
        &source.classes,
        QuantizeOptions {
            width: grid_w,
            height: grid_h,
            background: source.background,
            outline: Some('o'),
            trim: true,
        },
    ))
}

fn camera_for(sprite: &SpriteSource, grid: (i32, i32, i32)) -> Camera {
    let fov_y = 0.10_f32;
    let distance = sprite.frame_height / (2.0 * (fov_y * 0.5).tan());
    let yaw = if sprite.view == "side" {
        -FRAC_PI_2
    } else {
        0.0
    };
    // Center on the half-pixel sample grid so thin features (ears, eye
    // highlights) downsample symmetrically around the sprite center.
    let (grid_w, grid_h, supersample) = grid;
    let aspect = grid_w as f32 / grid_h as f32;
    let visible_width = sprite.frame_height * aspect;
    let pixel_count = (grid_w * supersample).max(2) as f32;
    let shift = 0.5 * visible_width / (pixel_count - 1.0);
    let target = if yaw == 0.0 {
        Vec3::new(-shift, sprite.target_y, 0.0)
    } else {
        Vec3::new(0.0, sprite.target_y, -shift)
    };
    Camera {
        yaw,
        pitch: 0.0,
        distance,
        target,
        fov_y,
    }
}

fn parse(text: &str) -> Result<Source, String> {
    let mut source = Source {
        grid: (21, 20, 3),
        background: Rgb::new(255, 0, 255),
        ..Source::default()
    };
    let mut current: Option<SpriteSource> = None;
    for (line_no, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let error = |message: &str| format!("line {}: {message}", line_no + 1);
        match parts[0] {
            "grid" => {
                source.grid = (
                    integer(parts.get(1), &error)?,
                    integer(parts.get(2), &error)?,
                    integer(parts.get(3), &error)?,
                );
            }
            "bg" => {
                source.background = parse_rgb(&parts[1..], &error)?;
            }
            "class" => {
                let symbol = one_char(parts.get(1), &error)?;
                source.classes.push(ArtClass {
                    symbol,
                    color: parse_rgb(&parts[2..], &error)?,
                });
            }
            "sprite" => {
                if current.is_some() {
                    return Err(error("nested sprite block"));
                }
                current = Some(SpriteSource {
                    name: parts
                        .get(1)
                        .ok_or_else(|| error("missing sprite name"))?
                        .to_string(),
                    view: parts
                        .get(2)
                        .ok_or_else(|| error("missing view"))?
                        .to_string(),
                    target_y: float(parts.get(3), &error)?,
                    frame_height: float(parts.get(4), &error)?,
                    triangles: Vec::new(),
                });
            }
            "tri" => {
                let sprite = current
                    .as_mut()
                    .ok_or_else(|| error("tri outside sprite"))?;
                sprite.triangles.push(parse_triangle(&parts[1..], &error)?);
            }
            "endsprite" => {
                let sprite = current
                    .take()
                    .ok_or_else(|| error("endsprite without sprite"))?;
                source.sprites.push(sprite);
            }
            other => return Err(error(&format!("unknown directive {other}"))),
        }
    }
    if current.is_some() {
        return Err("unterminated sprite block".to_string());
    }
    if source.classes.is_empty() || source.sprites.is_empty() {
        return Err("model contains no classes or sprites".to_string());
    }
    Ok(source)
}

fn parse_rgb(parts: &[&str], error: &impl Fn(&str) -> String) -> Result<Rgb, String> {
    let r = integer(parts.first(), error)?;
    let g = integer(parts.get(1), error)?;
    let b = integer(parts.get(2), error)?;
    Ok(Rgb::new(
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    ))
}

fn parse_triangle(parts: &[&str], error: &impl Fn(&str) -> String) -> Result<Triangle, String> {
    if parts.len() != 10 {
        return Err(error("tri expects class and 9 coordinates"));
    }
    let class = one_char(parts.first(), error)?;
    let mut values = [0.0_f32; 9];
    for (index, value) in values.iter_mut().enumerate() {
        *value = float(parts.get(index + 1), error)?;
    }
    let points = [
        Vec3::new(values[0], values[1], values[2]),
        Vec3::new(values[3], values[4], values[5]),
        Vec3::new(values[6], values[7], values[8]),
    ];
    Ok(Triangle { class, points })
}

fn integer(part: Option<&&str>, error: &impl Fn(&str) -> String) -> Result<i32, String> {
    let text = part.ok_or_else(|| error("missing number"))?;
    text.parse::<i32>()
        .map_err(|_| error(&format!("invalid integer {text}")))
}

fn float(part: Option<&&str>, error: &impl Fn(&str) -> String) -> Result<f32, String> {
    let text = part.ok_or_else(|| error("missing number"))?;
    text.parse::<f32>()
        .map_err(|_| error(&format!("invalid number {text}")))
}

fn one_char(part: Option<&&str>, error: &impl Fn(&str) -> String) -> Result<char, String> {
    let text = part.ok_or_else(|| error("missing symbol"))?;
    let mut chars = text.chars();
    let symbol = chars.next().ok_or_else(|| error("empty symbol"))?;
    if chars.next().is_some() {
        return Err(error("symbol must be one character"));
    }
    Ok(symbol)
}
