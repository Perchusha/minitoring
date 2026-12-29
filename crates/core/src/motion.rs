//! How the overlay moves on screen. Another size or view makes the box flow from the old shape into the
//! new one, and the whole overlay slides out from under the top edge when it is shown, and back when it
//! is hidden. Digits that change in their places are simply shown: that reads best.
use crate::canvas::{in_box, Canvas};
use crate::overlay::{Scene, Shape};

/// How long the box takes from one shape to another, in seconds.
pub const MORPH: f64 = 0.18;
/// How long the graph takes to come back into sight after that.
pub const FADE: f64 = 0.12;
/// How long the overlay takes to come into sight, or to leave.
pub const SLIDE: f64 = 0.18;
/// How far above its place it starts, in px at 100% scaling.
pub const RISE: f32 = 12.0;

fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p).powi(3)
}
fn ease_in(p: f32) -> f32 {
    p * p * p
}
fn ease_both(p: f32) -> f32 {
    if p < 0.5 {
        4.0 * p * p * p
    } else {
        1.0 - (2.0 - 2.0 * p).powi(3) / 2.0
    }
}
/// How far a part of the whole way has come: 0 before `a`, 1 after `b`.
fn part(p: f32, a: f32, b: f32) -> f32 {
    ((p - a) / (b - a)).clamp(0.0, 1.0)
}

/// The way into sight, or out of it.
pub struct Slide {
    from: f32,
    to: f32,
    start: f64,
}
impl Slide {
    /// `there`: how much of the overlay is in sight now, 0 to 1. A turn in the middle of the way goes
    /// on from there, and takes as much less time.
    pub fn new(there: f32, show: bool, now: f64) -> Self {
        Self { from: there, to: if show { 1.0 } else { 0.0 }, start: now }
    }
    pub fn shows(&self) -> bool {
        self.to > 0.5
    }
    /// How much is in sight at `now`, and whether the way has ended.
    pub fn at(&self, now: f64) -> (f32, bool) {
        let far = (self.to - self.from).abs() as f64;
        let p = if far > 0.0 { ((now - self.start) / (SLIDE * far)) as f32 } else { 1.0 };
        if p >= 1.0 {
            return (self.to, true);
        }
        // it arrives softly, and leaves slowly at first
        let p = p.max(0.0);
        let e = if self.shows() { ease_out(p) } else { ease_in(p) };
        (self.from + (self.to - self.from) * e, false)
    }
}
/// How far above its place the overlay is while `there` of it (0 to 1) is in sight, in px.
pub fn rise(there: f32, scale: f32) -> i32 {
    (RISE * scale * (1.0 - there)).round() as i32
}

/// A box at one moment: where it begins, how large, how round and how solid it is.
#[derive(Clone, Copy)]
struct Frame {
    left: f32,
    w: f32,
    h: f32,
    radius: f32,
    solid: f32,
}
impl Frame {
    fn of(s: &Shape, left: i32) -> Self {
        Self { left: left as f32, w: s.text.w as f32, h: s.text.h as f32, radius: s.radius, solid: s.opacity }
    }
    fn toward(self, to: Frame, e: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * e;
        let (left, w, h) = (mix(self.left, to.left), mix(self.w, to.w), mix(self.h, to.h));
        Self { left, w, h, radius: mix(self.radius, to.radius), solid: mix(self.solid, to.solid) }
    }
}

