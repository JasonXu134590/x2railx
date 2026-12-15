// SPDX-License-Identifier: GPL-3.0-only
// RMP compatibility implementation; source and modifications: THIRD_PARTY.md.
//! Translate source name placement into existing native offset/anchor fields.
//! Source component defaults are local to each object, never to its filename,
//! palette city or neighbours. All components project into the same native
//! block layout; unsupported independent font sizes/stretch remain approximate.
use super::{n, s};
use serde_json::{json, Value};

pub(super) const MAIN_SIZE: f64 = 12.67;
pub(super) const SECONDARY_SIZE: f64 = 6.67;

fn rows(v: &Value) -> f64 {
    v.as_str()
        .map_or(0, |s| s.lines().filter(|s| !s.trim().is_empty()).count()) as f64
}

pub(super) fn normalize_hex(color: &str) -> String {
    let c = color.trim();
    if c.len() == 4 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes = c.as_bytes();
        let mut out = String::with_capacity(7);
        out.push('#');
        for &b in &bytes[1..] {
            out.push(b as char);
            out.push(b as char);
        }
        return out;
    }
    if c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return c.to_owned();
    }
    "#64748b".to_owned()
}

/// Trim leading/trailing whitespace on each line for cleaner editing while
/// preserving intentional multi-line breaks.
pub(super) fn clean_name(raw: &str) -> String {
    let lines: Vec<&str> = raw.lines().map(str::trim).collect();
    let trimmed = lines.join("\n");
    trimmed.trim().to_owned()
}

// Defaults belong to RMP component types, not to map cities. Grid recipes
// describe source drawing units; one evaluator handles all alignments and rows.
#[derive(Clone, Copy)]
struct GridProfile {
    size: f64,
    side: f64,
    middle_side: f64,
    top_step: f64,
    bottom_step: f64,
    top_gap: [f64; 2], // side / centred
    bottom_gap: [f64; 2],
    middle_y: f64,
    stretch: bool,
}
impl GridProfile {
    fn layout(self, attrs: &Value, main_rows: f64, sub_rows: f64) -> (f64, f64, f64) {
        let anchor = match s(attrs, "nameOffsetX") {
            "left" => -1.,
            "middle" => 0.,
            _ => 1.,
        };
        let index = usize::from(anchor == 0.);
        match s(attrs, "nameOffsetY") {
            "middle" => (anchor * self.middle_side, self.middle_y, anchor),
            "bottom" => (
                anchor * self.side,
                main_rows.max(1.) * self.bottom_step + self.bottom_gap[index],
                anchor,
            ),
            _ => (
                anchor * self.side,
                -sub_rows.max(1.) * self.top_step - self.top_gap[index],
                anchor,
            ),
        }
    }
}
fn definition(kind: &str) -> Option<&'static Value> {
    static CATALOG: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    CATALOG
        .get_or_init(|| {
            serde_json::from_str(include_str!("station-layouts.json"))
                .expect("RMP station layout catalog")
        })
        .get(kind)
}

pub(super) fn style_name(kind: &str, attrs: &Value) -> String {
    if matches!(kind, "london-tube-basic" | "london-tube-int") {
        let step_free = s(attrs, "stepFreeAccess");
        if step_free == "train" {
            return "伦敦地铁无障碍站 (列车)".to_owned();
        }
        if step_free == "platform" {
            return "伦敦地铁无障碍站 (站台)".to_owned();
        }
        if kind == "london-tube-basic" {
            let rot = n(attrs, "rotate", 0.).rem_euclid(360.).round() as i64;
            return if attrs["terminal"] == true {
                format!("伦敦地铁终点站 ({rot}°)")
            } else {
                format!("伦敦地铁普通站 ({rot}°)")
            };
        }
    }
    if let Some(name) = definition(kind).and_then(|d| d["name"].as_str()) {
        return name.to_owned();
    }
    match kind {
        "shmetro-int" => "上海地铁换乘站",
        "shmetro-basic-2020" => "上海地铁普通站 (2020)",
        "shanghai-sub-rwy" | "sh-sub-rwy" => "上海市域铁路车站",
        _ => "RMP 站点样式",
    }
    .to_owned()
}

