//! The App icon's Customize sheet (#417), laid out as a theme's: a ☀ Light and a ☾ Dark
//! column, each drawn in its half's look. Its rows: the icon as each half draws it, then a swatch
//! per half for each of its color settings (Tile), which opens the color picker beside it. The
//! picker's buttons are Original (the icon's own colors) and Follow the look, off with why on
//! hover where that half's look isn't the icon's style's. With the same icon in both halves a row is
//! joined (one swatch for both) while its two colors agree, as a theme's editor's, with the
//! same Join or Split; with another icon in each half, every row is split and has none.

use rune::{El, col, el, row};

use super::{Restore, restore_defaults_button};
use crate::model::settings::customize::{
    self, Customize, can_follow, close_picker, escape_picker, follow, open_picker, original, pick, shown, shown_on, submit_hex,
};
use crate::model::settings::{SettingsWindow, Side};
use crate::style::icon::{IconSetting, StyleIcon, Tint, find};
use crate::style::oklab::Gamut;
use crate::style::theme::Appearance;
use crate::ui::{FIELD_HEIGHT, Fit, Ground, Halves, PopupParts, Ui};

/// How wide the sheet gets.
const WIDTH: f32 = 600.0;

/// How big each half's icon is drawn.
const PREVIEW: f32 = 64.0;

/// The sheet, while it's open, on `overlays`.
pub(super) fn sheet(s: &SettingsWindow, open: &Customize, ui: &Ui, window: Option<(f32, f32)>, overlays: &mut Vec<El>) {
    let Some(icon) = find(open.icon) else { return };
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
        let pictures = Appearance::BOTH.map(|half| Some(picture(s, icon, half, uis[index(half)])));
        let [l, d] = pictures;
        let mut lines = vec![
            (header, false),
            (ui.halves_row("customize-icon", "Icon", Halves::Split(l, d), uis, None, Vec::new(), Fit::Aligned), false),
        ];
        let joinable = customize::joinable(s);
        for setting in icon.settings {
            let key = setting.key;
            let joined = customize::joined(s, open, key);
            let cells = match joined {
                true => Halves::Joined(swatch(s, open, icon, setting, Side::Both, uis[0], &mut layer)),
                false => {
                    let [l, d] =
                        Appearance::BOTH.map(|half| Some(swatch(s, open, icon, setting, Side::Only(half), uis[index(half)], &mut layer)));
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
fn picture(s: &SettingsWindow, icon: &StyleIcon, half: Appearance, ui: &Ui) -> El {
    let tile = el().key(format!("customize-icon-{}-picture", half.key())).size(PREVIEW, PREVIEW).a11y_hidden();
    let tile = match s.app_icon.image_in(icon.id, half) {
        Some(image) => tile.pixels(image.pixels()),
        None => tile.radius(crate::ui::icon_radius(PREVIEW)).fill(ui.tokens().c.layer_02),
    };
    row().py(ui.spacing().s3).child(tile)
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
/// `ui`), and its picker into `layer` while it's open.
fn swatch(
    s: &SettingsWindow,
    open: &Customize,
    icon: &StyleIcon,
    setting: &'static IconSetting,
    side: Side,
    ui: &Ui,
    layer: &mut Vec<El>,
) -> El {
    let key = setting.key;
    let halves = side.appearances();
    let first = halves[0];
    let control = format!("customize-{key}-{}", side.key());
    let swatch_key = format!("{control}-swatch");
    let color = shown_on(s, icon.id, side, key).unwrap_or(crate::style::setting::Rgb::Srgb([0; 3]));
    let tints: Vec<Tint> = halves.iter().map(|&half| s.app_icon.tint(icon.id, half, key)).collect();
    let label = match side {
        Side::Both => setting.label.to_owned(),
        Side::Only(half) => format!("{} {}", half.label(), setting.label),
    };
    let swatch = ui.color_swatch(
        swatch_key.clone(),
        color.color(),
        tints.iter().all(|t| matches!(t, Tint::Color(_))),
        &label,
        help(s, icon.id, first, key),
        move |s: &mut SettingsWindow| open_picker(s, side, key),
    );
    let Some(picker) = open.picker.as_ref().filter(|p| p.half == side && p.key == key) else { return swatch };
    let parts = |ui: &Ui| {
        let field = ui
            .text_field(control.clone(), &picker.field, &format!("{label} hex"))
            .on_edit(customize::field)
            .on_submit(|s: &mut SettingsWindow, _| submit_hex(s))
            .height(FIELD_HEIGHT)
            .build();
        // One that can't follow holds the button off for the row.
        let unfollowing = halves.iter().copied().find(|&half| !can_follow(s, icon.id, half));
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
        // With the switch the buttons are too wide to leave the field room: they take a row of their own.
        let button_below = switch.is_some();
        PopupParts { field, switch, button: buttons, button_below, lines: Vec::new(), most: Vec::new() }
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
    swatch
}
