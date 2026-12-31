//! Following reports that come now and then (a download's progress, once a second) with something that moves between them.

/// What a drawing shows between the reports of a value from 0 to 1: a spring after the last report carried on at the recent
/// speed, for one report's interval at most, never moving against the last report's direction.
#[derive(Default)]
pub struct Follow {
    /// The last four reports that said something new, each with when it came; the newest last.
    reports: Vec<(f64, f32)>,
    at: f32,
    speed: f32,
    stepped: f64,
}

/// The spring's stiffness, and the step it's taken in, in seconds; after [`CATCH_UP`] unpainted it's
/// simply there.
const OMEGA: f32 = 6.0;
const STEP: f64 = 1.0 / 120.0;
const CATCH_UP: f64 = 1.0;

impl Follow {
    /// `value`, reported by `now`, in seconds; the same again is no news.
    pub fn report(&mut self, value: f32, now: f64) {
        match self.reports.last() {
            None => (self.at, self.stepped) = (value, now),
            Some((_, last)) if *last == value => return,
            Some(_) => {}
        }
        self.reports.push((now, value));
        if self.reports.len() > 4 {
            self.reports.remove(0);
        }
    }

    /// Where it is at `now`.
    pub fn at(&mut self, now: f64) -> f32 {
        let Some(&(_, last)) = self.reports.last() else { return self.at };
        if now - self.stepped > CATCH_UP {
            (self.at, self.speed) = (last, 0.0);
            self.stepped = now;
        }
        while self.stepped + STEP <= now {
            self.stepped += STEP;
            let (target, dir) = self.target(self.stepped);
            let pull = OMEGA * OMEGA * (target - self.at) - 2.0 * OMEGA * self.speed;
            self.speed += pull * STEP as f32;
            if dir * self.speed < 0.0 {
                self.speed = 0.0;
            }
            self.at = (self.at + self.speed * STEP as f32).clamp(0.0, 1.0);
        }
        self.at
    }

    /// What the spring goes after at `now`, and which way the last report went.
    fn target(&self, now: f64) -> (f32, f32) {
        let n = self.reports.len();
        let (at, last) = self.reports[n - 1];
        if n < 2 {
            return (last, 0.0);
        }
        let dir = (last - self.reports[n - 2].1).signum();
        let mut speeds: Vec<f32> =
            self.reports.windows(2).map(|r| (r[1].1 - r[0].1) / ((r[1].0 - r[0].0) as f32).max(STEP as f32)).collect();
        speeds.sort_by(f32::total_cmp);
        let before = self.reports[n - 2].0;
        // Reports that turned round (a check started over) say nothing of the speed yet.
        let speed = speeds[speeds.len() / 2];
        let speed = if speed * dir > 0.0 { speed } else { 0.0 };
        let ahead = (now - at).clamp(0.0, at - before) as f32;
        ((last + speed * ahead).clamp(0.0, 1.0), dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between reports a second apart the bar moves on by itself, ahead of the last one by no more than
    /// a report, and never back; it lands where they stop.
    #[test]
    fn a_bar_glides_between_reports_and_never_moves_back() {
        let mut f = Follow::default();
        let mut last = 0.0;
        for frame in 0..600 {
            let now = f64::from(frame) / 60.0;
            if frame % 60 == 0 {
                f.report(0.1 * (now.min(5.0) as f32), now);
            }
            let at = f.at(now);
            assert!(at >= last - 1e-6, "back from {last} to {at} at {now} s");
            assert!(at - last < 0.01, "a jump from {last} to {at} at {now} s");
            last = at;
        }
        assert!((0.499..=0.61).contains(&last), "{last}");
        // A check that starts over: down, and never up.
        f.report(0.0, 10.0);
        for frame in 0..120 {
            let at = f.at(10.0 + f64::from(frame) / 60.0);
            assert!(at <= last + 1e-6);
            last = at;
        }
        assert!(last < 0.01, "{last}");
    }
}
