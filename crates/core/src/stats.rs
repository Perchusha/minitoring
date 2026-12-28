//! FPS and "1% / 0.1% low" from frame timestamps.
use std::collections::VecDeque;

/// The lows look back this far. A slow frame holds the number down until it is older than this, so with a
/// longer history the 0.1% low stands still for most of a minute.
const HISTORY_S: f64 = 10.0;
/// Fewer frames than this say nothing about the slow ones yet.
const MIN_FRAMES: usize = 100;
/// A pause longer than this is a loading screen or alt-tab, not a slow frame.
const GAP_S: f64 = 2.0;

#[derive(Default)]
pub struct FrameStats {
    frames: VecDeque<(f64, f32)>, // (time the frame was shown, its frame time in ms)
    last: Option<f64>,
    scratch: Vec<f32>,
}

impl FrameStats {
    pub fn reset(&mut self) {
        self.frames.clear();
        self.last = None;
    }
    /// The next frame starts afresh: some before it were not seen.
    pub fn pause(&mut self) {
        self.last = None;
    }
    /// `t` in seconds. Returns the frame time in ms, unless this is the first frame after a pause.
    pub fn push(&mut self, t: f64) -> Option<f32> {
        let dt = t - self.last.replace(t)?;
        if !(0.0..GAP_S).contains(&dt) {
            return None;
        }
        let ms = (dt * 1000.0) as f32;
        self.add(t, ms);
        Some(ms)
    }
    /// A frame whose frame time is already known, so that it doesn't matter if some before it were not seen.
    pub fn add(&mut self, t: f64, ms: f32) {
        self.frames.push_back((t, ms));
        while self.frames.front().is_some_and(|f| f.0 < t - HISTORY_S) {
            self.frames.pop_front();
        }
    }
    /// Average over the last second before `now`.
    pub fn fps(&self, now: f64) -> Option<u32> {
        let (mut n, mut ms) = (0u32, 0f64);
        for f in self.frames.iter().rev().take_while(|f| f.0 > now - 1.0) {
            n += 1;
            ms += f.1 as f64;
        }
        (ms > 0.0).then(|| (n as f64 * 1000.0 / ms).round() as u32)
    }
    /// FPS of the frame that is slower than all but `share` of the frames (0.001 for "0.1%").
    /// While the share is less than two frames, it is the slowest frame.
    pub fn low(&mut self, share: f64) -> Option<u32> {
        let n = self.frames.len();
        if n < MIN_FRAMES {
            return None;
        }
        self.scratch.clear();
        self.scratch.extend(self.frames.iter().map(|f| f.1));
        let k = ((n as f64 * share) as usize).clamp(1, n) - 1;
        let (_, v, _) = self.scratch.select_nth_unstable_by(k, |a, b| b.total_cmp(a));
        (*v > 0.0).then(|| (1000.0 / *v).round() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steady_rate_and_lows() {
        let mut s = FrameStats::default();
        let mut t = 100.0;
        s.push(t);
        for i in 1..=8000 {
            t += if i % 1000 == 0 { 0.050 } else { 0.002 }; // one 50 ms hitch per 1000 frames
            s.push(t);
        }
        assert_eq!(s.low(0.001), Some(20));
        assert_eq!(s.low(0.01), Some(500));
        for _ in 0..600 {
            t += 0.002;
            s.push(t);
        }
        assert_eq!(s.fps(t), Some(500));
    }
    #[test]
    fn lows_come_early_and_let_go_of_a_hitch() {
        let mut s = FrameStats::default();
        let mut t = 100.0;
        s.push(t);
        let mut run = |s: &mut FrameStats, frames: usize, dt: f64| {
            for _ in 0..frames {
                t += dt;
                s.push(t);
            }
            s.low(0.001)
        };
        assert_eq!(run(&mut s, 99, 0.0125), None);
        assert_eq!(run(&mut s, 1, 0.0125), Some(80), "after 100 frames, not 1000");
        assert_eq!(run(&mut s, 1, 0.050), Some(20), "a hitch shows at once");
        assert_eq!(run(&mut s, 720, 0.0125), Some(20), "and stays for 9 seconds");
        assert_eq!(run(&mut s, 160, 0.0125), Some(80), "but not for 11");
    }
    #[test]
    fn pause_is_not_a_frame() {
        let mut s = FrameStats::default();
        s.push(1.0);
        assert_eq!(s.push(1.01).map(|v| v.round()), Some(10.0));
        assert_eq!(s.push(9.0), None);
        assert_eq!(s.fps(9.0), None);
        assert_eq!(s.low(0.001), None);
    }
    #[test]
    fn history_is_bounded() {
        let mut s = FrameStats::default();
        for i in 0..40_000 {
            s.push(i as f64 * 0.005);
        }
        assert!(s.frames.len() <= 2_002, "{}", s.frames.len());
    }
}
