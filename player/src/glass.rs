//! Colours behind and on the glass.
use egui::Color32;
use image::RgbImage;
use image::imageops::FilterType;

use crate::library::Look;

const W: usize = 24;
const H: usize = 16;
const SCALE: usize = 4;
const NIGHT: [f64; 3] = [9., 14., 21.];

/// A colour from its hue in degrees, saturation and lightness.
pub fn shade(hue: f64, saturation: f64, lightness: f64) -> Color32 {
    let a = saturation * lightness.min(1. - lightness);
    let channel = |n: f64| {
        let k = (n + hue.rem_euclid(360.) / 30.) % 12.;
        (255. * (lightness - a * (k - 3.).min(9. - k).clamp(-1., 1.))).round() as u8
    };
    Color32::from_rgb(channel(0.), channel(8.), channel(4.))
}

/// 24 by 16 soft lights.
#[derive(Clone, PartialEq)]
pub struct Field(Vec<f64>);

impl Field {
    pub fn from_cover(cover: &RgbImage) -> Field {
        let small = image::imageops::resize(cover, W as u32, H as u32, FilterType::Triangle);
        Field(small.into_raw().into_iter().map(f64::from).collect()).soften()
    }

    /// The colours of the app icon, or the same scene around a chosen hue.
    pub fn scene(hue: Option<f64>) -> Field {
        let parts = |c: Color32| [c.r() as f64, c.g() as f64, c.b() as f64];
        let (ground, left, right) = match hue {
            Some(h) => (parts(shade(h, 0.42, 0.2)), parts(shade(h - 24., 0.5, 0.34)), parts(shade(h + 30., 0.6, 0.38))),
            None => ([30., 58., 72.], [52., 130., 110.], [40., 76., 160.]),
        };
        let light = |x: f64, y: f64, cx: f64, cy: f64, w: f64, h: f64| (1. - ((x - cx).powi(2) / w + (y - cy).powi(2) / h)).max(0.);
        let at = |i: usize| {
            let (c, x, y) = (i % 3, (i / 3 % W) as f64, (i / 3 / W) as f64);
            ground[c] + light(x, y, 3., 2., 110., 60.) * left[c] + light(x, y, 21., 13., 130., 70.) * right[c]
        };
        Field((0..W * H * 3).map(at).collect()).soften()
    }

    fn soften(self) -> Field {
        let mut field = self.0;
        for pass in 0..6 {
            field = (0..field.len())
                .map(|i| {
                    let (c, x, y) = (i % 3, (i / 3 % W) as isize, (i / 3 / W) as isize);
                    let near = |d: isize| {
                        let (px, py) = if pass % 2 == 0 { ((x + d).clamp(0, W as isize - 1), y) } else { (x, (y + d).clamp(0, H as isize - 1)) };
                        field[(py as usize * W + px as usize) * 3 + c]
                    };
                    (-2..=2).map(near).sum::<f64>() / 5.
                })
                .collect();
        }
        Field(field)
    }

    /// The picture behind the glass as RGBA.
    pub fn backdrop(&self, look: &Look) -> ([usize; 2], Vec<u8>) {
        let (vividness, brightness) = (0.029 * look.colour as f64, 0.5 + 0.01 * look.light as f64);
        let mut colours = vec![0.; self.0.len()];
        for (from, to) in self.0.chunks_exact(3).zip(colours.chunks_exact_mut(3)) {
            let grey = from.iter().sum::<f64>() / 3.;
            for c in 0..3 {
                to[c] = (grey + vividness * (from[c] - grey)).max(0.);
            }
            // Bright covers are pulled down so white text keeps its contrast.
            let peak = to.iter().copied().fold(1., f64::max);
            let gain = brightness * (74. / peak).min(0.62);
            for c in 0..3 {
                to[c] = NIGHT[c] + to[c] * gain;
            }
        }
        let (width, height) = (W * SCALE, H * SCALE);
        let mut pixels = Vec::with_capacity(width * height * 4);
        let place = |v: usize, limit: usize| {
            let f = ((v as f64 + 0.5) / SCALE as f64 - 0.5).clamp(0., limit as f64 - 1.);
            (f as usize, (f as usize + 1).min(limit - 1), f.fract())
        };
        for y in 0..height {
            for x in 0..width {
                let ((x0, x1, u), (y0, y1, v)) = (place(x, W), place(y, H));
                for c in 0..3 {
                    let at = |px: usize, py: usize| colours[(py * W + px) * 3 + c];
                    let upper = at(x0, y0) * (1. - u) + at(x1, y0) * u;
                    let lower = at(x0, y1) * (1. - u) + at(x1, y1) * u;
                    pixels.push((upper * (1. - v) + lower * v + 0.5).min(255.) as u8);
                }
                pixels.push(255);
            }
        }
        ([width, height], pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_stays_dark_enough_for_white_text() {
        let white = RgbImage::from_pixel(64, 64, image::Rgb([255, 255, 255]));
        let look = Look { light: 100, colour: 100, ..Default::default() };
        let (_, pixels) = Field::from_cover(&white).backdrop(&look);
        assert!(pixels.chunks_exact(4).all(|p| p[..3].iter().all(|v| *v < 150)), "{:?}", &pixels[..4]);
        assert_eq!(shade(155., 1., 0.87), Color32::from_rgb(189, 255, 227));
    }
}
