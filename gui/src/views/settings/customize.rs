//! The App icon's Customize sheet (#417), laid out as a theme's: a ☀ Light and a ☾ Dark
//! column, each drawn in its half's look. Its rows: each half's icon, then a swatch
//! per half for each color setting its icon has (none for one the other icon alone has), which opens
//! the color picker beside it. The
//! picker's buttons are Original (the icon's own colors) and Follow the look, off with why on
//! hover where that half's style gives the icon no colors. With the same icon in both halves a row is
//! joined (one swatch for both) while its two colors agree, as a theme's editor's, with the
//! same Join or Split; with another icon in each half, every row is split and has none.

use rune::{El, col, row};

use super::{Restore, chip_colors, restore_defaults_button};
use crate::model::settings::customize::{
    self, Customize, can_follow, close_picker, escape_picker, follow, icon_with, open_picker, original, pick, shown, shown_on, submit_hex,
};
use crate::model::settings::{SettingsWindow, Side};
use crate::style::icon::{Row, Tint};
use crate::style::oklab::Gamut;
use crate::style::theme::Appearance;
use crate::ui::{Art, FIELD_HEIGHT, Fit, Ground, Halves, InAppearance, Pictured, PopupParts, Swatch, Ui};

/// How wide the sheet gets.
const WIDTH: f32 = 600.0;

/// How big each half's icon is drawn.
const PREVIEW: f32 = 64.0;

/// The sheet, while it's open, on `overlays`.
pub(super) fn sheet(s: &SettingsWindow, open: &Customize, ui: &Ui, window: Option<(f32, f32)>, overlays: &mut Vec<El>) {
    let Some([dark_icon, light_icon]) = s.app_icon.sides() else { return };
    let looks = s.looks();
    let [light, dark] = Appearance::BOTH.map(|a| looks.shown(a).clone());
    drop(looks);
    // Each half's look in this window, so its blocks keep their state and move on its clock, on the half's
    // own fill, whatever the sheet is.
    let [light_ui, dark_ui] = [&light, &dark].map(|look| look.ui.in_window(&s.locals).on(Ground::Panel).into_owned());
    let uis = [&light_ui, &dark_ui];
    let mut layer = Vec::new();
    let content = |ui: &Ui| {
        let header = ui.halves_header(uis[0].half_heading(false), uis[1].half_heading(true), uis);
        let pictures = [(&light_icon, Appearance::Light), (&dark_icon, Appearance::Dark)];
        let [l, d] = pictures.map(|(icon, half)| Some(picture(s, icon, half, uis[index(half)])));
        let mut lines = vec![
            (header, false),
            (ui.halves_row("customize-icon", "Icon", Halves::Split(l, d), uis, None, Vec::new(), Fit::Aligned), false),
        ];
        let joinable = customize::joinable(s);
        for setting in customize::rows(s) {
            let key = setting.key;
            let joined = customize::joined(s, open, key);
            let mut cell = |side, ui| swatch(s, open, setting, side, ui, &mut layer);
            let cells = match joined.then(|| cell(Side::Both, uis[0])).flatten() {
                Some(both) => Halves::Joined(both),
                None => {
                    let [l, d] = Appearance::BOTH.map(|half| cell(Side::Only(half), uis[index(half)]));
                    Halves::Split(l, d)
                }
            };
            let toggle = joinable.then(|| {
                uis[1].join_control(
                    &format!("customize-{key}"),
                    setting.label,
                    joined,
                    move |s: &mut SettingsWindow| customize::split(s, key),
                    move |s: &mut SettingsWindow| customize::join(s, key),
                )
            });
            lines.push((ui.halves_row(&format!("customize-{key}"), setting.label, cells, uis, toggle, Vec::new(), Fit::Aligned), false));
        }
        let body = col().w_full().child(ui.halves_card(lines, uis));
        let button = Restore {
            key: "customize-restore",
            apart: !joinable,
            open: open.menu,
            toggle: customize::toggle_menu,
            restore: customize::restore_defaults,
            close: customize::close_menu,
        };
        let restore = restore_defaults_button(button, |side| customize::restorable(s, side), ui, &mut layer);
        (body, Some(restore))
    };
    ui.over_sheet(
        "customize",
        "Edit App icon",
        WIDTH,
        window,
        content,
        customize::escape,
        Some(Box::new(customize::cancel)),
        customize::done,
        overlays,
    );
    overlays.extend(layer);
}

fn index(half: Appearance) -> usize {
    usize::from(half == Appearance::Dark)
}