pub(super) fn marker(kind: &str, attrs: &Value) -> Option<Value> {
    if matches!(kind, "london-tube-basic" | "london-tube-int") {
        let step_free = s(attrs, "stepFreeAccess");
        if matches!(step_free, "train" | "platform") {
            let fill = if step_free == "train" { "#1c3e93" } else { "#ffffff" };
            return Some(json!([{
                "shape": "ellipse",
                "width": 14.4,
                "height": 14.4,
                "fill": fill,
                "stroke": "#1c3e93",
                "strokeWidth": 1.2,
                "radius": 0,
                "opacity": 1
            }]));
        }
    }
    if kind == "london-tube-basic" {
        let rotate = n(attrs, "rotate", 0.);
        let terminal = attrs["terminal"] == true;
        let x_height = 5.0;
        let width = x_height * 0.66;
        let height = if terminal {
            2.0 * (0.66 * x_height + x_height / 2.0)
        } else {
            0.66 * x_height + 0.5
        };
        let rad = rotate.to_radians();
        let (sin, cos) = rad.sin_cos();
        let mut layers = Vec::new();
        let items = attrs
            .pointer("/transfer/0")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty());
        if let Some(items) = items {
            for info in items {
                let c = normalize_hex(info[2].as_str().unwrap_or("#9fa9b6"));
                let slot = info[4].as_f64().filter(|v| v.is_finite()).unwrap_or(0.);
                let local_y = if terminal {
                    -x_height * slot
                } else {
                    -(0.66 * x_height + x_height / 2.0) - x_height * slot + height / 2.0
                };
                // Rotate (0, local_y) by `rotate` degrees clockwise in SVG coordinates.
                let wx = -local_y * sin;
                let wy = local_y * cos;
                layers.push(json!({
                    "shape": "roundedRect",
                    "width": width,
                    "height": height,
                    "x": wx,
                    "y": wy,
                    "rotation": rotate,
                    "radius": 0,
                    "fill": c,
                    "stroke": "none",
                    "strokeWidth": 0,
                    "opacity": 1
                }));
            }
        } else {
            let local_y = if terminal {
                0.0
            } else {
                -(0.66 * x_height + x_height / 2.0) + height / 2.0
            };
            layers.push(json!({
                "shape": "roundedRect",
                "width": width,
                "height": height,
                "x": -local_y * sin,
                "y": local_y * cos,
                "rotation": rotate,
                "radius": 0,
                "fill": "#9fa9b6",
                "stroke": "none",
                "strokeWidth": 0,
                "opacity": 1
            }));
        }
        return Some(json!(layers));
    }

    if kind == "mtr" {
        let count = attrs
            .pointer("/transfer/0")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let extra = if count <= 1 { 0 } else { count - 1 };
        let w = 10.0 + extra as f64 * 5.0;
        let rotate = n(attrs, "rotate", 0.);
        return Some(json!([{
            "shape": "roundedRect",
            "width": w,
            "height": 10.0,
            "rotation": rotate,
            "radius": 5.0,
            "fill": "#ffffff",
            "stroke": "#001f50",
            "strokeWidth": 1.5,
            "opacity": 1
        }]));
    }

    if kind == "tokyo-metro-int" {
        // Support both v60+ `transfer[0]` and pre-v60 `interchanges`.
        let count = attrs
            .pointer("/transfer/0")
            .and_then(Value::as_array)
            .or_else(|| attrs.get("interchanges").and_then(Value::as_array))
            .map_or(2, |a| a.len().max(1));
        let vertical_align = s(attrs, "align") == "vertical";
        let (w, h) = if vertical_align {
            (13.0, (count as f64 * 16.0).clamp(16.0, 200.0))
        } else {
            ((count as f64 * 12.0).clamp(16.0, 200.0), 16.0)
        };
        return Some(json!([{
            "shape": "roundedRect",
            "width": w,
            "height": h,
            "radius": 3.0,
            "fill": "#ffffff",
            "stroke": "#393332",
            "strokeWidth": 1.2,
            "opacity": 1
        }]));
    }

    let mut marker = definition(kind)?["marker"].clone();
    if marker["stroke"] == "$color" {
        marker["stroke"] = json!(normalize_hex(super::color(&attrs["color"])));
    }
    if attrs["isLoop"] == true {
        marker["width"] = json!(8);
        marker["height"] = json!(8);
    }
    if attrs["tram"] == true && attrs.get("stationCode").is_some() {
        marker["width"] = json!(14);
        marker["height"] = json!(7);
    }
    let mut layers = vec![marker.clone()];
    if attrs["interchange"] == true {
        marker["width"] = json!(5);
        marker["height"] = json!(5);
        marker["strokeWidth"] = json!(1);
        layers.insert(0, marker);
    }
    Some(json!(layers))
}

