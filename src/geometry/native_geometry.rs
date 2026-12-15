// SPDX-License-Identifier: GPL-3.0-only
//! Minimal endpoint-relative path geometry evaluator for x2railx validation and tests.

use serde_json::Value;

type Point = (f64, f64);

fn num(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .unwrap_or(default)
}

fn step_toward(from: Point, to: Point, radius: f64) -> Point {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let dist = dx.hypot(dy);
    if dist < 1e-6 || radius <= 0. {
        return from;
    }
    let frac = (radius / dist).min(0.49);
    (from.0 + dx * frac, from.1 + dy * frac)
}

fn append_quad(out: &mut Vec<Point>, p0: Point, p1: Point, p2: Point, steps: usize) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1. - t;
        out.push((
            u * u * p0.0 + 2. * u * t * p1.0 + t * t * p2.0,
            u * u * p0.1 + 2. * u * t * p1.1 + t * t * p2.1,
        ));
    }
}

fn append_cubic(out: &mut Vec<Point>, p0: Point, p1: Point, p2: Point, p3: Point, steps: usize) {
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let u = 1. - t;
        let pt = (
            u * u * u * p0.0 + 3. * u * u * t * p1.0 + 3. * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3. * u * u * t * p1.1 + 3. * u * t * t * p2.1 + t * t * t * p3.1,
        );
        if out.last() != Some(&pt) {
            out.push(pt);
        }
    }
}

fn rot45(p: Point) -> Point {
    const K: f64 = std::f64::consts::FRAC_1_SQRT_2;
    ((p.0 + p.1) * K, (p.1 - p.0) * K)
}

fn inv45(p: Point) -> Point {
    const K: f64 = std::f64::consts::FRAC_1_SQRT_2;
    ((p.0 - p.1) * K, (p.0 + p.1) * K)
}

fn ray_dir(angle_deg: f64) -> Point {
    let rad = angle_deg.to_radians();
    (rad.sin(), -rad.cos())
}

/// Evaluate endpoint-relative path geometry into polyline sample points.
pub fn resolve(path: &Value, controls: &[Point]) -> Option<Vec<Point>> {
    let g = path.get("geometry")?;
    let kind = g.get("kind").and_then(Value::as_str)?;
    if kind == "auto" {
        return None;
    }
    if controls.len() < 2 {
        return Some(controls.to_vec());
    }
    if kind == "polyline" {
        return Some(controls.to_vec());
    }

    let radius = num(g, "corner", 0.).max(0.);
    let mut out = Vec::new();

    for pair in controls.windows(2) {
        let (mut a, mut b) = (pair[0], pair[1]);
        match kind {
            "quadratic" => {
                let along = num(g, "along", 0.5);
                let normal = num(g, "normal", -0.35);
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let ctrl = (a.0 + dx * along - dy * normal, a.1 + dy * along + dx * normal);
                if out.last() != Some(&a) {
                    out.push(a);
                }
                append_quad(&mut out, a, ctrl, b, 16);
                continue;
            }
            "cubic" => {
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let len = dx.hypot(dy);
                let sa = num(g, "startAngle", 0.);
                let ea = num(g, "endAngle", 0.);
                let sl = num(g, "startLength", 0.35);
                let el = num(g, "endLength", 0.35);
                let c1 = if g.get("startAngle").is_some() {
                    let d = ray_dir(sa);
                    (a.0 + d.0 * len * sl, a.1 + d.1 * len * sl)
                } else {
                    (a.0 + dx * sl, a.1 + dy * sl)
                };
                let c2 = if g.get("endAngle").is_some() {
                    let d = ray_dir(ea);
                    (b.0 + d.0 * len * el, b.1 + d.1 * len * el)
                } else {
                    (b.0 - dx * el, b.1 - dy * el)
                };
                append_cubic(&mut out, a, c1, c2, b, 20);
                continue;
            }
            "diagonal" | "orthogonal" | "rotatedOrthogonal" | "intersectingRays" => {}
            _ => return None,
        }

        let mut u = num(g, "offsetStart", 0.);
        let mut v = num(g, "offsetEnd", 0.);
        let rev = g["reverse"] == true;
        let bend: Point;

        match kind {
            "diagonal" => {
                if rev {
                    std::mem::swap(&mut a, &mut b);
                    std::mem::swap(&mut u, &mut v);
                }
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let horiz = dx.abs() >= dy.abs();
                if horiz {
                    a.1 += u;
                } else {
                    a.0 += u;
                }
                let k = std::f64::consts::FRAC_1_SQRT_2;
                b.0 += v * k;
                b.1 += v * k * if dx * dy < 0. { 1. } else { -1. };
                bend = if horiz {
                    (b.0 - (b.1 - a.1).abs() * if b.0 > a.0 { 1. } else { -1. }, a.1)
                } else {
                    (a.0, b.1 - (b.0 - a.0).abs() * if b.1 > a.1 { 1. } else { -1. })
                };
                if rev {
                    std::mem::swap(&mut a, &mut b);
                }
            }
            "orthogonal" | "rotatedOrthogonal" => {
                let rotated = kind == "rotatedOrthogonal";
                if rotated {
                    a = rot45(a);
                    b = rot45(b);
                }
                let c = if rev {
                    a.0 += u;
                    b.1 += v;
                    (a.0, b.1)
                } else {
                    a.1 += u;
                    b.0 += v;
                    (b.0, a.1)
                };
                if rotated {
                    a = inv45(a);
                    b = inv45(b);
                    bend = inv45(c);
                } else {
                    bend = c;
                }
            }
            "intersectingRays" => {
                let p = ray_dir(num(g, "startAngle", 0.));
                let q = ray_dir(num(g, "endAngle", 90.));
                a = (a.0 - p.1 * u, a.1 + p.0 * u);
                b = (b.0 - q.1 * v, b.1 + q.0 * v);
                let det = p.0 * q.1 - p.1 * q.0;
                if det.abs() < 1e-8 {
                    if out.last() != Some(&a) {
                        out.push(a);
                    }
                    out.push(b);
                    continue;
                }
                let t = ((b.0 - a.0) * q.1 - (b.1 - a.1) * q.0) / det;
                bend = (a.0 + p.0 * t, a.1 + p.1 * t);
            }
            _ => unreachable!(),
        }

        if (bend.0 - a.0).hypot(bend.1 - a.1) < 1e-6 || (b.0 - bend.0).hypot(b.1 - bend.1) < 1e-6 {
            if out.last() != Some(&a) {
                out.push(a);
            }
            out.push(b);
            continue;
        }
        let s0 = step_toward(bend, a, radius);
        let s1 = step_toward(bend, b, radius);
        if out.last() != Some(&a) {
            out.push(a);
        }
        if radius > 0. && (s0.0 - s1.0).hypot(s0.1 - s1.1) > 1e-6 {
            if out.last() != Some(&s0) {
                out.push(s0);
            }
            append_quad(&mut out, s0, bend, s1, 8);
        } else {
            out.push(bend);
        }
        if out.last() != Some(&b) {
            out.push(b);
        }
    }

    Some(out)
}
