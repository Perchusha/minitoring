//! Draws the tray icons. cargo run -p minitoring-core --example icons -- assets
use minitoring_core::canvas::{over, Canvas};
fn draw(size: usize, line: [u8; 3]) -> Vec<u32> {
    let s = size as f32 / 32.0;
    let mut cv = Canvas::new(size, (20.0 * s).round() as usize);
    cv.rounded_box(10.0 * s, [0x15, 0x1B, 0x20], 1.0);
    let pts = [(5.0, 10.5), (10.0, 10.5), (13.0, 5.0), (18.0, 15.0), (21.0, 10.5), (27.0, 10.5)];
    let half = (1.25 * s).max(0.75);
    let mut out = vec![0u32; size * size];
    let top = (size - cv.h) / 2;
    for y in 0..cv.h {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = pts
                .windows(2)
                .map(|w| {
                    let (ax, ay, bx, by) = (w[0].0 * s, w[0].1 * s, w[1].0 * s, w[1].1 * s);
                    let t = (((px - ax) * (bx - ax) + (py - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
                    ((px - ax - t * (bx - ax)).powi(2) + (py - ay - t * (by - ay)).powi(2)).sqrt()
                })
                .fold(f32::MAX, f32::min);
            let p = &mut cv.px[y * size + x];
            over(p, line, (half - d + 0.5).clamp(0.0, 1.0));
            out[(top + y) * size + x] = *p;
        }
    }
    out
}
fn main() {
    let dir = std::env::args().nth(1).unwrap();
    for (name, line) in [("minitoring.ico", [0x8F, 0xF0, 0xD4]), ("minitoring-off.ico", [0x8E, 0x9A, 0xA3])] {
        let images: Vec<(usize, Vec<u8>)> = [16, 20, 24, 32, 48, 64, 256]
            .into_iter()
            .map(|n| {
                let mut rgba = Vec::new();
                for p in draw(n, line) {
                    let [b, g, r, a] = p.to_le_bytes();
                    let un = |c: u8| if a == 0 { 0 } else { (c as u32 * 255 / a as u32).min(255) as u8 };
                    rgba.extend([un(r), un(g), un(b), a]);
                }
                let mut buf = Vec::new();
                let mut e = png::Encoder::new(&mut buf, n as u32, n as u32);
                e.set_color(png::ColorType::Rgba);
                let mut w = e.write_header().unwrap();
                w.write_image_data(&rgba).unwrap();
                drop(w);
                (n, buf)
            })
            .collect();
        if name == "minitoring.ico" {
            std::fs::write(format!("{dir}/minitoring-64.png"), &images[5].1).unwrap();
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
}
