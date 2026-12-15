// SPDX-License-Identifier: GPL-3.0-only
//! Rough label width estimator for CSL schematic layout.

pub(crate) fn approx_text_width(text: &str, size: f64) -> f64 {
    let units: f64 = text
        .chars()
        .map(|c| if c.is_ascii() { 0.62 } else { 1.0 })
        .sum();
    units * size
}