/// The box flows from one shape into another. All of it is drawn into one area that holds both shapes,
/// so the window doesn't have to follow every step.
pub struct Morph {
    from: Shape,
    to: Shape,
    /// Most of the text stands in the same places in both. Then one is mixed into the other. Otherwise
    /// that would show both at once, so the old text leaves before the new one comes.
    alike: bool,
    /// Where the two begin inside that area, and how large it is.
    from_x: i32,
    to_x: i32,
    w: usize,
    h: usize,
    /// The box at the start, and how solid the old text is then.
    first: Frame,
    old: f32,
    start: f64,
}
impl Morph {
    /// The way from the picture on screen to the next one, if there is one to go: digits that change in
    /// their places are shown at once. `from`: the picture on screen, its scene and where it begins. `to`:
    /// the same of the new one. `before`: what was on its way to the picture on screen.
    pub fn next(before: Option<Morph>, from: (&Canvas, &Scene, i32), to: (&Canvas, &Scene, i32), now: f64) -> Option<Morph> {
        let ((old, was, old_left), (new, scene, left)) = (from, to);
        let same_size = (old.w, old.h) == (new.w, new.h);
        match before.filter(|m| !m.is_over(now)) {
            // the box goes on toward the new picture
            Some(mut m) if same_size => {
                m.aim_at(scene.shape());
                Some(m)
            }
            // and toward another shape from where it is
            Some(m) => {
                let area = m.left(old_left);
                Some(m.turned(area, scene.shape(), left, now))
            }
            None if same_size => None,
            None => Some(Morph::new(was.shape(), old_left, scene.shape(), left, now)),
        }
    }
    /// `from_left` and `to_left`: where the two pictures begin on screen. Both hang from the same height.
    pub fn new(from: Shape, from_left: i32, to: Shape, to_left: i32, now: f64) -> Self {
        let first = Frame::of(&from, from_left);
        Self::between((from, from_left, 1.0), first, to, to_left, now)
    }
    /// `from`: the old text, where it begins on screen and how solid it is. `first`: the box to set out
    /// from, on screen as well.
    fn between(from: (Shape, i32, f32), first: Frame, to: Shape, to_left: i32, now: f64) -> Self {
        let (from, from_left, old) = from;
        let left = from_left.min(to_left).min(first.left.floor() as i32);
        let right = (from_left + from.text.w as i32).max(to_left + to.text.w as i32).max((first.left + first.w).ceil() as i32);
        let h = from.text.h.max(to.text.h).max(first.h.ceil() as usize);
        let first = Frame { left: first.left - left as f32, ..first };
        let (from_x, to_x, w) = (from_left - left, to_left - left, (right - left) as usize);
        let mut m = Self { from_x, to_x, w, h, first, old, from, to, alike: false, start: now };
        m.compare();
        m
    }
    fn compare(&mut self) {
        let (mut ink, mut same) = (0, 0);
        for y in 0..self.h {
            for x in 0..self.w as i32 {
                let (o, n) = (pixel(&self.from, x - self.from_x, y), pixel(&self.to, x - self.to_x, y));
                ink += (o != 0 || n != 0) as u32;
                same += (o != 0 && o == n) as u32;
            }
        }
        self.alike = same * 2 > ink;
    }
    /// Where the area begins on screen, if the new picture begins at `to_left`.
    pub fn left(&self, to_left: i32) -> i32 {
        to_left - self.to_x
    }
    /// The new picture has changed on the way, but not its size: the box goes on toward that one.
    pub fn aim_at(&mut self, to: Shape) {
        if (to.text.w, to.text.h) == (self.to.text.w, self.to.text.h) {
            self.to = to;
            self.compare();
        }
    }
    /// The picture has another size again before the box has arrived: the box goes on from where it is
    /// at `now`, with the text that shows more of itself. `left`: where the area begins on screen.
    pub fn turned(self, left: i32, to: Shape, to_left: i32, now: f64) -> Self {
        let (f, old, new) = self.state(now);
        let first = Frame { left: f.left + left as f32, ..f };
        let text = if old >= new { (self.from, left + self.from_x, old) } else { (self.to, left + self.to_x, new) };
        Self::between(text, first, to, to_left, now)
    }
    pub fn is_over(&self, now: f64) -> bool {
        now - self.start >= MORPH
    }
    /// The box at `now`, and how solid the old text and the new one are.
    fn state(&self, now: f64) -> (Frame, f32, f32) {
        let p = (((now - self.start) / MORPH) as f32).clamp(0.0, 1.0);
        let (old, new) = if self.alike { (1.0 - p, p) } else { (1.0 - part(p, 0.0, 0.45), part(p, 0.55, 1.0)) };
        (self.first.toward(Frame::of(&self.to, self.to_x), ease_both(p)), old * self.old, new)
    }
    /// The area at `now`. Nothing once the change is over: then the new picture itself is due.
    pub fn at(&self, now: f64) -> Option<Canvas> {
        if self.is_over(now) {
            return None;
        }
        let (a, b, (f, old, new)) = (&self.from, &self.to, self.state(now));
        let mut cv = Canvas::new(self.w, self.h);
        for y in 0..(f.h.ceil() as usize).min(self.h) {
            for x in 0..self.w {
                let inside = in_box(x, y, f.left, f.w, f.h, f.radius);
                if inside == 0.0 {
                    continue;
                }
                let ink = |s: &Shape, x: i32, k: f32| pixel(s, x, y).to_le_bytes().map(|v| v as f32 * k);
                let (o, n) = (ink(a, x as i32 - self.from_x, old), ink(b, x as i32 - self.to_x, new));
                // the text over the box, and nothing of either outside of it
                let t: [f32; 4] = std::array::from_fn(|i| ((o[i] + n[i]) * inside).min(255.0));
                let alpha = t[3] + 255.0 * f.solid * inside * (1.0 - t[3] / 255.0);
                cv.px[y * self.w + x] = u32::from_le_bytes([t[0], t[1], t[2], alpha].map(|v| (v + 0.5) as u8));
            }
        }
        Some(cv)
    }
}