/// The icon as `half` draws it.
fn picture(s: &SettingsWindow, id: &str, half: Appearance, ui: &Ui) -> El {
    let art = Art { image: s.app_icon.image_in(id, half), id, drawing: s.app_icon.drawing_in(id, half) };
    let key = format!("customize-icon-{}-picture", half.key());
    let (page, text, _) = chip_colors(ui.tokens());
    let of = InAppearance { dark: half == Appearance::Dark, face: (page, text) };
    row().py(ui.spacing().s3).child(ui.sized_picture(&key, Pictured::One(art, Some(of)), PREVIEW))
}

/// What the swatch of `setting` in `half` says on hover: its color and where it comes from.
fn help(s: &SettingsWindow, icon: &str, half: Appearance, key: &str) -> String {
    let hex = shown(s, icon, half, key).map(|c| c.text()).unwrap_or_default();
    match s.app_icon.tint(icon, half, key) {
        Tint::Original => "Original".to_owned(),
        Tint::Follow if can_follow(s, icon, half) => format!("{hex} · follows theme"),
        Tint::Follow => format!("Original · {}", not_followed(half)),
        Tint::Color(_) => format!("{hex} · set by hand"),
    }
}

/// Why `half` can't follow the look.
fn not_followed(half: Appearance) -> String {
    format!("Your {} theme\u{2019}s style has no colors for this icon", half.label())
}

/// The swatch of `setting` on `side` (both halves', while its row is joined, drawn in Light's look
/// `ui`), and its picker into `layer` while it's open; none where the half's icon has no such setting.
fn swatch(s: &SettingsWindow, open: &Customize, setting: Row, side: Side, ui: &Ui, layer: &mut Vec<El>) -> Option<El> {
    let key = setting.key;
    let icon = icon_with(s, side, key)?;
    let halves = side.appearances();
    let first = halves[0];
    let control = format!("customize-{key}-{}", side.key());
    let swatch_key = format!("{control}-swatch");
    let color = shown_on(s, icon, side, key)?;
    let tints: Vec<Tint> = halves.iter().map(|&half| s.app_icon.tint(icon, half, key)).collect();
    let label = match side {
        Side::Both => setting.label.to_owned(),
        Side::Only(half) => format!("{} {}", half.label(), setting.label),
    };
    let color = Swatch {
        color: color.color(),
        by_hand: tints.iter().all(|t| matches!(t, Tint::Color(_))),
        dark: side == Side::Only(Appearance::Dark),
    };
    let showing = open.picker.as_ref().is_some_and(|p| p.half == side && p.key == key);
    let swatch = ui.color_swatch(swatch_key.clone(), color, showing, &label, help(s, icon, first, key), move |s: &mut SettingsWindow| {
        open_picker(s, side, key)
    });
    let Some(picker) = open.picker.as_ref().filter(|p| p.half == side && p.key == key) else { return Some(swatch) };
    let parts = |ui: &Ui| {
        let field = ui
            .text_field(control.clone(), &picker.field, &format!("{label} hex"))
            .on_edit(customize::field)
            .on_submit(|s: &mut SettingsWindow, _| submit_hex(s))
            .height(FIELD_HEIGHT)
            .build();
        // One that can't follow holds the button off for the row.
        let unfollowing = halves.iter().copied().find(|&half| !can_follow(s, icon, half));
        let followable = unfollowing.is_none();
        let original_button = ui
            .button(format!("{control}-original"), "Original")
            .disabled(tints.iter().all(|&t| t == Tint::Original))
            .tab_stop()
            .on_press(original)
            .build();
        let follow_button = ui
            .button(format!("{control}-follow"), "Follow theme")
            .disabled(tints.iter().all(|&t| t == Tint::Follow) || !followable)
            .tab_stop()
            .on_press(follow)
            .build();
        // A button that's off takes no hover: the reason is on what holds it.
        let follow_button = match unfollowing {
            None => follow_button,
            Some(half) => row().key(format!("{control}-follow-why")).help(not_followed(half)).child(follow_button),
        };
        let buttons = row().gap(ui.spacing().s3).child(original_button).child(follow_button);
        // On a wide-color screen only: which space the hex is in.
        let switch = (picker.gamut == Gamut::P3).then(|| {
            ui.space_switch(&format!("{control}-space"), picker.space, move |s: &mut SettingsWindow, space| customize::set_space(s, space))
        });
        PopupParts { field, switch, button: buttons, lines: Vec::new(), most: Vec::new() }
    };
    ui.color_popup(
        &control,
        &swatch_key,
        picker.at,
        picker.gamut,
        parts,
        |s: &mut SettingsWindow, p| pick(s, p),
        close_picker,
        |s: &mut SettingsWindow| {
            escape_picker(s);
        },
        layer,
    );
    Some(swatch)
}
