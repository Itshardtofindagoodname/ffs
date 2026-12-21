//! Pictures that ffs paints itself, in the colors of the theme.

use image::{Rgba, RgbaImage};

use crate::fx::hash;
use crate::theme::{Rgb, Theme};

pub const NAMES: [&str; 8] = ["aurora", "gradient", "haze", "waves", "stars", "grid", "dots", "rain"];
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
    let (accent, [_, red, green, _, blue, pink, cyan, _]) = (theme.accent, theme.ansi);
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
