//! Physical display geometry, read from the OS.
//!
//! The browser can only tell us how many CSS pixels the screen spans; the
//! physical size comes from the machine that serves the page. A display is
//! matched by backing pixels, then logical points, then aspect ratio.

use serde::Serialize;

/// One active display, as the OS reports it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Display {
    /// Panel width in millimetres.
    pub mm_w: f64,
    /// Panel height in millimetres.
    pub mm_h: f64,
    /// Backing pixels of the current mode.
    pub px_w: u32,
    pub px_h: u32,
    /// Logical (point) size of the current mode.
    pub css_w: u32,
    pub css_h: u32,
}

/// What the browser reports for the screen the page is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub dpr: f64,
}

/// Parses `w=..&h=..&dpr=..`; any missing or unparsable value returns `None`.
pub fn parse_screen(query: &str) -> Option<Screen> {
    let mut width = None;
    let mut height = None;
    let mut dpr = None;

    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let Ok(number) = value.parse::<f64>() else {
            continue;
        };
        if !number.is_finite() || number <= 0.0 {
            continue;
        }
        match key {
            "w" => width = Some(number),
            "h" => height = Some(number),
            "dpr" => dpr = Some(number),
            _ => {}
        }
    }

    Some(Screen {
        width: width?,
        height: height?,
        dpr: dpr?,
    })
}

/// Applies the matching rules in order. A step that narrows the candidates to
/// exactly one display wins; equal-size candidates are interchangeable. An
/// ambiguous set of different sizes is never guessed.
pub fn match_display(displays: &[Display], screen: Screen) -> Option<Display> {
    // Virtual displays (Sidecar, some projectors) report a zero size and cannot
    // be drawn at real size.
    let valid: Vec<Display> = displays
        .iter()
        .copied()
        .filter(|display| display.mm_w > 0.0 && display.mm_h > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }

    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    let same_size = |candidates: &[Display]| {
        let first = candidates[0];
        candidates.iter().all(|display| {
            (display.mm_w - first.mm_w).abs() <= 0.5 && (display.mm_h - first.mm_h).abs() <= 0.5
        })
    };

    let by_pixels: Vec<Display> = valid
        .iter()
        .copied()
        .filter(|display| {
            near(screen.width * screen.dpr, display.px_w as f64)
                && near(screen.height * screen.dpr, display.px_h as f64)
        })
        .collect();
    if let [only] = by_pixels.as_slice() {
        return Some(*only);
    }
    if !by_pixels.is_empty() && same_size(&by_pixels) {
        return Some(by_pixels[0]);
    }

    let by_points: Vec<Display> = valid
        .iter()
        .copied()
        .filter(|display| {
            near(screen.width, display.css_w as f64) && near(screen.height, display.css_h as f64)
        })
        .collect();
    if let [only] = by_points.as_slice() {
        return Some(*only);
    }
    if !by_points.is_empty() && same_size(&by_points) {
        return Some(by_points[0]);
    }

    let target = screen.width / screen.height;
    let by_aspect: Vec<Display> = valid
        .iter()
        .copied()
        .filter(|display| {
            let candidate = display.css_w as f64 / display.css_h as f64;
            candidate > 0.0 && (target - candidate).abs() / candidate <= 0.005
        })
        .collect();
    if let [only] = by_aspect.as_slice() {
        return Some(*only);
    }
    if !by_aspect.is_empty() && same_size(&by_aspect) {
        return Some(by_aspect[0]);
    }

    if let [only] = valid.as_slice() {
        return Some(*only);
    }
    None
}

/// Active displays; empty where the platform cannot report them.
#[cfg(target_os = "macos")]
pub fn active() -> Vec<Display> {
    use core_graphics::display::CGDisplay;

    let Ok(ids) = CGDisplay::active_displays() else {
        return Vec::new();
    };
    ids.into_iter()
        .filter_map(|id| {
            let display = CGDisplay::new(id);
            let size = display.screen_size();
            let mode = display.display_mode()?;
            Some(Display {
                mm_w: size.width,
                mm_h: size.height,
                px_w: mode.pixel_width() as u32,
                px_h: mode.pixel_height() as u32,
                css_w: mode.width() as u32,
                css_h: mode.height() as u32,
            })
        })
        .collect()
}

/// Active displays; empty where the platform cannot report them.
#[cfg(not(target_os = "macos"))]
pub fn active() -> Vec<Display> {
    Vec::new()
}

/// `{"display": {...}}` or `{"display": null}` for a screen query.
pub fn lookup(query: &str) -> serde_json::Value {
    match parse_screen(query).and_then(|screen| match_display(&active(), screen)) {
        Some(display) => serde_json::json!({ "display": display }),
        None => serde_json::json!({ "display": null }),
    }
}

/// `{"displays": [...]}`.
pub fn list() -> serde_json::Value {
    serde_json::json!({ "displays": active() })
}