/// The pixel of a text. Nothing outside of it.
fn pixel(s: &Shape, x: i32, y: usize) -> u32 {
    if x < 0 || x as usize >= s.text.w || y >= s.text.h {
        return 0;
    }
    s.text.px[y * s.text.w + x as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Place, View};
    use crate::overlay::{Readings, Room, Scene, Unit};

    #[test]
    fn a_picture_gets_less_solid() {
        let px = [0xCC00_0000, 0xCC00_0000, 0xFF80_6040];
        let cv = Canvas { w: 3, h: 1, px: px.to_vec() };
        assert_eq!(cv.dimmed(1.0).px, px);
        assert_eq!(cv.dimmed(0.5).px, [0x6600_0000, 0x6600_0000, 0x7F40_3020]);
        assert_eq!(cv.dimmed(0.0).px, [0; 3]);
    }

    #[test]
    fn slides_into_sight_and_out_of_it() {
        let s = Slide::new(0.0, true, 0.0);
        assert_eq!(s.at(0.0), (0.0, false));
        let (half, _) = s.at(SLIDE / 2.0);
        assert!(half > 0.8 && half < 1.0, "most of the way comes early: {half}");
        assert_eq!(s.at(SLIDE), (1.0, true));
        let s = Slide::new(1.0, false, 0.0);
        let (half, _) = s.at(SLIDE / 2.0);
        assert!(half > 0.8 && half < 1.0, "it leaves slowly at first: {half}");
        assert_eq!(s.at(SLIDE), (0.0, true));
        // hidden again before it had arrived: back from where it was, in as much less time
        let back = Slide::new(0.25, false, 1.0);
        assert_eq!(back.at(1.0), (0.25, false));
        assert_eq!(back.at(1.0 + SLIDE / 4.0), (0.0, true));
        assert_eq!(Slide::new(1.0, true, 0.0).at(0.0), (1.0, true), "already there");
        assert_eq!((rise(0.0, 1.0), rise(0.5, 2.0), rise(1.0, 2.0)), (12, 12, 0));
    }

    fn scene(view: View, place: Place, fps: u32) -> Scene {
        let unit = Unit { temp: Some(56.0), load: Some(33.0), power: Some(67.0) };
        let r = Readings { cpu: unit, gpu: unit, fps: Some(fps), low01: Some(96), ..Default::default() };
        let mut room = Room::default();
        room.update(&r, 0.0);
        Scene::new(&Config { view, place, ..Config::default() }, &r, &room, 1.0)
    }
    /// The picture of `s` at `left` inside an area as large as `like`.
    fn placed(s: &Scene, left: usize, like: &Canvas) -> Canvas {
        let p = s.draw().canvas;
        let mut out = Canvas::new(like.w, like.h);
        for y in 0..p.h {
            out.px[y * like.w + left..y * like.w + left + p.w].copy_from_slice(&p.px[y * p.w..(y + 1) * p.w]);
        }
        out
    }
    /// The largest difference in any channel of any pixel.
    fn apart(a: &Canvas, b: &Canvas) -> u8 {
        assert_eq!((a.w, a.h), (b.w, b.h));
        let pairs = a.px.iter().zip(&b.px).flat_map(|(a, b)| a.to_le_bytes().into_iter().zip(b.to_le_bytes()));
        pairs.map(|(a, b)| a.abs_diff(b)).max().unwrap()
    }
    #[test]
    fn the_box_flows_from_the_line_into_the_card() {
        // at the right edge of the screen: both end at the same place
        let (line, card) = (scene(View::Minimal, Place::Right, 141), scene(View::Detailed, Place::Right, 141));
        let (a, b) = (line.shape(), card.shape());
        let (wide, narrow) = (a.text.w, b.text.w);
        assert!(wide > narrow && a.text.h < b.text.h);
        let m = Morph::new(a, 1000, b, 1000 + (wide - narrow) as i32, 0.0);
        assert_eq!(m.left(1000 + (wide - narrow) as i32), 1000);
        let first = m.at(0.0).unwrap();
        assert_eq!((first.w, first.h), (wide, card.draw().canvas.h), "room for both");
        assert!(apart(&first, &placed(&line, 0, &first)) <= 1, "begins as the line");
        let last = m.at(MORPH * 0.9999).unwrap();
        assert!(apart(&last, &placed(&card, wide - narrow, &last)) <= 2, "ends as the card");
        assert!(m.at(MORPH).is_none() && m.is_over(MORPH));
        // on the way the box is between the two: still wider than the card, already higher than the line
        let half = m.at(MORPH / 2.0).unwrap();
        let alpha = |x: usize, y: usize| half.px[y * half.w + x] >> 24;
        let (mid_x, line_h) = ((wide - narrow) / 2, line.draw().canvas.h);
        assert_eq!(alpha(mid_x - 10, 5), 0, "the left end of the line has gone");
        assert!(alpha(mid_x + 10, 5) > 0 && alpha(wide - 20, line_h + 10) > 0);
        assert_eq!(alpha(wide - 20, half.h - 5), 0, "not as high as the card yet");
        assert!(half.px.iter().all(|p| p.to_le_bytes()[..3] == [0; 3]), "no text half way: the old has left, the new is to come");
    }
    #[test]
    fn only_another_size_sets_the_box_going() {
        let (a, b, wide) =
            (scene(View::Minimal, Place::Left, 99), scene(View::Minimal, Place::Left, 98), scene(View::Minimal, Place::Left, 1000));
        let (pa, pb, pw) = (a.draw().canvas, b.draw().canvas, wide.draw().canvas);
        assert!(pa.px != pb.px && (pa.w, pa.h) == (pb.w, pb.h));
        assert!(Morph::next(None, (&pa, &a, 18), (&pb, &b, 18), 0.0).is_none(), "other digits in the same places are shown at once");
        // one digit more
        let m = Morph::next(None, (&pb, &b, 18), (&pw, &wide, 18), 1.0).unwrap();
        let first = m.at(1.0).unwrap();
        assert_eq!((first.w, first.h, m.left(18)), (pw.w, pw.h, 18));
        // at the right edge the area begins where the wider of the two does
        let at_right = Morph::next(None, (&pw, &wide, 500), (&pa, &a, 500 + (pw.w - pa.w) as i32), 0.0).unwrap();
        assert_eq!(at_right.left(500 + (pw.w - pa.w) as i32), 500);
        // new digits while the box is on its way: it goes on, toward them, and arrives when it was due
        let wider = scene(View::Minimal, Place::Left, 1001);
        let on = Morph::next(Some(m), (&pw, &wide, 18), (&wider.draw().canvas, &wider, 18), 1.0 + MORPH / 2.0).unwrap();
        assert!(on.at(1.0 + MORPH * 0.9).is_some() && on.at(1.0 + MORPH * 1.01).is_none());
        let last = on.at(1.0 + MORPH * 0.9999).unwrap();
        assert!(apart(&last, &placed(&wider, 0, &last)) <= 2, "it ends as the newest picture");
        // and once it has arrived, digits are shown at once again
        assert!(Morph::next(Some(on), (&pw, &wide, 18), (&wider.draw().canvas, &wider, 18), 9.0).is_none());
    }
    #[test]
    fn a_box_that_is_sent_elsewhere_goes_on_from_where_it_is() {
        let (line, card) = (scene(View::Minimal, Place::Right, 141), scene(View::Detailed, Place::Right, 141));
        let (wide, narrow) = (line.shape().text.w, card.shape().text.w);
        for part in [0.3, 0.5, 0.8] {
            // on the way into the card, and back into the line from there
            let m = Morph::new(line.shape(), 1000, card.shape(), 1000 + (wide - narrow) as i32, 0.0);
            let (t, area) = (MORPH * part, m.left(1000 + (wide - narrow) as i32));
            let seen = m.at(t).unwrap();
            let back = m.turned(area, line.shape(), 1000, t);
            let first = back.at(t).unwrap();
            assert_eq!((back.left(1000), first.w), (1000, wide), "the area of the line is wide enough for the box");
            assert!(first.h <= seen.h && first.h >= line.shape().text.h);
            let rows = |c: &Canvas, from: usize, to: usize| Canvas { w: c.w, h: to - from, px: c.px[from * c.w..to * c.w].to_vec() };
            assert!(apart(&first, &rows(&seen, 0, first.h)) <= 1, "nothing jumps at {part}");
            assert!(rows(&seen, first.h, seen.h).px.iter().all(|p| *p == 0), "and nothing is cut off");
            let last = back.at(t + MORPH * 0.9999).unwrap();
            assert!(apart(&last, &placed(&line, 0, &last)) <= 2, "it ends as the line");
        }
    }
    #[test]
    fn a_text_that_moves_aside_leaves_before_the_new_one_comes() {
        // at the right edge one digit more pushes everything before it to the left
        let (short, long) = (scene(View::Minimal, Place::Right, 99), scene(View::Minimal, Place::Right, 1000));
        let grown = (long.shape().text.w - short.shape().text.w) as i32;
        assert!(grown > 0);
        let m = Morph::new(short.shape(), 1000 + grown, long.shape(), 1000, 0.0);
        let (first, half) = (m.at(0.0).unwrap(), m.at(MORPH / 2.0).unwrap());
        assert!(apart(&first, &placed(&short, grown as usize, &first)) <= 1);
        assert!(half.px.iter().all(|p| p.to_le_bytes()[..3] == [0; 3]), "never both at once");
        assert!(half.px[(half.h / 2) * half.w + grown as usize / 2] >> 24 > 0, "the box is already on its way to the left");
    }
    #[test]
    fn a_wider_line_keeps_its_text_solid() {
        let (short, long) = (scene(View::Minimal, Place::Left, 99), scene(View::Minimal, Place::Left, 1000));
        let (a, b) = (short.shape(), long.shape());
        assert!(b.text.w > a.text.w && a.text.h == b.text.h);
        let m = Morph::new(a, 18, b, 18, 0.0);
        let (first, half) = (m.at(0.0).unwrap(), m.at(MORPH / 2.0).unwrap());
        // everything before the number of frames stands in the same place in both
        let same_part = |c: &Canvas| Canvas { w: 200, h: c.h, px: c.px.chunks(c.w).flat_map(|row| &row[..200]).copied().collect() };
        assert!(apart(&same_part(&first), &same_part(&half)) <= 1);
        let right_end = |c: &Canvas| (0..c.w).rev().find(|x| c.px[(c.h / 2) * c.w + x] >> 24 > 0).unwrap();
        assert!(right_end(&first) < right_end(&half) && right_end(&half) < half.w - 1, "the box grows to the right");
    }
}
