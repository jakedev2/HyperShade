//! Tiny CPU-drawn images: the progress ring and the memory sparkline.
//! Drawn once per change into small buffers - no GPU, no vector renderer.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::TAU;

pub fn ring(pct: f32, size: u32) -> Image {
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    let px = buf.make_mut_slice();
    let s = size as f32;
    let c = s / 2.0;
    let thick = s * 0.105;
    let rmid = c - thick / 2.0 - s * 0.03;
    let pct = pct.clamp(0.0, 1.0);
    let end_ang = pct * TAU;

    let cap = |x: f32, y: f32, ang: f32| -> f32 {
        let cx = c + rmid * ang.sin();
        let cy = c - rmid * ang.cos();
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        (thick / 2.0 + 0.5 - d).clamp(0.0, 1.0)
    };

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = fx - c;
            let dy = fy - c;
            let dist = (dx * dx + dy * dy).sqrt();
            let band = (thick / 2.0 + 0.5 - (dist - rmid).abs()).clamp(0.0, 1.0);
            let mut ang = dx.atan2(-dy);
            if ang < 0.0 {
                ang += TAU;
            }
            let disc = ((rmid - thick / 2.0 - dist) + 0.5).clamp(0.0, 1.0) * 0.10;
            let track = band * 0.28;
            let prog = if pct > 0.0 {
                let arc = if ang <= end_ang { band } else { 0.0 };
                arc.max(cap(fx, fy, 0.0)).max(cap(fx, fy, end_ang))
            } else {
                0.0
            };
            let a = 1.0 - (1.0 - disc) * (1.0 - track) * (1.0 - prog);
            px[(y * size + x) as usize] = Rgba8Pixel { r: 255, g: 255, b: 255, a: (a * 255.0).round() as u8 };
        }
    }
    Image::from_rgba8(buf)
}

pub fn sparkline(values: &[f32], w: u32, h: u32) -> Image {
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let px = buf.make_mut_slice();
    let n = values.len().max(2);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for v in values {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if values.is_empty() || (hi - lo) < 1.0 {
        let mid = if values.is_empty() { 0.0 } else { (hi + lo) / 2.0 };
        lo = mid - 0.5;
        hi = mid + 0.5;
    }
    let wf = w as f32;
    let hf = h as f32;
    let pad = hf * 0.22;
    let ypos = |v: f32| -> f32 { hf - pad - (v - lo) / (hi - lo) * (hf - 2.0 * pad) };
    let step = (wf - 1.0 - pad) / (n as f32 - 1.0);
    let get = |i: usize| -> f32 { if values.is_empty() { 0.0 } else { values[i.min(values.len() - 1)] } };
    let lw = hf * 0.07 + 1.2;

    let last_x = pad * 0.5 + step * (n as f32 - 1.0);
    let last_y = ypos(get(n - 1));

    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let t = ((fx - pad * 0.5) / step).clamp(0.0, n as f32 - 1.0);
            let i = (t.floor() as usize).min(n - 2);
            let f = t - i as f32;
            let y0 = ypos(get(i));
            let y1 = ypos(get(i + 1));
            let yc = y0 + (y1 - y0) * f;
            let slope = (y1 - y0) / step;
            let d = (fy - yc).abs() / (1.0 + slope * slope).sqrt();
            let line = (lw / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            let fill = if fy > yc { 0.22 * (1.0 - ((fy - yc) / (hf - yc + 1.0)).clamp(0.0, 1.0)) } else { 0.0 };
            let dot = {
                let dd = ((fx - last_x).powi(2) + (fy - last_y).powi(2)).sqrt();
                (3.4 + 0.5 - dd).clamp(0.0, 1.0)
            };
            let a = line.max(fill).max(dot);
            px[(y * w + x) as usize] = Rgba8Pixel { r: 255, g: 255, b: 255, a: (a * 255.0).round() as u8 };
        }
    }
    Image::from_rgba8(buf)
}

/// Soft blurred backdrop, generated at runtime from the accent colour (no big image in the exe).
pub fn background(mid: u32, dark: bool) -> Image {
    let (w, h) = (480u32, 300u32);
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let px = buf.make_mut_slice();

    let m = [((mid >> 16) & 255) as f32, ((mid >> 8) & 255) as f32, (mid & 255) as f32];
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    let black = [8.0, 10.0, 16.0];
    let white = [255.0, 255.0, 255.0];

    // (centre x, centre y, radius x, radius y, colour, strength)
    let blobs: [(f32, f32, f32, f32, [f32; 3], f32); 5] = if dark {
        [
            (250.0, 235.0, 260.0, 110.0, mix(m, white, 0.12), 0.80),
            (70.0, 60.0, 170.0, 120.0, mix(m, black, 0.45), 0.60),
            (430.0, 70.0, 160.0, 130.0, m, 0.50),
            (380.0, 260.0, 170.0, 90.0, mix(m, white, 0.25), 0.40),
            (200.0, 30.0, 200.0, 60.0, mix(m, black, 0.6), 0.45),
        ]
    } else {
        [
            (250.0, 235.0, 260.0, 110.0, mix(m, white, 0.45), 0.85),
            (70.0, 60.0, 170.0, 120.0, mix(m, white, 0.70), 0.70),
            (430.0, 70.0, 160.0, 130.0, mix(m, white, 0.55), 0.60),
            (380.0, 260.0, 170.0, 90.0, mix(m, white, 0.35), 0.45),
            (200.0, 30.0, 200.0, 60.0, white, 0.60),
        ]
    };
    let base = if dark { mix(m, black, 0.90) } else { mix(m, white, 0.88) };

    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let mut c = base;
            for (cx, cy, rx, ry, col, k) in blobs.iter() {
                let d = ((fx - cx) / rx).powi(2) + ((fy - cy) / ry).powi(2);
                let a = (-d * 1.6).exp() * k;
                c = mix(c, *col, a.clamp(0.0, 1.0));
            }
            let vig = 1.0 - (if dark { 0.35 } else { 0.10 })
                * (((fx - w as f32 / 2.0) / (w as f32 * 0.83)).powi(2) + ((fy - h as f32 / 2.0) / (h as f32 * 0.9)).powi(2));
            px[(y * w + x) as usize] = Rgba8Pixel {
                r: (c[0] * vig).clamp(0.0, 255.0) as u8,
                g: (c[1] * vig).clamp(0.0, 255.0) as u8,
                b: (c[2] * vig).clamp(0.0, 255.0) as u8,
                a: 255,
            };
        }
    }
    Image::from_rgba8(buf)
}
