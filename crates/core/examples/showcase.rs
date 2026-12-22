//! Draws every view over a made-up scene, for the README and for looking at the design without a game.
//! cargo run -p minitoring-core --example showcase -- docs/overlay.png
use minitoring_core::{canvas::over, config::*, graph::Graph, overlay::*};

const W: usize = 1600;
const H: usize = 640;
const SCALE: f32 = 2.0;

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}
fn scene(x: f32, y: f32) -> [f32; 3] {
    let mut c = mix([22.0, 35.0, 45.0], [84.0, 112.0, 125.0], y / H as f32);
    let moon = ((x - 1290.0).powi(2) + (y - 200.0).powi(2)).sqrt();
    c = mix(c, [215.0, 221.0, 214.0], (92.5 - moon).clamp(0.0, 1.0));
    for (base, height, freq, shift, color) in [
        (430.0, 90.0, 0.0042, 0.6, [58.0, 81.0, 96.0]),
        (510.0, 46.0, 0.0061, 2.1, [38.0, 59.0, 71.0]),
        (585.0, 26.0, 0.0085, 4.4, [20.0, 34.0, 43.0]),
    ] {
        let top = base - height * ((x * freq + shift).sin() * 0.6 + (x * freq * 2.3 + shift).sin() * 0.4);
        c = mix(c, color, (y - top + 0.5).clamp(0.0, 1.0));
    }
    c
}

fn main() {
    let path = std::env::args().nth(1).expect("where to write the PNG");
    let mut out: Vec<[f32; 3]> = (0..W * H).map(|i| scene((i % W) as f32, (i / W) as f32)).collect();
    let unit = |t, l, p| Unit { temp: Some(t), load: Some(l), power: Some(p) };
    let r = Readings { cpu: unit(56.0, 33.0, 67.0), gpu: unit(63.0, 98.0, 324.0), fps: Some(196), low01: Some(121), ..Default::default() };
    for (view, place, x0, y0) in [
        (View::Minimal, Place::Left, 48, 48),
        (View::Detailed, Place::Center, 48, 132),
        (View::Detailed, Place::Left, 48, 250),
        (View::Graph, Place::Left, 450, 250),
    ] {
        let cfg = Config { view, place, ..Config::default() };
        let mut room = Room::default();
        room.update(&r, 0.0);
        let mut p = Scene::new(&cfg, &r, &room, SCALE).draw();
        if let Some(g) = p.graph {
            let mut graph = Graph::new(40.0 * SCALE as f64, g.h as usize, 1.4 * SCALE, 30.0);
            let (mut t, mut seed) = (0.0f64, 7u32);
            while t < 6.0 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let slow = [(1.4, 8.6), (3.1, 11.5)].iter().find(|s| (s.0..s.0 + 0.006).contains(&t)).map(|s| s.1);
                let ms = slow.unwrap_or(4.7 + (seed >> 24) as f64 / 255.0 + (t * 3.0).sin() * 0.25);
                t += ms / 1000.0;
                graph.push(t, Some(ms as f32));
            }
            let mut px = Vec::new();
            graph.draw(40, g.w as usize, &mut px);
            for (i, s) in px.iter().enumerate().filter(|(_, s)| **s != 0) {
                let (x, y) = (g.x as usize + i % g.w as usize, g.y as usize + i / g.w as usize);
                over(&mut p.canvas.px[y * p.canvas.w + x], MINT, (s >> 24) as f32 / 255.0);
            }
        }
        for (i, s) in p.canvas.px.iter().enumerate() {
            let [b, g, r, a] = s.to_le_bytes().map(|v| v as f32);
            let d = &mut out[(y0 + i / p.canvas.w) * W + x0 + i % p.canvas.w];
            *d = [r + d[0] * (1.0 - a / 255.0), g + d[1] * (1.0 - a / 255.0), b + d[2] * (1.0 - a / 255.0)];
        }
    }
    let rgb: Vec<u8> = out.iter().flatten().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), W as u32, H as u32);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&rgb).unwrap();
}
