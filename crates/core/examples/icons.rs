//! Draws the icons: a square tile with the line of a pulse on it, whose two peaks make the M of Minitoring.
//! cargo run -p minitoring-core --example icons -- assets
//! A second argument names a picture to write with every size on it, for judging the small ones.

type Colour = [f32; 3];
/// The tile is as wide as it is tall. All measures are thirty-seconds of its side.
const SIDE: f32 = 32.0;
const CORNER: f32 = 7.4;
const TOP: Colour = [34.0, 46.0, 57.0];
const BOTTOM: Colour = [11.0, 15.0, 19.0];
/// Flat, up, half down, up again, down and flat.
const LINE: [(f32, f32); 7] = [(4.5, 20.5), (8.8, 20.5), (12.4, 9.2), (16.0, 17.2), (19.6, 9.2), (23.2, 20.5), (27.5, 20.5)];
/// The same for the smallest icons, next to the clock: larger on its tile, so the two peaks stay apart.
const SMALL: [(f32, f32); 7] = [(3.0, 21.5), (7.6, 21.5), (11.8, 7.6), (16.0, 17.0), (20.2, 7.6), (24.4, 21.5), (29.0, 21.5)];
/// Where the colour under the line has faded away.
const FLOOR: f32 = 28.0;
/// The line runs from the blue the overlay writes CPU in to the mint of its FPS.
const FROM: Colour = [123.0, 160.0, 248.0];
const TO: Colour = [143.0, 240.0, 212.0];
/// While the overlay is hidden.
const OFF: Colour = [142.0, 154.0, 163.0];

fn mix(a: Colour, b: Colour, k: f32) -> Colour {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k.clamp(0.0, 1.0))
}
/// How far the point is from the line, and how high the line is above or below it.
fn line(points: &[(f32, f32); 7], u: f32, v: f32) -> (f32, Option<f32>) {
    let mut height = None;
    let far = points.windows(2).map(|w| {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        if (ax..=bx).contains(&u) {
            height = Some(ay + (by - ay) * (u - ax) / (bx - ax));
        }
        let t = (((u - ax) * (bx - ax) + (v - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
        ((u - ax - t * (bx - ax)).powi(2) + (v - ay - t * (by - ay)).powi(2)).sqrt()
    });
    (far.fold(f32::MAX, f32::min), height)
}

/// One icon as RGBA, `size` pixels a side.
fn draw(size: usize, on: bool) -> Vec<u8> {
    let px = size as f32 / SIDE; // pixels in one measure
    let detail = size >= 24; // the small ones keep to the tile and the line
    let points = if detail { &LINE } else { &SMALL };
    let thick = (1.3 * px).max(0.95) / px;
    let mut out = Vec::with_capacity(size * size * 4);
    for i in 0..size * size {
        let (u, v) = (((i % size) as f32 + 0.5) / px, ((i / size) as f32 + 0.5) / px);
        // how far outside the rounded square: below zero is inside
        let (dx, dy) = ((u - SIDE / 2.0).abs() - (SIDE / 2.0 - CORNER), (v - SIDE / 2.0).abs() - (SIDE / 2.0 - CORNER));
        let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - CORNER;
        let tile = (0.5 - outside * px).clamp(0.0, 1.0);
        let mut c = mix(TOP, BOTTOM, v / SIDE);
        if detail {
            // a thin lighter edge, stronger at the top, as if lit from above
            let edge = (1.0 - (outside * px + 1.0).abs()).clamp(0.0, 1.0) * 0.16 * (1.0 - v / SIDE);
            c = mix(c, [255.0; 3], edge);
        }
        let colour = if on { mix(FROM, TO, (u - points[0].0) / (points[6].0 - points[0].0)) } else { OFF };
        let (far, height) = line(points, u, v);
        // under the line its colour fades away towards one floor, the way a graph is filled
        if let Some(h) = height.filter(|h| v > *h) {
            let fade = (1.0 - (v - h) / (FLOOR - h)).clamp(0.0, 1.0);
            c = mix(c, colour, fade * fade * if on { 0.38 } else { 0.14 });
        }
        c = mix(c, colour, (thick - far) * px + 0.5);
        if detail {
            // the point the line has reached
            let (ex, ey) = points[6];
            let r = ((u - ex).powi(2) + (v - ey).powi(2)).sqrt();
            c = mix(c, colour, (1.0 - r / 4.2).clamp(0.0, 1.0) * 0.35);
            c = mix(c, mix(colour, [255.0; 3], 0.55), (2.1 - r) * px + 0.5);
        }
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
