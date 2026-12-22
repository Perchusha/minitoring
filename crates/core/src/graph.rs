//! The frame-time graph as an endless strip of pixel columns.
//! Column `c` covers the time from `c / speed` to `(c + 1) / speed` seconds, so a finished column never
//! changes: the strip is drawn once and the system slides it.
use crate::canvas::over;
use crate::overlay::MINT;
use std::collections::VecDeque;

const TOPS: [f32; 9] = [6.0, 10.0, 16.0, 25.0, 40.0, 70.0, 120.0, 250.0, 600.0];

pub struct Graph {
    /// (time in s, frame time in ms); NaN marks a break in the line
    points: VecDeque<(f64, f32)>,
    top_ms: f32,
    avg_ms: f32,
    pub speed: f64,
    pub h: usize,
    line_w: f32,
    keep_s: f64,
}

impl Graph {
    pub fn new(speed: f64, h: usize, line_w: f32, keep_s: f64) -> Self {
        Self { points: VecDeque::new(), top_ms: 16.0, avg_ms: 0.0, speed, h, line_w, keep_s }
    }
    pub fn clear(&mut self) {
        self.points.clear();
        self.avg_ms = 0.0;
    }
    /// Returns true when the vertical scale changed and the whole strip has to be redrawn.
    pub fn push(&mut self, t: f64, ms: Option<f32>) -> bool {
        self.points.push_back((t, ms.unwrap_or(f32::NAN)));
        while self.points.front().is_some_and(|p| p.0 < t - self.keep_s) {
            self.points.pop_front();
        }
        let Some(ms) = ms else { return false };
        self.avg_ms = if self.avg_ms == 0.0 { ms } else { self.avg_ms + (ms - self.avg_ms) * (ms / 1000.0).min(0.2) };
        let want = self.avg_ms * 2.5;
        let lower = TOPS.iter().rev().find(|&&v| v < self.top_ms).copied().unwrap_or(0.0);
        if want > self.top_ms || want < lower * 0.8 {
            let top = TOPS.iter().find(|&&v| v >= want).copied().unwrap_or(TOPS[8]);
            return std::mem::replace(&mut self.top_ms, top) != top;
        }
        false
    }
    pub fn last_time(&self) -> Option<f64> {
        self.points.back().map(|p| p.0)
    }
    pub fn column_at(&self, t: f64) -> i64 {
        (t * self.speed).floor() as i64
    }
    fn y(&self, ms: f32) -> f32 {
        let half = self.line_w / 2.0;
        self.h as f32 - half - (ms / self.top_ms).min(1.0) * (self.h as f32 - 2.0 * half)
    }
    /// The stretch of the line inside one column: lowest and highest frame time.
    /// With many frames per pixel the usual jitter is averaged into a thin line, and only a frame that
    /// really stands out is drawn at its full height.
    fn span(&self, from: f64, to: f64, start: &mut usize) -> Option<(f32, f32)> {
        while *start + 1 < self.points.len() && self.points[*start + 1].0 <= from {
            *start += 1;
        }
        let mut out: Option<(f32, f32)> = None;
        let (mut sum, mut n) = (0.0f32, 0u32);
        let mut add = |v: f32| out = Some(out.map_or((v, v), |(a, b)| (a.min(v), b.max(v))));
        for i in *start..self.points.len().saturating_sub(1) {
            let (a, b) = (self.points[i], self.points[i + 1]);
            if a.0 >= to {
                break;
            }
            if a.1.is_nan() || b.1.is_nan() || b.0 <= from {
                continue;
            }
            let at = |t: f64| a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0).max(1e-9)) as f32;
            let (v0, v1) = (at(from.max(a.0)), at(to.min(b.0)));
            add(v0);
            add(v1);
            sum += (v0 + v1) / 2.0;
            n += 1;
        }
        let (lo, hi) = out?;
        let mean = sum / n as f32;
        Some(if n < 3 { (lo, hi) } else { (mean, if hi > mean * 1.3 { hi } else { mean }) })
    }
    /// Draws columns `first .. first + n` into `out`, `n` pixels per row, premultiplied BGRA.
    pub fn draw(&self, first: i64, n: usize, out: &mut Vec<u32>) {
        out.clear();
        out.resize(n * self.h, 0);
        let half = self.line_w / 2.0;
        let mut start = self.points.partition_point(|p| p.0 <= first as f64 / self.speed).saturating_sub(1);
        for x in 0..n {
            let c = (first + x as i64) as f64;
            let Some((lo, hi)) = self.span(c / self.speed, (c + 1.0) / self.speed, &mut start) else { continue };
            let (y0, y1) = (self.y(hi) - half, self.y(lo) + half);
            for y in (y0.floor().max(0.0) as usize)..(y1.ceil() as usize).min(self.h) {
                let cov = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
                over(&mut out[y * n + x], MINT, cov);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn filled() -> Graph {
        let mut g = Graph::new(40.0, 32, 1.4, 30.0);
        let mut t = 10.0;
        for i in 0..2000 {
            let ms = if i == 1000 { 30.0 } else { 5.0 };
            t += ms as f64 / 1000.0;
            g.push(t, Some(ms));
        }
        g
    }
    #[test]
    fn pieces_join_without_seams() {
        let g = filled();
        let (mut whole, mut a, mut b) = (vec![], vec![], vec![]);
        let c = g.column_at(15.0) - 40;
        g.draw(c, 100, &mut whole);
        g.draw(c, 37, &mut a);
        g.draw(c + 37, 63, &mut b);
        for y in 0..g.h {
            assert_eq!(whole[y * 100..y * 100 + 37], a[y * 37..y * 37 + 37]);
            assert_eq!(whole[y * 100 + 37..y * 100 + 100], b[y * 63..y * 63 + 63]);
        }
    }
    #[test]
    fn one_slow_frame_makes_a_spike() {
        let g = filled();
        let mut px = vec![];
        let c = g.column_at(15.0) - 20;
        g.draw(c, 40, &mut px);
        assert!((0..40).any(|x| px[x] != 0), "spike reaches the top row");
        assert!((0..40).all(|x| (0..g.h).any(|y| px[y * 40 + x] != 0)), "line has no holes");
    }
    #[test]
    fn break_in_the_line_and_scale() {
        let mut g = Graph::new(40.0, 32, 1.4, 30.0);
        g.push(1.0, None);
        assert!((0..200).any(|i| g.push(1.0 + i as f64 * 0.033, Some(33.0))), "scale grows for 30 FPS");
        assert!(g.top_ms > 33.0);
        g.push(20.0, None);
        let mut px = vec![];
        g.draw(g.column_at(12.0), 40, &mut px);
        assert!(px.iter().all(|&p| p == 0));
    }
}
