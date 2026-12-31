//! What sways: drawings that never rest, all on one beat, so that a window draws them together.

use rune::{El, Shape};

use kit::Ui;

/// Seconds from one picture to the next of what sways or drifts here, as the sky's: too slow to need more.
const PICTURE: f64 = 1.0 / 30.0;
/// Where the clock stands for what stands still.
pub const STILL: f64 = 0.55;

/// A canvas `draw` draws from the time, on the beat while it `sways`, and with whatever is on its way in the window
/// ([`Ui::moves`]). Where what never stops stands still, it's drawn at [`STILL`].
pub fn swaying(ui: &Ui, sways: impl Fn() -> bool + 'static, draw: impl Fn([f32; 2], f64, Shape) -> Shape + 'static) -> El {
    let still = ui.still();
    ui.canvas_on_beat(PICTURE, move || !still && sways(), move |size, t, shape| draw(size, if still { STILL } else { t }, shape))
}
