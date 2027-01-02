//! What never stops is drawn less often while the window's frames come late (#1825), in every style alike, and as often as its look
//! has it once they don't. When a frame is late is [`kit::Spare`]'s own, tested there.

use std::time::{Duration, Instant};

use super::asleep::Asleep;
use super::progress::in_style;
use super::{app_in, settle, torrent};
use crate::service::MemoryService;
use crate::style::AppStyle;
use crate::style::jose::JOSE;
use crate::style::reload::{DARK_HOUR, FULL_MOON};
use crate::style::thieves::THIEVES;
use crate::ui::Spare;

/// What the window's frames are told to, and how many have been.
struct Late(Spare, u64);

impl Late {
    /// A frame comes a tenth of a second late.
    fn next(&mut self) {
        let start = Instant::now();
        // The first is as good as they get.
        for late in [0, 100] {
            self.0.drawn(self.1, start, Some(start), Some(60.0));
            self.0.shown(self.1, Some(start + Duration::from_millis(late)));
            self.1 += 1;
        }
    }
}

#[test]
fn a_background_has_fewer_pictures_while_frames_come_late_and_builds_no_view() {
    let styles: [(&'static dyn AppStyle, f64); 4] = [(&THIEVES, 15.0), (&FULL_MOON, 20.0), (&DARK_HOUR, 15.0), (&JOSE, 30.0)];
    for (style, own) in styles {
        let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused(), true);
        in_style(&mut rt, style);
        settle(&mut rt);
        let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
        let mut late = Late(Spare::default(), 0);
        let locals = main.rt.state.screen.locals.clone();
        locals.follow_spare(late.0.clone());
        locals.hold_turning(false);
        main.handle();
        main.pass(0.5);
        let built = locals.views();
        let has = |main: &mut Asleep<_>, secs: f64, pictures: f64, when: &str| {
            let frames = main.pass(secs) as f64;
            assert!((frames - secs * pictures).abs() <= 2.0, "{}: {frames} pictures in {secs} s {when}", style.id());
        };
        has(&mut main, 4.0, own, "at its own rate");

        late.next();
        main.handle();
        main.pass(0.5);
        has(&mut main, 4.0, own, "soon after one late frame");

        for _ in 0..12 {
            late.next();
            main.handle();
            main.pass(0.25);
        }
        has(&mut main, 1.7, 2.5, "after they came late for long");
        main.pass(8.0);
        has(&mut main, 4.0, own, "long after");
        assert_eq!(locals.views(), built, "{}: no view is built for it", style.id());
    }
}