/// Returns true if this component's marker stroke comes from the line color (`$color`),
/// allowing the converter to switch it to native `strokeMode: "line"` when the station
/// is connected to a matching-color rail path.
pub(super) fn uses_line_stroke(kind: &str) -> bool {
    definition(kind).is_some_and(|d| d["marker"]["stroke"] == "$color")
}

/// Returns the single fill hex color for a single-track `london-tube-basic` tick
/// so it can be upgraded to native `fillMode: "line"` when on a matching rail path.
pub(super) fn line_fill_color(kind: &str, attrs: &Value) -> Option<String> {
    if kind != "london-tube-basic" || matches!(s(attrs, "stepFreeAccess"), "train" | "platform") {
        return None;
    }
    let items = attrs.pointer("/transfer/0").and_then(Value::as_array)?;
    if items.len() != 1 {
        return None;
    }
    Some(normalize_hex(items[0][2].as_str()?))
}

fn profile(kind: &str, attrs: &Value) -> Option<GridProfile> {
    let source = definition(kind)?;
    let mut grid = source["grid"].clone();
    for variant in source["variants"].as_array()? {
        let condition = &variant["when"];
        let actual = attrs.pointer(condition["path"].as_str()?);
        let matches = if let Some(expected) = condition.get("equals") {
            actual == Some(expected)
        } else {
            actual
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains(condition["contains"].as_str().unwrap_or("")))
        };
        if matches {
            for (key, value) in variant["grid"].as_object()? {
                grid[key] = value.clone();
            }
        }
    }
    Some(GridProfile {
        size: grid["size"].as_f64()?,
        side: grid["side"].as_f64()?,
        middle_side: grid["middle_side"].as_f64()?,
        top_step: grid["top_step"].as_f64()?,
        bottom_step: grid["bottom_step"].as_f64()?,
        top_gap: [grid["top_gap"][0].as_f64()?, grid["top_gap"][1].as_f64()?],
        bottom_gap: [
            grid["bottom_gap"][0].as_f64()?,
            grid["bottom_gap"][1].as_f64()?,
        ],
        middle_y: grid["middle_y"].as_f64()?,
        stretch: grid["stretch"].as_bool()?,
    })
}

pub(super) fn supported(kind: &str) -> bool {
    profile(kind, &json!({})).is_some()
        || matches!(
            kind,
            "shmetro-basic-2020"
                | "shanghai-sub-rwy"
                | "sh-sub-rwy"
                | "shmetro-int"
                | "london-tube-basic"
        )
}

