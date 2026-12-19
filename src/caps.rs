//! Terminal capability probing for the shell engine.

use std::env;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalCapabilities {
    pub truecolor: bool,
    pub kitty_graphics: bool,
    pub sixel: bool,
    pub iterm2_images: bool,
    pub tmux: bool,
    /// Cell dimensions in physical pixels, when the terminal reports them.
    pub cell_pixels: Option<(u32, u32)>,
}

impl TerminalCapabilities {
    pub fn detect() -> Self {
        let term = env::var("TERM").unwrap_or_default().to_ascii_lowercase();
        let program = env::var("TERM_PROGRAM")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let colorterm = env::var("COLORTERM")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kitty_env = env::var_os("KITTY_WINDOW_ID").is_some();
        let tmux = env::var_os("TMUX").is_some();
        Self {
            truecolor: colorterm.contains("truecolor")
                || colorterm.contains("24bit")
                || kitty_env
                || term.contains("kitty")
                || term.contains("ghostty"),
            kitty_graphics: kitty_env
                || term.contains("kitty")
                || term.contains("ghostty")
                || term.contains("wezterm"),
            sixel: term.contains("sixel")
                || term.contains("foot")
                || term.contains("mlterm")
                || term.contains("contour")
                || program.contains("wezterm"),
            iterm2_images: program.contains("iterm"),
            tmux,
            cell_pixels: cell_pixel_size(),
        }
    }

    pub fn hd_label(&self) -> &'static str {
        "HD 2×2"
    }

    pub fn summary(&self) -> String {
        let mut features = Vec::new();
        features.push(if self.truecolor {
            "truecolor"
        } else {
            "256/ANSI"
        });
        features.push(self.hd_label());
        if self.kitty_graphics {
            features.push("kitty-gfx");
        }
        if self.sixel {
            features.push("sixel");
        }
        if self.iterm2_images {
            features.push("iterm2-img");
        }
        if self.tmux {
            features.push("tmux");
        }
        let mut summary = features.join(" · ");
        if let Some((w, h)) = self.cell_pixels {
            summary.push_str(&format!(" · cell {w}×{h}px"));
        }
        summary
    }
}

#[cfg(target_os = "linux")]
pub fn cell_pixel_size() -> Option<(u32, u32)> {
    #[repr(C)]
    struct WinSize {
        rows: u16,
        cols: u16,
        xpixel: u16,
        ypixel: u16,
    }
    unsafe extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }
    let mut size = WinSize {
        rows: 0,
        cols: 0,
        xpixel: 0,
        ypixel: 0,
    };
    // TIOCGWINSZ on Linux.
    let ok = unsafe { ioctl(1, 0x5413, &mut size as *mut WinSize) } == 0;
    if ok && size.cols > 0 && size.rows > 0 && size.xpixel > 0 && size.ypixel > 0 {
        Some((
            u32::from(size.xpixel / size.cols),
            u32::from(size.ypixel / size.rows),
        ))
    } else {
        None
    }
}

#[cfg(not(target_os = "linux"))]
pub fn cell_pixel_size() -> Option<(u32, u32)> {
    None
}

/// True unless `NO_COLOR` is set to a non-empty value.
pub fn colors_enabled() -> bool {
    env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}

/// Force the CPU renderer when `TERMFORGE_GPU=0|off|false|cpu`.
pub fn gpu_disabled_by_env() -> bool {
    matches!(
        crate::env::string("TERMFORGE_GPU", "HATCHWICK_GPU")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "0" | "off" | "false" | "cpu" | "no"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_is_total() {
        let caps = TerminalCapabilities::detect();
        assert!(caps.summary().contains("HD 2×2"));
    }
}
