//! Counters that only grow, such as the time a processor has worked or the energy it has used.
//! How fast one grows is told between two looks at it. Looked at ten times a second, that would be a
//! number that jumps about, so the earlier look is taken from about a second back, however often it is
//! looked at.
use std::collections::VecDeque;

/// How far back the earlier look is, in seconds. A little under a second, for looks that come once a second
/// and not always on time.
const SPAN: f64 = 0.9;
/// A look fresher than this tells nothing yet.
const MIN: f64 = 0.2;

#[derive(Default)]
pub struct Past<T>(VecDeque<(f64, T)>);

impl<T: Clone> Past<T> {
    /// Remembers what the counter says at `now`, in seconds. Gives the look to compare it with: how long ago
    /// it was, and what the counter said then. Nothing right after the first look.
    pub fn look(&mut self, now: f64, v: T) -> Option<(f64, T)> {
        // the newest look that is old enough comes first, nothing older is needed
        while self.0.get(1).is_some_and(|l| now - l.0 >= SPAN) {
            self.0.pop_front();
        }
        let before = self.0.front().filter(|l| now - l.0 >= MIN).map(|l| (now - l.0, l.1.clone()));
        self.0.push_back((now, v));
        before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A counter that grows by 100 a second, looked at every `step` seconds: the rate each look tells.
    fn rates(step: f64, looks: usize) -> Vec<Option<(f64, f64)>> {
        let mut p = Past::default();
        (0..looks)
            .map(|i| {
                let t = 50.0 + i as f64 * step;
                p.look(t, t * 100.0).map(|(ago, was)| (ago, (t * 100.0 - was) / ago))
            })
            .collect()
    }
    #[test]
    fn about_a_second_back_however_often() {
        for step in [1.0, 0.5, 0.25, 0.1] {
            let r = rates(step, 40);
            assert_eq!(r[0], None, "nothing to compare the first look with");
            let (ago, rate) = r[39].unwrap();
            assert!((SPAN - 1e-9..1.0 + 1e-9).contains(&ago), "every {step} s it looks {ago} s back");
            assert!((rate - 100.0).abs() < 1e-6);
        }
    }
    #[test]
    fn the_first_number_comes_soon() {
        let r = rates(0.1, 4);
        assert_eq!((r[0], r[1]), (None, None), "0.1 s tells nothing yet");
        assert!(r[2].is_some_and(|(ago, _)| (ago - 0.2).abs() < 1e-9));
    }
    #[test]
    fn a_look_right_after_another_and_one_after_a_long_pause() {
        let mut p = Past::default();
        p.look(10.0, 0u64);
        p.look(11.0, 100);
        // a setting was changed: the same second is told again, not the last 30 ms
        assert_eq!(p.look(11.03125, 103), Some((1.03125, 0)));
        // nobody looked for a minute: the whole minute is told once, then a second again
        assert_eq!(p.look(71.0, 6100), Some((59.96875, 103)));
        assert_eq!(p.look(72.0, 6200), Some((1.0, 6100)));
        assert!(p.0.len() <= 3, "nothing piles up");
    }
}
