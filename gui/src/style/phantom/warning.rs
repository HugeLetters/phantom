//! Phantom's warning sign: its icon in its warning color.

use rune::{El, icon};

use kit::warning::WarningData;
use kit::{Icon, Tone, Ui};

pub fn sign(ui: &Ui, d: &WarningData) -> El {
    icon(ui.icon(Icon::Warning), d.size).color(ui.tone_color(Tone::Warning)).key(d.key.to_owned())
}
