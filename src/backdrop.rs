//! Pictures that ffs paints itself, in the colors of the theme.

use image::{Rgba, RgbaImage};

use crate::fx::hash;
use crate::theme::{Rgb, Theme};

#[rustfmt::skip]
pub const NAMES: [&str; 14] = [
    "aurora", "gradient", "haze", "waves", "ripples", "mountains", "sunset",
    "stars", "bubbles", "contours", "hexagons", "grid", "dots", "rain",
];
const SIZE: (u32, u32) = (1600, 1000);

fn bell(x: f32, width: f32) -> f32 {
    (-(x / width).powi(2)).exp()
}

/// Mixes light of several colors. Returns the color and how strong it is.
fn blend(lights: &[(Rgb, f32)]) -> ([f32; 3], f32) {
    let sum: f32 = lights.iter().map(|l| l.1).sum();
    let part = |i: usize| lights.iter().map(|l| l.0[i] as f32 * l.1).sum::<f32>() / sum.max(0.001);
    ([part(0), part(1), part(2)], sum.min(1.0))
}

pub fn paint(name: &str, theme: &Theme) -> Option<RgbaImage> {
    let (accent, [_, red, green, yellow, blue, pink, cyan, _]) = (theme.accent, theme.ansi);
    let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
    let shade: Box<dyn Fn(f32, f32) -> ([f32; 3], f32)> = match name {
        // x goes from 0 to 1.6, y from 0 to 1.
        "aurora" => Box::new(move |x, y| {
            let curtain = |k: f32, color: Rgb| {
                let edge = 0.42 + 0.1 * k + 0.09 * (x * 3.1 + k * 1.9).sin() + 0.04 * (x * 8.3 - k).sin();
                let rays = 0.65 + 0.35 * (x * 26.0 + (x * 7.0 + k).sin() * 3.0).sin();
                let light = if y < edge { bell(edge - y, 0.3) * rays } else { bell(y - edge, 0.035) };
                (color, light * 0.75)
            };
            blend(&[curtain(0.0, green), curtain(1.0, accent), curtain(2.0, pink)])
        }),
        "gradient" => Box::new(move |x, y| {
            let t = ((x / 1.6 + y) / 2.0).clamp(0.0, 1.0);
            blend(&[(accent, (1.0 - t) * 0.9), (blue, bell(t - 0.5, 0.3) * 0.5), (pink, t * 0.9)])
        }),
        "haze" => Box::new(move |x, y| {
            let spot = |cx: f32, cy: f32, r: f32, color| (color, bell((x - cx).hypot(y - cy), r) * 0.9);
            blend(&[
                spot(0.2, 0.15, 0.42, accent),
                spot(1.35, 0.2, 0.4, pink),
                spot(0.75, 0.75, 0.45, blue),
                spot(1.5, 0.95, 0.35, red),
                spot(0.1, 0.95, 0.3, green),
            ])
        }),
        "waves" => Box::new(move |x, y| {
            let layer = |k: f32, color: Rgb| {
                let edge = 0.45 + 0.13 * k + 0.05 * (x * (4.0 - k * 0.6) + k * 2.2).sin() + 0.02 * (x * 9.0 + k).cos();
                (color, if y > edge { 0.22 + 0.1 * k * (y - edge) } else { 0.0 })
            };
            blend(&[layer(0.0, blue), layer(1.0, accent), layer(2.0, cyan), layer(3.0, pink)])
        }),
        "stars" => Box::new(move |x, y| {
            // One star in most tiles, somewhere inside.
            let tile = 0.028;
            let (column, row) = ((x / tile).floor(), (y / tile).floor());
            let (a, b, c) = (hash(column, row), hash(row + 7.0, column), hash(column + 3.0, row + 11.0));
            let size = 0.0006 + 0.0013 * c * c;
            let far = (x - (column + 0.2 + 0.6 * a) * tile).hypot(y - (row + 0.2 + 0.6 * b) * tile);
            let star = if hash(column + 5.0, row) > 0.35 { bell(far, size) * (0.35 + 0.65 * c) } else { 0.0 };
            let cloud = bell(y - 0.75 + x * 0.35, 0.22) * 0.16;
            blend(&[(if a > 0.8 { accent } else { [235, 240, 255] }, star), (blue, cloud), (pink, cloud * 0.6)])
        }),
        "grid" | "dots" => {
            let dots = name == "dots";
            Box::new(move |x, y| {
                let step = 0.04;
                let near = |v: f32| ((v / step).fract() - 0.5).abs() * step;
                let (dx, dy) = (0.02 - near(x), 0.02 - near(y));
                let mark = if dots { bell(dx.hypot(dy), 0.0022) } else { bell(dx, 0.0009).max(bell(dy, 0.0009)) * 0.6 };
                blend(&[(accent, mark), (accent, bell((x - 0.8).hypot(y), 0.7) * 0.12)])
            })
        }
        "rain" => Box::new(move |x, y| {
            let column = (x / 0.012).floor();
            let (speed, start) = (0.35 + 0.65 * hash(column, 2.0), hash(column, 9.0) * 1.6 - 0.3);
            let behind = (start - y) / speed;
            let inside = bell((x / 0.012).fract() - 0.5, 0.22);
            let light = if (0.0..0.5).contains(&behind) { (1.0 - behind * 2.0).powi(2) } else { 0.0 };
            blend(&[(if behind < 0.02 { [240, 255, 250] } else { accent }, light * inside * 0.9)])
        }),
        "contours" => Box::new(move |x, y| {
            let height = (x * 3.3 + (y * 2.7).sin() * 1.4).sin() + (y * 4.1 + (x * 2.3).cos() * 1.7).cos();
            let line = (height * 4.0).fract().abs();
            let mark = bell(line.min(1.0 - line), 0.04) * 0.4;
            blend(&[(accent, mark), (blue, bell(height - 1.2, 0.8) * 0.12)])
        }),
        "mountains" => Box::new(move |x, y| {
            let ridge = |k: f32| {
                let peaks = (x * (3.0 + k) + k * 2.7).sin() * 0.07 + (x * (7.3 + k * 2.0) + k).sin() * 0.03;
                0.5 + 0.13 * k - peaks - ((x * 19.0 + k * 5.0).sin() * 0.012).abs()
            };
            let hill = (0..4).rev().find(|&k| y > ridge(k as f32));
            let sun = bell((x - 1.1).hypot(y - 0.34), 0.11);
            match hill {
                Some(k) => blend(&[([blue, accent, cyan, pink][k], 0.24 + 0.16 * k as f32)]),
                None => blend(&[(red, sun * 0.8), (pink, bell(y - 0.55, 0.3) * 0.3)]),
            }
        }),
        "sunset" => Box::new(move |x, y| {
            let far = (x - 0.8).hypot(y - 0.52);
            // Bands that get wider further down cut the sun.
            let band = ((y - 0.45) * 22.0).fract() < (y - 0.4) * 1.6;
            let sun = if far < 0.27 && y < 0.72 && !(y > 0.45 && band) { 0.85 } else { 0.0 };
            let warm = ((y - 0.25) * 2.2).clamp(0.0, 1.0);
            let sky = bell(y - 0.72, 0.4) * 0.35;
            blend(&[(yellow, sun * (1.0 - warm)), (pink, sun * warm + sky), (blue, bell(far, 0.6) * 0.12)])
        }),
        "bubbles" => Box::new(move |x, y| {
            let tile = 0.2;
            let mut lights = vec![(accent, 0.03)];
            for (dx, dy) in (0..9).map(|i| ((i % 3 - 1) as f32, (i / 3 - 1) as f32)) {
                let (column, row) = ((x / tile).floor() + dx, (y / tile).floor() + dy);
                let (a, b, c) = (hash(column, row), hash(row + 5.0, column), hash(column + 9.0, row + 2.0));
                let size = 0.03 + 0.09 * c;
                let far = (x - (column + a) * tile).hypot(y - (row + b) * tile);
                let inside = if far < size { 0.1 + 0.16 * (far / size).powi(3) } else { 0.0 };
                lights.push(([accent, blue, pink, cyan][(a * 3.99) as usize], inside + bell(far - size, 0.002) * 0.3));
            }
            blend(&lights)
        }),
        "hexagons" => Box::new(move |x, y| {
            let (w, h) = (0.075, 0.075 * 3.0_f32.sqrt());
            let from = |ox: f32, oy: f32| {
                let (column, row) = (((x - ox) / w).round(), ((y - oy) / h).round());
                (x - ox - column * w, y - oy - row * h, hash(column + ox, row + oy * 3.0))
            };
            let (one, two) = (from(0.0, 0.0), from(w / 2.0, h / 2.0));
            let (dx, dy, tint) = if one.0.hypot(one.1) < two.0.hypot(two.1) { one } else { two };
            // From the middle to the nearest side.
            let side = dx.abs().max(dx.abs() * 0.5 + dy.abs() * 0.866);
            let near = bell((x - 1.2).hypot(y - 0.25), 0.8);
            let full = if tint > 0.8 { 0.3 * near } else { 0.0 };
            blend(&[
                (accent, bell(w / 2.0 - side, 0.0016) * (0.12 + 0.4 * near)),
                (if tint > 0.9 { pink } else { blue }, full),
            ])
        }),
        "ripples" => Box::new(move |x, y| {
            let ring = |cx: f32, cy: f32, color: Rgb| {
                let far = (x - cx).hypot(y - cy);
                (color, (0.5 + 0.5 * (far * 75.0).cos()).powi(3) * bell(far, 0.6) * 0.5)
            };
            blend(&[ring(0.35, 0.3, accent), ring(1.25, 0.8, cyan)])
        }),
        _ => return None,
    };
    Some(RgbaImage::from_fn(SIZE.0, SIZE.1, |px, py| {
        let (x, y) = (px as f32 / width * 1.6, py as f32 / height);
        let (color, strength) = shade(x, y);
        // Hides the steps between similar colors.
        let noise = hash(px as f32, py as f32) - 0.5;
        let [r, g, b] = color.map(|v| (v + noise * 3.0).clamp(0.0, 255.0) as u8);
        Rgba([r, g, b, (strength * 255.0 + noise * 2.0).clamp(0.0, 255.0) as u8])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_backdrop_shows_something_but_not_everywhere_the_same() {
        let theme = Theme::find("ffs-dark").unwrap();
        for name in NAMES {
            let picture = paint(name, theme).unwrap();
            let alphas = || picture.pixels().map(|p| p[3]);
            assert!(alphas().max().unwrap() > 60, "{name} is too faint");
            assert!(alphas().max() > alphas().min(), "{name} is flat");
        }
        assert!(paint("C:/hills.jpg", theme).is_none());
    }
}
