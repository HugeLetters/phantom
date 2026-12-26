//! A window of the app that's closed at launch: it isn't made until it first opens.
//!
//! Not made hidden instead. On the Mac, Rune asks for a redraw of a hidden window at each turn of the event loop once
//! its fonts change after it was laid out, which a hidden window never draws: a whole core, until it's shown
//! (#1491, anomalyco/rune#12008). On Wayland a hidden window is a toplevel without a buffer, which GNOME counts as an open one, a second dot
//! under the dock icon (#584).

use rune::{App, WindowOptions, WindowSpec};

/// `app` as a window of the app, closed until its handle opens it.
pub fn window<S: 'static>(key: &str, app: App<S>, min_size: (f32, f32)) -> WindowSpec<S> {
    let mut options = WindowOptions::default();
    options.min_size = Some(min_size);
    WindowSpec::from_app(key, app.windowless()).options(options)
}
