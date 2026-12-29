//! Draws the icons: a flat dark tile with two neon waves that cross each other. There is no shadow, no glow
//! and no depth in it: every pixel is the tile, one wave or the other.
//! cargo run -p minitoring-core --example icons -- assets
//! A second argument names a picture to write with every size on it, for judging the small ones.

type Colour = [f32; 3];
/// The tile is as wide as it is tall. All measures are thirty-seconds of its side.
const SIDE: f32 = 32.0;
const CORNER: f32 = 7.4;
const TILE: Colour = [11.0, 11.0, 20.0];
/// The wave that lies below, and the one across it.
const BELOW: Colour = [25.0, 240.0, 255.0];
const ABOVE: Colour = [255.0, 47.0, 208.0];
/// While the overlay is hidden.
const OFF: Colour = [142.0, 154.0, 163.0];
/// One wave as two curves that meet in the middle of the tile: start, two handles, the middle, two handles,
/// the end. The other wave is the same one upside down. Every size has this one picture, the smallest too.
const WAVE: [(f32, f32); 7] = [(5.0, 19.0), (9.0, 7.0), (12.5, 7.0), (16.0, 16.0), (19.5, 25.0), (23.0, 25.0), (27.0, 13.0)];
/// Half the width of a wave.
const HALF: f32 = 1.3;

fn mix(a: Colour, b: Colour, k: f32) -> Colour {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k.clamp(0.0, 1.0))
}
/// A wave as many short lines. `flip`: the other one, upside down.
fn wave(flip: bool) -> Vec<(f32, f32)> {
    const STEPS: usize = 24;
    let mut line = vec![(WAVE[0].0, if flip { SIDE - WAVE[0].1 } else { WAVE[0].1 })];
    for curve in [&WAVE[..4], &WAVE[3..]] {
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            let share = [(1.0 - t).powi(3), 3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t * t, t.powi(3)];
            let (x, y) = curve.iter().zip(share).fold((0.0, 0.0), |at, (p, k)| (at.0 + p.0 * k, at.1 + p.1 * k));
            line.push((x, if flip { SIDE - y } else { y }));
        }
    }
    line
}
/// How far the point is from the line.
fn far(line: &[(f32, f32)], u: f32, v: f32) -> f32 {
    let from = |w: &[(f32, f32)]| {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        let t = (((u - ax) * (bx - ax) + (v - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
        ((u - ax - t * (bx - ax)).powi(2) + (v - ay - t * (by - ay)).powi(2)).sqrt()
    };
    line.windows(2).map(from).fold(f32::MAX, f32::min)
}

/// One icon as RGBA, `size` pixels a side.
fn draw(size: usize, on: bool) -> Vec<u8> {
    let px = size as f32 / SIDE; // pixels in one measure
    let half = (HALF * px).max(0.95) / px; // never under a pixel
    let colours = if on { [BELOW, ABOVE] } else { [OFF, OFF] };
    let waves = [wave(false), wave(true)];
    let mut out = Vec::with_capacity(size * size * 4);
    for i in 0..size * size {
        let (u, v) = (((i % size) as f32 + 0.5) / px, ((i / size) as f32 + 0.5) / px);
        // how far outside the rounded square: below zero is inside
        let (dx, dy) = ((u - SIDE / 2.0).abs() - (SIDE / 2.0 - CORNER), (v - SIDE / 2.0).abs() - (SIDE / 2.0 - CORNER));
        let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - CORNER;
        let tile = (0.5 - outside * px).clamp(0.0, 1.0);
        let c = waves.iter().zip(colours).fold(TILE, |c, (line, colour)| mix(c, colour, (half - far(line, u, v)) * px + 0.5));
        out.extend(c.map(|x| x.round().clamp(0.0, 255.0) as u8));
        out.push((tile * 255.0).round() as u8);
    }
    out
}

fn png(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut e = png::Encoder::new(&mut buf, size as u32, (rgba.len() / size / 4) as u32);
    e.set_color(png::ColorType::Rgba);
    let mut w = e.write_header().unwrap();
    w.write_image_data(rgba).unwrap();
    drop(w);
    buf
}

/// Every size as it is, and the small ones enlarged, on a dark and on a light taskbar.
fn sheet(path: &str) {
    let (w, h) = (1180usize, 560usize);
    let rows = [([32u8, 32, 32], true), ([243, 243, 243], false)];
    let ground = |i: usize| rows[(i / w / 280).min(1)].0;
    let mut out: Vec<u8> = (0..w * h).flat_map(|i| [ground(i)[0], ground(i)[1], ground(i)[2], 255]).collect();
    let mut put = |x0: usize, y0: usize, size: usize, scale: usize, on: bool| {
        let icon = draw(size, on);
        for y in 0..size * scale {
            for x in 0..size * scale {
                let (s, d) = (&icon[((y / scale) * size + x / scale) * 4..][..4], &mut out[((y0 + y) * w + x0 + x) * 4..][..4]);
                let a = s[3] as f32 / 255.0;
                for k in 0..3 {
                    d[k] = (s[k] as f32 * a + d[k] as f32 * (1.0 - a)).round() as u8;
                }
            }
        }
    };
    for (row, (_, on)) in rows.into_iter().enumerate() {
        let y0 = row * 280;
        put(12, y0 + 12, 256, 1, on);
        let mut x = 290;
        for size in [16, 20, 24, 32, 48, 64] {
            put(x, y0 + 12, size, 1, on);
            x += size + 14;
        }
        put(290, y0 + 100, 16, 8, on);
        put(440, y0 + 100, 24, 6, on);
        put(606, y0 + 100, 32, 5, on);
        put(790, y0 + 12, 48, 5, on);
    }
    std::fs::write(path, png(w, &out)).unwrap();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("the folder to write the icons to");
    for (name, on) in [("minitoring.ico", true), ("minitoring-off.ico", false)] {
        let images: Vec<(usize, Vec<u8>)> = [16, 20, 24, 32, 48, 64, 256].into_iter().map(|n| (n, png(n, &draw(n, on)))).collect();
        if on {
            // the window and the desktop of SteamOS take the icon as a picture, and so does the README
            std::fs::write(format!("{dir}/minitoring-64.png"), &images[5].1).unwrap();
            std::fs::write(format!("{dir}/minitoring-256.png"), &images[6].1).unwrap();
        }
        let mut ico = vec![0, 0, 1, 0, images.len() as u8, 0];
        let mut at = 6 + 16 * images.len() as u32;
        for (n, d) in &images {
            ico.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
            ico.extend((d.len() as u32).to_le_bytes());
            ico.extend(at.to_le_bytes());
            at += d.len() as u32;
        }
        images.iter().for_each(|(_, d)| ico.extend(d));
        std::fs::write(format!("{dir}/{name}"), ico).unwrap();
    }
    if let Some(path) = args.next() {
        sheet(&path);
    }
}
