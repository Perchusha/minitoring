//! The frames of one game, whichever way they were counted.
use minitoring_core::{config::Metrics, overlay::Readings, stats::FrameStats};
use std::collections::HashMap;

/// Longer than this is not a slow frame but a pause.
const PAUSE_MS: f32 = 2000.0;

#[derive(Default)]
struct Source {
    stats: FrameStats,
    last: f64,
    /// When the current run of frames without a pause began.
    run_start: f64,
    /// Frames since the last choice.
    count: u32,
}

/// A game can draw into several windows, one inside another: the busiest one is followed.
#[derive(Default)]
pub struct Frames {
    sources: HashMap<u32, Source>,
    current: u32,
}
impl Frames {
    /// A frame shown at `t`; its frame time too, if whoever counted knows it.
    /// Returns what the graph should get, if this is the window that is followed.
    pub fn push(&mut self, source: u32, t: f64, ms: Option<f32>) -> Option<(f64, Option<f32>)> {
        if self.sources.is_empty() {
            self.current = source;
        }
        let s = self.sources.entry(source).or_default();
        if t < s.last {
            return None;
        }
        let ms = match ms {
            // the first frame after a loading screen took as long as all of it
            Some(ms) if ms > PAUSE_MS => None,
            Some(ms) => {
                s.stats.add(t, ms);
                Some(ms)
            }
            None => s.stats.push(t),
        };
        if t - s.last > 0.5 {
            s.run_start = t;
        }
        s.last = t;
        s.count += 1;
        (source == self.current).then_some((t, ms))
    }
    /// Once a second: is another window busier now? Returns true if it is, and is followed from here on.
    pub fn choose(&mut self) -> bool {
        let now = self.sources.get(&self.current).map_or(0, |s| s.count);
        let best = self.sources.iter().max_by_key(|s| s.1.count).map(|(id, s)| (*id, s.count));
        self.sources.values_mut().for_each(|s| s.count = 0);
        match best {
            Some((id, n)) if id != self.current && n > now * 2 => {
                self.current = id;
                true
            }
            _ => false,
        }
    }
    /// Nobody counts for a while.
    pub fn pause(&mut self) {
        self.sources.values_mut().for_each(|s| s.stats.pause());
    }
    pub fn fill(&mut self, r: &mut Readings, m: &Metrics, now: f64) {
        let Some(s) = self.sources.get_mut(&self.current).filter(|s| now - s.last < 2.5) else { return };
        r.fps = s.stats.fps(s.last);
        r.frame_time = r.fps.filter(|f| *f > 0).map(|f| 1000.0 / f as f32);
        r.low01 = m.low01.then(|| s.stats.low(0.001)).flatten();
        r.low1 = m.low1.then(|| s.stats.low(0.01)).flatten();
    }
    /// Has it been drawing without a pause for a few seconds, as a game does?
    pub fn steady(&self, now: f64) -> bool {
        let s = self.sources.get(&self.current);
        s.is_some_and(|s| now - s.last < 1.5 && s.last - s.run_start > 4.0 && s.stats.fps(s.last).is_some_and(|f| f >= 20))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fps(f: &mut Frames, now: f64) -> Option<u32> {
        let mut r = Readings::default();
        f.fill(&mut r, &Metrics::default(), now);
        r.fps
    }
    #[test]
    fn follows_the_busiest_window() {
        let mut f = Frames::default();
        f.push(1, 100.0, None);
        for i in 0..600 {
            f.push(2, 100.0 + i as f64 / 120.0, None);
        }
        assert!(f.choose());
        assert_eq!(fps(&mut f, 105.0), Some(120));
        assert!(f.steady(105.0));
        assert!(!f.choose());
        assert_eq!(fps(&mut f, 110.0), None); // the frames have stopped
    }
    #[test]
    fn missed_frames_do_not_lower_the_fps() {
        let mut f = Frames::default();
        for i in 0..200 {
            f.push(1, 100.0 + i as f64 * 0.010, Some(5.0)); // every second one was seen
        }
        assert_eq!(fps(&mut f, 102.0), Some(200));
    }
    #[test]
    fn a_pause_is_not_a_slow_frame() {
        let mut f = Frames::default();
        assert_eq!(f.push(1, 100.0, Some(60_000.0)), Some((100.0, None)));
        for i in 1..200 {
            f.push(1, 100.0 + i as f64 * 0.010, Some(10.0));
        }
        let mut r = Readings::default();
        f.fill(&mut r, &Metrics { low01: true, ..Metrics::default() }, 102.0);
        assert_eq!((r.fps, r.low01), (Some(100), Some(100)));
    }
}