pub(super) fn apply(node: &mut Value, kind: &str, attrs: &Value) {
    // Component-specific station text color (e.g. London Underground blue, MTR navy).
    if let Some(tc) = definition(kind).and_then(|d| d.get("textColor")).and_then(Value::as_str) {
        node["stationNameColor"] = json!(tc);
        node["stationSecondaryColor"] = json!(tc);
    } else if kind == "london-tube-basic" {
        node["stationNameColor"] = json!("#003888");
        node["stationSecondaryColor"] = json!("#003888");
    }

    // Native vertical station names (e.g. tokyo-metro-basic, tokyo-metro-int, suzhourt-basic).
    if attrs["textVertical"] == true {
        let main_size = profile(kind, attrs).map_or(10., |p| p.size);
        let ratio = main_size / MAIN_SIZE;
        let ax = match s(attrs, "nameOffsetX") {
            "left" => -1.,
            "right" => 1.,
            _ => 0.,
        };
        let (ay, base_y) = match s(attrs, "nameOffsetY") {
            "top" => (-1., -9.0),
            "bottom" => (1., 9.0),
            _ => (0., 0.0),
        };
        let base_x = ax * if kind == "tokyo-metro-int" { 14.0 } else { 9.0 };
        let (x, y, final_ax, final_ay) = if let Some(precise) = attrs.get("preciseNameOffsets") {
            if let (Some(px), Some(py)) = (precise["x"].as_f64(), precise["y"].as_f64()) {
                if px.is_finite() && py.is_finite() {
                    let pax = match s(precise, "anchor") {
                        "start" => 1.,
                        "end" => -1.,
                        _ => 0.,
                    };
                    (px, py, pax, 0.)
                } else {
                    (base_x, base_y, ax, ay)
                }
            } else {
                (base_x, base_y, ax, ay)
            }
        } else {
            (base_x, base_y, ax, ay)
        };
        node["labelOrientation"] = json!("vertical");
        node["labelOffset"] = json!([x, y]);
        node["anchor"] = json!([final_ax, final_ay]);
        node["noLeader"] = json!(true);
        node["labelScale"] = json!(ratio);
        return;
    }

    // Dedicated London Underground basic station (tick rotated to 8 directions).
    if kind == "london-tube-basic" {
        let main_rows = rows(&attrs["names"][0]).max(1.);
        let font_size = 10.0;
        let ratio = font_size / MAIN_SIZE;
        let main_row = MAIN_SIZE * ratio * 1.16;
        let rotate = n(attrs, "rotate", 0.);
        let terminal = attrs["terminal"] == true;
        let text_rotate = if terminal {
            n(attrs, "terminalNameRotate", rotate)
        } else {
            rotate
        };
        let is_text_terminal = terminal && (rotate - text_rotate).abs() > 1e-6;
        let dir = (text_rotate.rem_euclid(360.) / 45.).round() as usize % 8;
        let x_height = 5.0;
        let dist = if is_text_terminal {
            x_height / 2.0
        } else {
            x_height / 2.0 + x_height * 1.33
        };
        let diag = dist * std::f64::consts::FRAC_1_SQRT_2;
        let (base_dx, base_dy, base_anchor, polarity) = match dir {
            0 => (0., -dist, 0., -1.),
            1 => (diag, -diag, 1., -1.),
            2 => (dist, 0., 1., 0.),
            3 => (diag, diag, 1., 1.),
            4 => (0., dist, 0., 1.),
            5 => (-diag, diag, -1., 1.),
            6 => (-dist, 0., -1., 0.),
            _ => (-diag, -diag, -1., -1.),
        };
        let max_slot = attrs
            .pointer("/transfer/0")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|info| info.get(4).and_then(Value::as_f64))
                    .filter(|v| v.is_finite())
                    .fold(0.0_f64, f64::max)
            })
            .unwrap_or(0.0);
        let rad = (rotate - 90.0).to_radians();
        let mut x = base_dx + rad.cos() * max_slot * x_height;
        let mut y = base_dy + rad.sin() * max_slot * x_height;
        let mut anchor = base_anchor;
        if let Some(precise) = attrs.get("preciseNameOffsets") {
            if let (Some(px), Some(py)) = (precise["x"].as_f64(), precise["y"].as_f64()) {
                if px.is_finite() && py.is_finite() {
                    x = px;
                    y = py;
                    anchor = match s(precise, "anchor") {
                        "start" => 1.,
                        "end" => -1.,
                        _ => 0.,
                    };
                }
            }
        }
        let block_h = main_rows * main_row;
        let center_y = if polarity < 0. {
            y - block_h / 2.0
        } else if polarity > 0. {
            y + block_h / 2.0
        } else {
            y
        };
        x += padding_shift(&attrs["names"][0], font_size, anchor);
        node["labelOffset"] = json!([x, center_y]);
        node["anchor"] = json!([anchor, 0]);
        node["noLeader"] = json!(true);
        node["labelScale"] = json!(ratio);
        return;
    }

    let main_rows = rows(&attrs["names"][0]);
    let sub_rows = rows(&attrs["names"][1]);
    let profile = profile(kind, attrs);
    let main_size = profile.map_or(MAIN_SIZE, |p| p.size);
    // Native station names share a scale for both rows and axes.
    let stretch = if profile.is_some_and(|p| p.stretch) {
        n(attrs, "scale", 1.).clamp(0.5, 1.)
    } else {
        1.
    };
    let ratio = main_size / MAIN_SIZE * stretch;
    let rotate = (n(attrs, "rotate", 0.).rem_euclid(360.) / 45.).round() as usize % 8;
    let (mut x, mut y, mut anchor) = if let Some(profile) = profile {
        profile.layout(attrs, main_rows, sub_rows)
    } else if matches!(
        kind,
        "shmetro-basic-2020" | "shanghai-sub-rwy" | "sh-sub-rwy"
    ) {
        // Rotation controls which side of the marker the horizontal name uses;
        // it does not rotate the text itself.
        let x = [0., 1., 12., 5., 0., -5., -12., -1.][rotate];
        let y = [-17.5, -16.25, 0., 21., 22.5, 21., 0., -16.25][rotate];
        let anchor = [0., 1., 1., 1., 0., -1., -1., -1.][rotate];
        let adjustment = match rotate {
            0 | 1 | 7 => -(sub_rows.max(1.) - 1.) * SECONDARY_SIZE,
            3..=5 => (main_rows.max(1.) - 1.) * MAIN_SIZE,
            _ => 0.,
        };
        (x, y + adjustment, anchor)
    } else {
        let anchor = match s(attrs, "nameOffsetX") {
            "left" => -1.,
            "middle" => 0.,
            "right" => 1.,
            _ => {
                if kind == "shmetro-int" {
                    1.
                } else {
                    0.
                }
            }
        };
        let width = n(attrs, "width", 13.).max(0.);
        let height = n(attrs, "height", 10.).max(0.);
        let (icon_width, icon_height) = match rotate {
            0 | 4 => (width, height),
            2 | 6 => (height, width),
            _ => (
                width * std::f64::consts::FRAC_1_SQRT_2,
                width * std::f64::consts::FRAC_1_SQRT_2,
            ),
        };
        let x = anchor * (6.83 + icon_width / 2.);
        let y = match s(attrs, "nameOffsetY") {
            "middle" => 0.,
            "bottom" => main_rows.max(1.) * MAIN_SIZE + 0.83 + icon_height / 2.,
            _ => -(sub_rows.max(1.) * SECONDARY_SIZE + 5. + icon_height / 2.),
        };
        (x, y, anchor)
    };
    if let Some(precise) = attrs.get("preciseNameOffsets") {
        if let (Some(px), Some(py)) = (precise["x"].as_f64(), precise["y"].as_f64()) {
            if px.is_finite() && py.is_finite() {
                x = px;
                y = py;
                anchor = match s(precise, "anchor") {
                    "start" => 1.,
                    "end" => -1.,
                    _ => 0.,
                };
            }
        }
    }
    // Source Chinese rows grow upwards from their last alphabetic baseline;
    // native rows grow downwards from a middle-aligned block. Account for both
    // row counts and the native renderer's 1.16 minimum leading when converting.
    let main_row = MAIN_SIZE * ratio * 1.16;
    let sub_row = SECONDARY_SIZE * ratio * 1.16;
    let height = main_rows * main_row + rows(&node["secondaryName"]) * sub_row;
    let top = y
        - 1.
        - main_size * stretch * 0.35
        - (main_rows.max(1.) - 1.)
            * if profile.is_some() {
                main_size
            } else {
                main_row
            }
        - main_row / 2.;
    x += padding_shift(&attrs["names"][0], main_size * stretch, anchor);
    node["labelOffset"] = json!([x, top + height / 2.]);
    node["anchor"] = json!([anchor, 0]);
    node["noLeader"] = json!(true);
    node["labelScale"] = json!(ratio);
}

// Native labels trim each line. Preserve deliberate source padding in the
// primary name by moving its visible glyphs, rather than losing the offset.
fn padding_shift(raw_name: &Value, effective_size: f64, anchor: f64) -> f64 {
    let Some(line) = raw_name
        .as_str()
        .and_then(|t| t.lines().find(|s| !s.trim().is_empty()))
    else {
        return 0.;
    };
    let space = |c: char| match c {
        '\u{3000}' | '\u{2003}' => 1.,
        '\u{2002}' => 0.5,
        '\u{2009}' => 0.2,
        _ => 0.3,
    };
    let leading: f64 = line
        .chars()
        .take_while(|c| c.is_whitespace())
        .map(space)
        .sum();
    let trailing: f64 = line
        .chars()
        .rev()
        .take_while(|c| c.is_whitespace())
        .map(space)
        .sum();
    effective_size
        * if anchor > 0. {
            leading
        } else if anchor < 0. {
            -trailing
        } else {
            (leading - trailing) / 2.
        }
}
