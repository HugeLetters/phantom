//! The Settings window (#257), in tabs, which sit in its title bar: General (the default
//! destination, keeping the Mac awake), Network (the listening port, UPnP and the speed limits)
//! and Appearance (the themes: a row for the current theme and one for each saved theme, whose
//! Edit… opens the one generic editor of a theme's styles and settings in a sheet; then the
//! App icon's row, whose Choose… opens a sheet of every icon and whose Edit… the settings of the one shown, each with ◐ ☀ ☾ chips). A tab shows at once: nothing on it
//! animates into place (#342).
//! Each setting's row is keyed by its name in the settings file, and is on exactly one tab
//! ([`crate::model::settings::tab_of`]); the service's are drawn from their declarations
//! ([`SERVICE`]).

use client::display;
use proto::{SettingName, Settings};
use rune::{Cx, El, Key, KeyEvent, Mods, Tx, col, el, row, text};
use rune_kit::Kit;

mod customize;

use super::{notices, paths};
use crate::changes::Target;
use crate::model::settings::themes;
use crate::model::settings::{
    AppIcon, Chip, Control, Editor, Row, SettingsSheet, SettingsWindow, Side, Switch, Tab, add_image, chip_in_use, choose_chip,
    choose_folder, choose_icons, choose_image, choose_pair, choose_style, clear_folder, close, close_icons, close_menu, escape,
    focus_icon_in_use, icon_full_name, icon_name, icon_tiles, pair_in_use, remove_image, reset as reset_setting, set_style, show_tab,
    submit, submit_color, tile_beside, toggle, toggle_menu,
};
use crate::model::settings::{Field, SERVICE, ServiceSetting};
use crate::model::settings::{Held, STYLE, StyleRow, StyleRows, focused_side, join_row, split_row, style_rows};
use crate::model::settings::{close_picker, escape_picker, follow_color, follow_label, open_picker, pick, set_space, toggle_section};
use crate::style::oklab::Gamut;
use crate::style::setting::{Kind, Resolved, Section, Setting, Show, Value};
use crate::style::theme::{Appearance, Looks, Theme};
use crate::ui::{
    Art, At as MenuAt, Cut, Entry, FIELD_HEIGHT, Ground, HalfChip, Halves, HalvesOn, Icon, InAppearance, ListRowParts, PageRoom, Pictured,
    PopupParts, Role, Swatch, Tone, Ui,
};

/// Where the tests look for them; they're the model's ([`crate::model::settings::SERVICE`]).
#[cfg(test)]
pub use crate::model::settings::{SETTINGS, tab_of};

/// Every field in the sheet: its key, how wide it is, and its tab, from each service setting's
/// [`Field`]. A field takes its width from here ([`width_of`]); the layout check finds every field
/// the sheet draws and fails on one not listed here, so none goes unchecked.
pub const FIELDS: [(&str, f32, Tab); fields()] = {
    let mut out = [("", 0.0, Tab::General); fields()];
    let (mut i, mut n) = (0, 0);
    while i < SERVICE.len() {
        if let Control::Field(field) = &SERVICE[i].control {
            out[n] = (field.key, field.width, SERVICE[i].tab);
            n += 1;
        }
        i += 1;
    }
    out
};

/// How many service settings have a text field.
const fn fields() -> usize {
    let (mut i, mut n) = (0, 0);
    while i < SERVICE.len() {
        if let Control::Field(_) = &SERVICE[i].control {
            n += 1;
        }
        i += 1;
    }
    n
}

/// How wide the field keyed `key` is.
fn width_of(key: &str) -> f32 {
    FIELDS.iter().find(|(k, ..)| *k == key).map(|(_, width, _)| *width).expect("every field is in FIELDS")
}

/// The window, in the look of the system's Appearance; empty while it's closed.
pub fn view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let appearance = Appearance::of(cx.system_dark());
    crate::platform::dock_icon::appearance(cx.system_dark());
    let look = s.looks().shown(appearance).clone();
    s.locals.begin();
    let ui = &look.ui.in_window(&s.locals);
    cx.help_look(ui.help_look());
    ui.motion(cx);
    let zoom = s.zoomed.factor(&s.zoom, cx.window_size(), cx.env().scale, crate::model::zoom::SETTINGS_MIN);
    cx.zoom(zoom);
    ui.in_room(cx.window_size());
    cx.set_titlebar(crate::ui::titlebar(crate::ui::HEADER, zoom));
    // Only a look that cuts the page off round its tabs asks where they are.
    let tabs = ui.cuts_page().then(|| cx.layout("settings-tabs")).flatten();
    let room = PageRoom { window: cx.window_size().into(), tabs };
    let Some(sheet) = &s.sheet else {
        return ui.root(ui.window_page("settings", "Settings", el(), None, room, |_: &mut SettingsWindow| {}), Vec::new());
    };
    // Read, it's keyed anew, a new modal to Rune, which then focuses the control asked for
    // (`first_focus`): before, the rows that hold it aren't there.
    let key = if sheet.service.is_some() || sheet.refused(Row::All).is_some() { "settings" } else { "settings-reading" };
    let labels = Tab::ALL.map(Tab::label);
    let selected = Tab::ALL.iter().position(|t| *t == sheet.tab).unwrap_or(0);
    let tabs = ui
        .segments("settings-tabs", "Settings", &labels, selected)
        .tabs()
        .keys((0..labels.len()).map(|i| format!("settings-tabs-{i}")))
        .on_pick(|s: &mut SettingsWindow, i| show_tab(s, Tab::ALL[i]));
    // Rune dismisses a modal on Escape before the app sees the key, so the revert is tried here.
    // How wide the default folder's line is, as laid out last: its path, or why it can't be reached, is cut to it.
    let line = |key: &str| cx.layout_with(&format!("{key}-line"), floor_width).map(|w| w as f32);
    let folder_room = line(FOLDER_PATH).or_else(|| line(FOLDER_PROBLEM));
    let body = settings(s, sheet, ui, appearance, folder_room);
    let mut page = ui.window_page(key, "Settings", tabs, Some(body), room, |s: &mut SettingsWindow| {
        if !escape(s) {
            close(s)
        }
    });
    // What the theme's editor has room for: its halves' width, or each column's row's.
    // Stacking a row doesn't change them, so a row's layout never feeds back into it.
    let room = Room {
        half: cx.layout_with(&format!("{EDIT}-theme-left"), floor_width).map(|w| w as f32),
        columns: Appearance::BOTH
            .map(|a| cx.layout_with(&format!("{EDIT}-theme-{}-row", Side::Only(a).key()), floor_width).map(|w| w as f32)),
    };
    // The App icon's list is two columns, or one where two don't fit: whether its first two pairs
    // share a line, as last laid out.
    let columns = match (cx.layout("icon-pair-0"), cx.layout("icon-pair-1")) {
        (Some(first), Some(second)) if second[1] > first[1] => 1,
        _ => 2,
    };
    let window = cx.layout(&format!("{key}-sheet")).map(|at| (at[2], at[3]));
    let mut overlays = Vec::new();
    // Under Save as…'s name field while the name is refused, as under Rename's: only while the field has the
    // focus, as Rename's closes without it, so the focus never goes on under it. Before the sheets, whose scrim
    // covers it.
    let asked = sheet.save_as.as_ref().filter(|a| a.replace.is_none() && a.name.focused && sheet.tab == Tab::Appearance);
    if let Some(why) = asked.and_then(|_| sheet.refused(Row::ThemeName)) {
        ui.tooltip_under("save-as-note", "save-as-field", why, &mut overlays);
        // It covers the first saved theme's chips and takes no pointer itself: it goes as the pointer comes to them.
        if let Some([x, y, w, h]) = cx.window_layout("save-as-note-content") {
            page = page.on_pointer_move(move |s: &mut SettingsWindow, at| {
                // A look may tilt it past its box; over it is the field's line, where it stays to be read.
                const PAST: f32 = 8.0;
                if (x - PAST..x + w + PAST).contains(&at.x) && (y..y + h + PAST).contains(&at.y) {
                    themes::seen_refused(s);
                }
            });
        }
    }
    edit_sheet(s, sheet, ui, room, window, &mut overlays);
    icon_sheet(&s.app_icon, sheet, ui, appearance, chip_faces(&s.looks()), columns, window, &mut overlays);
    if let Some(open) = sheet.customize() {
        customize::sheet(s, open, ui, window, &mut overlays);
    }
    // Last, over the sheets: the command palette (#434), the main window's panel.
    super::palette::overlay(s, ui, window, &mut overlays);
    let root = ui.root(page, overlays);
    // Off macOS the size it's left at is kept (`model::settings::size`); AppKit keeps the Mac's.
    if crate::platform::KEEPS_SETTINGS_FRAME {
        return root;
    }
    root.on_layout_tx(|s: &mut SettingsWindow, [_, _, width, height], tx| {
        if s.size.resized((width, height), tx.clock()) {
            tx.wake_after(std::time::Duration::from_secs_f64(crate::model::settings::size::SETTLE));
        }
        tx.live_only();
    })
}

/// How wide the theme's editor is, as laid out last: its halves ([`Ui::halves_row`]) while
/// one style is in both, else each column's [`Ui::setting_row`] (Light's, then Dark's). `None`
/// before the first layout.
#[derive(Clone, Copy, Default)]
struct Room {
    half: Option<f32>,
    columns: [Option<f32>; 2],
}

/// A laid-out rect's width, in whole points down.
fn floor_width(rect: [f32; 4]) -> i32 {
    rect[2].floor() as i32
}

fn settings(s: &SettingsWindow, sheet: &SettingsSheet, ui: &Ui, appearance: Appearance, folder_room: Option<f32>) -> El {
    let page = match (sheet.tab, &sheet.service) {
        (Tab::Appearance, _) => col()
            .w_full()
            .gap(ui.spacing().s6)
            .child(section(ui, display::settings::setting_label(themes::SETTING), themes(s, sheet, ui, appearance)))
            .child(ui.card("app-icon-card", |ui| [app_icon(&s.app_icon, sheet, ui, chip_faces(&s.looks()))]))
            .child(ui.card("zoom-card", |ui| [zoom_row(s, ui)])),
        (Tab::Network, Some(settings)) => {
            let rows = ui.card("service-card", |ui| service_rows(Tab::Network, settings, s, sheet, ui, folder_room));
            match s.reach {
                // Why, above the settings that mend it.
                Some(cause) => col()
                    .w_full()
                    .gap(ui.spacing().s6)
                    .child(ui.card("hard-to-reach", |ui| [reach_card(ui, cause, settings.listening_on)]))
                    .child(rows),
                None => rows,
            }
        }
        (tab, Some(settings)) => ui.card("service-card", |ui| service_rows(tab, settings, s, sheet, ui, folder_room)),
        (_, None) => match sheet.refused(Row::All) {
            // A card of one row, as why peers can't connect is.
            Some(why) => ui.card("settings-unread", |ui| {
                let note = ui.setting_note("settings", why.to_owned(), Tone::Error);
                [col().w_full().px(ui.spacing().s4).py(ui.spacing().s2).min_h(ui.spacing().setting_row).justify_center().child(note)]
            }),
            None => ui.text(Role::Detail, "Reading the settings…").build().key("settings-reading"),
        },
    };
    // A tab lands at once: its rows and their dividers don't spring from where the last tab's
    // were, and, keyed by its tab, nothing of the last tab's is reused, so no color eases from
    // what it was there either (#342).
    let page = col().key(format!("tab-page-{}", sheet.tab.label())).w_full().instant_changes().child(page);
    page.transition(rune::Transition::none())
}

/// Why peers on the internet likely can't connect, and what to do (#9): the status bar's word says
/// only that they can't, with the cause on its hover. A button where Phantom can open where it's
/// done: System Settings, for the one the Mac decides. The others are done on this page.
fn reach_card(ui: &Ui, cause: proto::HardToReach, port: std::num::NonZeroU16) -> El {
    use crate::notice::{Line, Listing};
    use client::display::reach as r;
    let listing = Listing {
        groups: vec![
            vec![Line::Name(r::meaning().into()), Line::Muted(r::cause(cause).into())],
            vec![Line::Name(r::fix(cause, port).into())],
        ],
    };
    let room = ui.notice_room(480.0);
    let text = col()
        .gap(ui.spacing().s2)
        .grow(1.0)
        .min_w(0.0)
        .child(notices::title(ui, &r::hard_to_reach().into(), room).key("reach-line"))
        .child(notices::listing(ui, &listing, room));
    let button = (cause == proto::HardToReach::LocalNetwork).then(|| {
        let open = ui.button("reach-action", r::open_system_settings()).small().primary().on_press(|s: &mut SettingsWindow| {
            s.main.post(|s, _| s.desktop.open_privacy_settings());
        });
        row().key("reach-actions").w_full().justify_end().child(open.build())
    });
    let body = row().gap(ui.spacing().s4).items_start().w_full().child(ui.notice_mark(Icon::Warning, Tone::Warning).mt(2.0)).child(text);
    // As a setting's row is padded, so the mark doesn't touch the card's edge.
    col().key("reach-card").w_full().px(ui.spacing().s4).py(ui.spacing().s4).gap(ui.spacing().s5).child(body).children(button)
}

/// Zoom (#1018): the one zoom of every window, with the same steps ⌘+, ⌘− and ⌘0 take.
fn zoom_row(s: &SettingsWindow, ui: &Ui) -> El {
    use crate::model::zoom::Step;
    let zoom = s.zoom.borrow().get();
    let press = |step: Step| {
        move |s: &mut SettingsWindow| {
            if s.zoom.borrow_mut().step(step) {
                s.main.post(|_, _| {});
            }
        }
    };
    let controls = row()
        .gap(ui.spacing().s3)
        .center_y()
        .child(ui.button("zoom-out", "−").icon(Icon::Minus).disabled(zoom.zoomed_out().is_none()).on_press(press(Step::Out)).build())
        .child(ui.text(Role::Value, &format!("{}%", zoom.percent())).quiet().build().key("zoom-value"))
        .child(ui.button("zoom-in", "+").icon(Icon::Plus).disabled(zoom.zoomed_in().is_none()).on_press(press(Step::In)).build())
        .child(
            ui.button("zoom-actual", display::app::actual_size())
                .disabled(zoom == crate::model::zoom::Zoom::ACTUAL)
                .on_press(press(Step::Actual))
                .build(),
        );
    ui.setting_row("zoom", display::settings::setting_label(crate::model::zoom::SETTING), controls, Vec::new())
}

fn service_rows(tab: Tab, settings: &Settings, s: &SettingsWindow, sheet: &SettingsSheet, ui: &Ui, folder_room: Option<f32>) -> Vec<El> {
    SERVICE
        .iter()
        .filter(|setting| setting.tab == tab)
        .map(|setting| match &setting.control {
            Control::Folder => default_destination(settings, s.default_unavailable.as_ref(), sheet, ui, folder_room),
            Control::Switch(which) => switch(setting, *which, sheet, ui),
            Control::Field(field) => text_field(setting, field, settings, sheet, ui),
        })
        .collect()
}

/// What the value means, under `row`; or, while it's refused, only why.
fn notes(sheet: &SettingsSheet, row: Row, meaning: Option<String>) -> Vec<(String, Tone)> {
    match sheet.refused(row) {
        Some(why) => vec![(why.to_owned(), Tone::Error)],
        None => meaning.map(|m| (m, Tone::Normal)).into_iter().collect(),
    }
}

/// The key of the default folder's path (its line is `{FOLDER_PATH}-line`).
const FOLDER_PATH: &str = "default_destination-path";
/// The key of what takes its place while the folder can't be reached.
const FOLDER_PROBLEM: &str = "default_destination-problem";

/// The default folder, under its label: its path ([`path`](super::paths::path), with the folder icon: it's the value
/// being set), or "None" with no folder, or, while its folder can't be reached, why in the path's
/// place, worded as the torrent rows word it (#209): the row is as tall either way. `room`: how
/// wide that line is, as laid out last.
fn default_destination(
    settings: &Settings,
    unavailable: Option<&proto::Unavailable>,
    sheet: &SettingsSheet,
    ui: &Ui,
    room: Option<f32>,
) -> El {
    let key = "default_destination";
    let controls = row()
        .gap(ui.spacing().s3)
        .child(ui.button("choose-folder", "Choose…").first_focus(first(sheet, key)).on_press_tx(choose_folder).build())
        .child(ui.button("clear-folder", "Clear").disabled(settings.default_destination.is_none()).on_press(clear_folder).build());
    let line = match (&settings.default_destination, unavailable) {
        (None, _) => paths::path_none(ui, &format!("{key}-none"), "None"),
        (Some(folder), Some(why)) => paths::path_unreachable(ui, FOLDER_PROBLEM, &display::unavailable(why), folder, room),
        (Some(folder), None) => paths::path(ui, FOLDER_PATH, folder, room, true),
    };
    let mut lines = vec![line];
    lines.extend(
        notes(sheet, Row::Service(SettingName::DefaultDestination), None).into_iter().map(|(note, tone)| ui.setting_note(key, note, tone)),
    );
    ui.setting_row_under(key, display::settings::setting_label(key), controls, lines, crate::ui::Fit::Aligned)
}

/// Escape in a text setting's field being edited puts the stored value back, before the sheet's own
/// Escape (which closes it) is tried.
fn escape_key(s: &mut SettingsWindow, ev: &rune::KeyEvent, _: &mut rune::Tx) -> bool {
    ev.key == rune::Key::Escape && escape(s)
}

/// A text setting's field (the port, a speed or seeding limit): what's set, or empty for none (its
/// placeholder); Return or leaving it sends it. With a [`Reset`], the field and its button.
fn text_field(setting: &ServiceSetting, field: &Field, settings: &Settings, sheet: &SettingsSheet, ui: &Ui) -> El {
    let name = setting.name;
    let mut input = ui
        .text_field(field.key, sheet.text(name).expect("a field's setting has its text"), setting.label())
        .refused(sheet.refused(Row::Service(name)).is_some())
        .on_edit(move |s: &mut SettingsWindow| s.sheet.as_mut().expect("the sheet is open").text_mut(name).expect("its text"))
        .on_submit(move |s: &mut SettingsWindow, _| submit(s, Row::Service(name)))
        .on_key(escape_key)
        .width(width_of(field.key));
    if let Some(placeholder) = field.placeholder {
        input = input.placeholder(placeholder);
    }
    let input = input.build();
    let controls = match field.reset {
        Some(reset) => {
            let mut controls = row().gap(ui.spacing().s3).center_y().child(input);
            if (reset.shown)(settings) {
                controls = controls.child(ui.button(reset.key, reset.label).on_press(move |s| reset_setting(s, reset)).build());
            }
            controls
        }
        None => input,
    };
    let refused = sheet.refused(Row::Service(name)).is_some();
    // A pinned port another app has: a few words, the whole sentence on hover.
    let taken = (name == SettingName::ListenPort && !refused)
        .then(|| display::listen_port_in_use(settings.listen_port, settings.listening_on))
        .flatten();
    let Some(short) = taken else {
        return ui.setting_row(setting.key, setting.label(), controls, notes(sheet, Row::Service(name), Some((field.meaning)(settings))));
    };
    let note = ui.setting_note_short(setting.key, short, Tone::Warning, (field.meaning)(settings));
    ui.setting_row_under(setting.key, setting.label(), controls, vec![note], crate::ui::Fit::Aligned)
}

/// A setting that's on or off, and what it does.
fn switch(setting: &ServiceSetting, which: Switch, sheet: &SettingsSheet, ui: &Ui) -> El {
    let (name, label) = (setting.key, setting.label());
    let on = sheet.switch(which).unwrap_or_default();
    let control = ui.switch(which.key(), label, on, first(sheet, name), move |s: &mut SettingsWindow| toggle(s, which));
    ui.setting_row(name, label, control, notes(sheet, Row::Service(setting.name), display::settings::setting_note(name).map(str::to_owned)))
}

/// A section of a tab: `title` over `content`.
fn section(ui: &Ui, title: &str, content: El) -> El {
    col().w_full().gap(ui.spacing().s4).child(ui.text(Role::Heading, title).cut(Cut::End).build()).child(content)
}

/// The editor of a theme's style settings, in two columns, ☀ Light and ☾ Dark
/// ([`StyleRows`]), always named, each drawn in its half's look (`looks`, Light's then Dark's), as
/// if the system were set to that Appearance. With one style in both halves, shared rows: its
/// Style, a dropdown of every style, then one for each of its settings; joined, one control across
/// both columns (one value, or style, for both), drawn half in each look; split, one in each; its
/// Split or Join splits or joins it. With a different style in each half, two lists side by side
/// that share no rows, each its half's Style dropdown then its own style's settings; choosing the
/// same style in both brings the shared rows back. `first`: its first control takes the focus
/// as it opens; `focus`, the control of a setting an undo shows. A Style dropdown's list, open,
/// goes into `layer`.
#[allow(clippy::too_many_arguments)]
fn editor(
    theme: &Theme,
    editor: &Editor,
    sheet: &SettingsSheet,
    ui: &Ui,
    halves: [Half; 2],
    room: Room,
    first: bool,
    focus: Option<(&str, Side)>,
    layer: &mut Vec<El>,
) -> El {
    let looks = halves.map(|h| h.ui);
    let rows = style_rows(theme, halves.map(|h| h.resolved), editor);
    // Whether the control of `key` on `side`, of those on `sides`, takes the focus an undo gives.
    let wants = |key: &str, side: Side, sides: &[Side]| focus.is_some_and(|(k, s)| k == key && focused_side(sides, s) == Some(side));
    let style_sides: &[Side] = match rows {
        StyleRows::Same { style_joined: true, .. } => &[Side::Both],
        _ => &[Side::Only(Appearance::Light), Side::Only(Appearance::Dark)],
    };
    let styles = crate::style::styles();
    let names: Vec<&str> = styles.iter().map(|t| t.name()).collect();
    // A Style dropdown of `side`, in the look `ui`.
    let dropdown = |side: Side, ui: &Ui, max: Option<f32>, layer: &mut Vec<El>| {
        let style = theme.get(side.appearances()[0]).style;
        let current = styles.iter().position(|t| t.id() == style.id()).unwrap_or(0);
        ui.dropdown(
            format!("{EDIT}-theme-{}", side.key()),
            "Style",
            &names,
            current,
            editor.menu == Some((STYLE, side)),
            (first && side != Side::Only(Appearance::Dark)) || wants(STYLE, side, style_sides),
            move |s: &mut SettingsWindow| toggle_menu(s, STYLE, side),
            close_menu,
            move |s: &mut SettingsWindow, i| choose_style(s, side, crate::style::styles()[i].id()),
            max,
            false,
            layer,
        )
    };
    let style_joined = matches!(rows, StyleRows::Same { style_joined: true, .. });
    let page = col().w_full().gap(ui.spacing().s2);
    match rows {
        StyleRows::Same { rows, .. } => {
            // Laid out by the name it shows, not the longest in its list: with a short one it stays in
            // its column, under its heading (#1487). Both halves have the one style here.
            let needs = looks.map(|l| l.dropdown_width(&[theme.light.style.name()]));
            let join = looks[1].spacing().join_cell;
            let on = HalvesOn::new(looks, style_joined);
            let fit = ui.halves_fit(room.half, "Style", needs, join, true, on);
            let max = |right| ui.halves_room(room.half, "Style", fit, join, right, on);
            let style = match style_joined {
                true => Halves::Joined(dropdown(Side::Both, looks[0], max(false), layer)),
                false => Halves::Split(
                    Some(dropdown(Side::Only(Appearance::Light), looks[0], max(false), layer)),
                    Some(dropdown(Side::Only(Appearance::Dark), looks[1], max(true), layer)),
                ),
            };
            let toggle = join_control(looks[1], STYLE, "Style", style_joined);
            let style = ui.halves_row(&format!("{EDIT}-theme"), "Style", style, looks, Some(toggle), Vec::new(), fit);
            let header = ui.halves_header(looks[0].half_heading(false), looks[1].half_heading(true), looks);
            let mut lines = vec![(header, false), (style, false)];
            let of = theme.light.style.settings();
            let mut at = At::default();
            for row in &rows {
                let (heads, shown) = headings(
                    row.setting,
                    &mut at,
                    editor,
                    |section, open| {
                        let key = section.key;
                        ui.section_header(&format!("{EDIT}-{key}"), section.title, open, looks, move |s: &mut SettingsWindow| {
                            toggle_section(s, key)
                        })
                    },
                    |group| ui.group_header(&format!("{EDIT}-group-{}", group.to_lowercase()), group, looks),
                );
                lines.extend(heads.into_iter().map(|h| (h, true)));
                if !shown {
                    continue;
                }
                let sides: &[Side] =
                    if row.joined { &[Side::Both] } else { &[Side::Only(Appearance::Light), Side::Only(Appearance::Dark)] };
                let focus = |side| wants(row.setting.key, side, sides);
                lines.push((same_row(row, editor, sheet, ui, halves, room.half, of, layer, focus), false));
            }
            page.child(ui.halves_card(lines, looks))
        }
        StyleRows::Apart { light, dark } => {
            let mut column = |side: Side, held: &[Held]| {
                let index = usize::from(side == Side::Only(Appearance::Dark));
                let (half, width) = (halves[index], room.columns[index]);
                let ui = half.ui;
                let of = theme.get(side.appearances()[0]).style.settings();
                let heading = ui.half_heading(side == Side::Only(Appearance::Dark));
                let fit = ui.setting_fit(width, "Style", 0.0, true);
                let max = ui.setting_room(width, "Style");
                let style = ui.setting_row_in(
                    &format!("{EDIT}-theme-{}-row", side.key()),
                    "Style",
                    dropdown(side, ui, max, layer),
                    Vec::new(),
                    fit,
                );
                let mut lines = vec![(heading, false), (style, false)];
                let mut at = At::default();
                for (setting, value) in held {
                    let (heads, shown) = headings(
                        setting,
                        &mut at,
                        editor,
                        |section, open| {
                            let key = section.key;
                            ui.section_title(&format!("{EDIT}-{key}-{}", side.key()), section.title, open, move |s: &mut SettingsWindow| {
                                toggle_section(s, key)
                            })
                            .px(ui.spacing().s2)
                        },
                        |group| {
                            let k = ui.tokens();
                            text(group.to_owned())
                                .key(format!("{EDIT}-group-{}-{}", group.to_lowercase(), side.key()))
                                .font(k.ty.text_small_medium)
                                .color(k.c.text_muted)
                                .wrap()
                                .px(ui.spacing().s2)
                                .pt(ui.spacing().s4)
                                .pb(ui.spacing().s2)
                        },
                    );
                    lines.extend(heads.into_iter().map(|h| (h, true)));
                    if shown {
                        let segments = segments_fit(setting, ui, ui.stacked_room(width));
                        let fit = ui.setting_fit(width, setting.label, control_width(setting, ui, segments), shrinks(setting, segments));
                        let focus = wants(setting.key, side, &[side]);
                        let max = ui.setting_room(width, setting.label);
                        let control = style_control(setting, side, *value, editor, half, of, segments, max, focus, layer);
                        let notes =
                            sheet.refused(Row::Color(side, setting.key)).map(|why| (why.to_owned(), Tone::Error)).into_iter().collect();
                        let key = format!("{EDIT}-{}-{}-row", setting.key, side.key());
                        let row = ui.setting_row_in(&key, setting.label, control, notes, fit);
                        lines.push((row, false));
                    }
                }
                ui.card_with_headers(&format!("{EDIT}-card-{}", side.key()), lines).min_w(0.0).grid_cell(index)
            };
            let light = column(Side::Only(Appearance::Light), &light);
            let dark = column(Side::Only(Appearance::Dark), &dark);
            // Equal columns: a row stacking doesn't widen or narrow its column.
            page.child(row().key("halves-columns").w_full().gap(ui.spacing().s4).items_start().equal_columns(2).child(light).child(dark))
        }
    }
}

/// One half of the editor: its look, and what its style works its settings out to be.
#[derive(Clone, Copy)]
struct Half<'a> {
    ui: &'a Ui,
    resolved: &'a Resolved,
}

/// Where the editor's rows are: the section of the last row drawn, and its group.
#[derive(Default)]
struct At {
    section: Option<&'static str>,
    group: Option<&'static str>,
}

/// The headers to draw before `setting`'s row, `at` where the last one left off: its section's,
/// when it starts one (`section`, told whether it's open when it folds), and its group's
/// (`group`); and whether its row shows, which it doesn't in a section that's folded.
fn headings(
    setting: &'static Setting,
    at: &mut At,
    editor: &Editor,
    section: impl Fn(&'static Section, Option<bool>) -> El,
    group: impl Fn(&'static str) -> El,
) -> (Vec<El>, bool) {
    let mut heads = Vec::new();
    if setting.section.map(|s| s.key) != at.section {
        at.section = setting.section.map(|s| s.key);
        at.group = None;
        if let Some(s) = setting.section {
            heads.push(section(s, s.folds.then(|| editor.open.contains(s.key))));
        }
    }
    if setting.section.is_some_and(|s| s.folds && !editor.open.contains(s.key)) {
        return (heads, false);
    }
    if setting.group != at.group {
        at.group = setting.group;
        heads.extend(setting.group.map(group));
    }
    (heads, true)
}

/// A row's Join or Split, keyed `edit-<key>-split` while it's joined and `edit-<key>-join` while
/// it's split.
fn join_control(ui: &Ui, key: &'static str, label: &str, joined: bool) -> El {
    ui.join_control(
        &format!("{EDIT}-{key}"),
        label,
        joined,
        move |s: &mut SettingsWindow| split_row(s, key),
        move |s: &mut SettingsWindow| join_row(s, key),
    )
}

/// A setting's row, one style in both halves: one control across both columns, drawn in both
/// looks, or one in each, in its half's; its Split or Join; and why a color typed there was
/// refused. `of` is the style's settings.
#[allow(clippy::too_many_arguments)]
fn same_row(
    row: &StyleRow,
    editor: &Editor,
    sheet: &SettingsSheet,
    ui: &Ui,
    halves: [Half; 2],
    half: Option<f32>,
    of: &'static [Setting],
    layer: &mut Vec<El>,
    focus: impl Fn(Side) -> bool,
) -> El {
    let looks = halves.map(|h| h.ui);
    let (setting, key) = (row.setting, row.setting.key);
    let (light, dark) = (Side::Only(Appearance::Light), Side::Only(Appearance::Dark));
    // Segments only where they fit whole on a line of their own, in both halves alike.
    let segments = looks.iter().all(|l| segments_fit(setting, l, ui.stacked_room(half)));
    let needs = looks.map(|l| control_width(setting, l, segments));
    let join = looks[1].spacing().join_cell;
    let on = HalvesOn::new(looks, row.joined);
    let fit = ui.halves_fit(half, setting.label, needs, join, shrinks(setting, segments), on);
    let max = |right| ui.halves_room(half, setting.label, fit, join, right, on);
    let (cells, sides) = match row.joined {
        true => {
            let both = style_control(setting, Side::Both, row.light, editor, halves[0], of, segments, max(false), focus(Side::Both), layer);
            (Halves::Joined(both), vec![Side::Both])
        }
        false => {
            let cells = Halves::Split(
                Some(style_control(setting, light, row.light, editor, halves[0], of, segments, max(false), focus(light), layer)),
                Some(style_control(setting, dark, row.dark, editor, halves[1], of, segments, max(true), focus(dark), layer)),
            );
            (cells, vec![light, dark])
        }
    };
    let notes = sides
        .iter()
        .filter_map(|&side| {
            let why = sheet.refused(Row::Color(side, key))?;
            Some((if row.joined { why.to_owned() } else { format!("{}: {why}", side_label(side)) }, Tone::Error))
        })
        .collect();
    ui.halves_row(
        &format!("{EDIT}-{key}"),
        setting.label,
        cells,
        looks,
        Some(join_control(looks[1], key, setting.label, row.joined)),
        notes,
        fit,
    )
}

/// Whether `setting`, a choice shown as segments, shows them in `ui`: only where every label fits
/// whole in `room` (unknown, `None`: it does); else it's a dropdown. Any other setting: no matter.
pub(crate) fn segments_fit(setting: &Setting, ui: &Ui, room: Option<f32>) -> bool {
    match &setting.kind {
        Kind::Choice { choices, show: Show::Segments, .. } => {
            room.is_none_or(|room| ui.choice_width(&choices.iter().map(|c| c.label).collect::<Vec<_>>()) <= room)
        }
        _ => true,
    }
}

/// Whether `setting`'s control, shown as segments if `segments`, is a dropdown, which cuts its
/// value with "…" where there's no room, the menu showing every value whole.
fn shrinks(setting: &Setting, segments: bool) -> bool {
    matches!(&setting.kind, Kind::Choice { show, .. } if *show != Show::Segments || !segments)
}

/// How wide `setting`'s control is in `ui`, its value whole: a choice's segments (if `segments`)
/// or its dropdown's widest value, a switch, a color's swatch.
pub(crate) fn control_width(setting: &Setting, ui: &Ui, segments: bool) -> f32 {
    match &setting.kind {
        Kind::Choice { choices, show, .. } => {
            let labels: Vec<&str> = choices.iter().map(|c| c.label).collect();
            if *show == Show::Segments && segments { ui.choice_width(&labels) } else { ui.dropdown_width(&labels) }
        }
        Kind::Toggle { .. } => ui.switch_width(),
        Kind::Color { .. } => ui.swatch_width(),
    }
}

/// "Light" or "Dark", for a note under a split row.
fn side_label(side: Side) -> &'static str {
    match side {
        Side::Both => "Both",
        Side::Only(appearance) => appearance.label(),
    }
}

/// What the sheet's controls' keys start with: `edit-tone-light`.
const EDIT: &str = "edit";

/// Save as…'s line under the current theme's row: nothing; open, the name field and Save; for a name
/// a saved theme has, the question whether to replace it.
fn save_as(sheet: &SettingsSheet, ui: &Ui) -> Option<El> {
    let save_as = sheet.save_as.as_ref()?;
    // As tall as a theme's row, with its field or asking Replace?, so nothing under it moves as
    // it asks (#343) or as the row it saves takes its room (#1290).
    let line = ui.theme_line("save-as").gap(ui.spacing().s3).justify_end();
    if let Some(name) = &save_as.replace {
        let ask = display::settings::replace_theme(name.as_str());
        let ask = ui.text(Role::Detail, &ask).cut(Cut::Middle).whole_on_hover().build().key("save-as-replace-ask");
        let ask = ui.clipped(ask.min_w(0.0).shrink());
        let replace = ui
            .button(themes::REPLACE, "Replace")
            .destructive()
            .fill()
            .first_focus(first(sheet, themes::REPLACE))
            .on_press(themes::replace)
            .build();
        let cancel = ui.button("save-as-cancel", "Cancel").fill().on_press(themes::cancel_replace).build();
        // Together at the right, the verb last; Replace keeps the focus, an undoable step.
        return Some(line.child(ask).child(ui.theme_edit_column(cancel)).child(ui.theme_last_column(replace)));
    }
    let field = ui
        .text_field("save-as-field", &save_as.name, "Name of the theme")
        .refused(sheet.refused(Row::ThemeName).is_some())
        .placeholder("Name")
        .on_edit(|s: &mut SettingsWindow| &mut s.sheet.as_mut().and_then(|sheet| sheet.save_as.as_mut()).expect("Save as… is open").name)
        .on_submit(themes::save)
        .on_key(escape_key)
        .width(SAVE_AS_WIDTH)
        // As tall as the buttons beside it, so it has their room between the hairlines.
        .height(crate::ui::FIELD_HEIGHT)
        .build();
    let save = ui.button("save-as-save", "Save").fill().on_press_tx(themes::save).build();
    // Together at the right, the verb last, as Replace? has them; Cancel does what Escape does.
    let cancel = ui
        .button("save-as-close", "Cancel")
        .fill()
        .on_press(|s: &mut SettingsWindow| {
            escape(s);
        })
        .build();
    Some(line.child(field).child(ui.theme_edit_column(cancel)).child(ui.theme_last_column(save)))
}

/// The control that sets `setting` (of the style's settings `of`) to a value of its kind on
/// `side`, showing `value`, in `half`'s look, keyed `edit-<key>-<side>`; a choice shown as segments
/// shows them only if `segments`, else a dropdown ([`segments_fit`]). `focus` makes a toggle or
/// a choice first in the Tab order. A color's is its swatch (`…-swatch`), which opens its picker,
/// whose hex field is the control.
#[allow(clippy::too_many_arguments)]
fn style_control(
    setting: &'static Setting,
    side: Side,
    value: Value,
    editor: &Editor,
    half: Half,
    of: &'static [Setting],
    segments: bool,
    max: Option<f32>,
    focus: bool,
    layer: &mut Vec<El>,
) -> El {
    let ui = half.ui;
    let key = setting.key;
    let control_key = format!("{EDIT}-{key}-{}", side.key());
    match (&setting.kind, value) {
        (Kind::Choice { choices, show, .. }, Value::Choice(id)) => {
            let labels: Vec<&str> = choices.iter().map(|c| c.label).collect();
            let selected = choices.iter().position(|c| c.id == id).unwrap_or(0);
            if *show == Show::Segments && segments {
                return ui
                    .segments(&control_key, setting.label, &labels, selected)
                    .first_focus(focus)
                    .on_pick(move |s: &mut SettingsWindow, i| set_style(s, side, key, Value::Choice(choices[i].id)));
            }
            ui.dropdown(
                control_key,
                setting.label,
                &labels,
                selected,
                editor.menu == Some((key, side)),
                focus,
                move |s: &mut SettingsWindow| toggle_menu(s, key, side),
                close_menu,
                move |s: &mut SettingsWindow, i| {
                    close_menu(s);
                    set_style(s, side, key, Value::Choice(choices[i].id))
                },
                max,
                true,
                layer,
            )
        }
        (Kind::Toggle { .. }, Value::Toggle(on)) => {
            ui.sheet_switch(control_key, setting.label, on, focus, move |s: &mut SettingsWindow| {
                set_style(s, side, key, Value::Toggle(!on))
            })
        }
        (Kind::Color { follows }, Value::Color(set)) => {
            let Some(rgb) = set.or_else(|| half.resolved.color(key)) else { return el() };
            let help = match (set, follows) {
                (Some(_), _) => format!("{} · set by hand", rgb.text()),
                (None, Some(base)) => format!("{} · follows {}", rgb.text(), of.iter().find(|s| s.key == *base).map_or(*base, |s| s.label)),
                (None, None) => format!("{} · style default", rgb.text()),
            };
            let swatch_key = format!("{control_key}-swatch");
            let color = Swatch { color: rgb.color(), by_hand: set.is_some(), dark: side == Side::Only(Appearance::Dark) };
            let open = editor.picker.as_ref().is_some_and(|p| p.side == side && p.key == key);
            let swatch = ui.color_swatch(swatch_key.clone(), color, open, setting.label, help, move |s: &mut SettingsWindow| {
                open_picker(s, side, key)
            });
            let swatch = if focus { swatch.tab_index(1) } else { swatch };
            if let (Some(picker), Some(field)) =
                (editor.picker.as_ref().filter(|p| p.side == side && p.key == key), editor.color(side, key))
            {
                let parts = |ui: &Ui| {
                    let field = ui
                        .text_field(control_key.clone(), &field.text, &format!("{} hex", setting.label))
                        .on_edit(move |s: &mut SettingsWindow| s.sheet.as_mut().expect("the sheet is open").color_edit(side, key))
                        .on_submit(move |s: &mut SettingsWindow, _| submit_color(s, side, key))
                        // As tall as the button beside it; the popup gives it the row's room.
                        .height(FIELD_HEIGHT)
                        .build();
                    let button = ui
                        .button(format!("{control_key}-follow"), &follow_label(setting, of))
                        .disabled(set.is_none())
                        .tab_stop()
                        .on_press(move |s: &mut SettingsWindow| follow_color(s, side, key))
                        .build();
                    // On a wide-color screen only: which space the hex is in.
                    let switch = (picker.gamut == Gamut::P3).then(|| {
                        ui.space_switch(&format!("{control_key}-space"), picker.space, move |s: &mut SettingsWindow, space| {
                            set_space(s, space)
                        })
                    });
                    let warnings = half
                        .resolved
                        .warnings(key)
                        .into_iter()
                        .enumerate()
                        .map(|(i, w)| (w.to_owned(), Tone::Warning, format!("{control_key}-warning-{i}")));
                    let lines = warnings.collect();
                    let most = half.resolved.room(key).into_iter().map(str::to_owned).collect();
                    PopupParts { field, switch, button, lines, most }
                };
                ui.color_popup(
                    &control_key,
                    &swatch_key,
                    picker.at,
                    picker.gamut,
                    parts,
                    |s: &mut SettingsWindow, p| pick(s, p),
                    close_picker,
                    escape_picker,
                    layer,
                );
            }
            swatch
        }
        // A value is always of its setting's kind (`Values`).
        (Kind::Choice { .. } | Kind::Toggle { .. } | Kind::Color { .. }, _) => el(),
    }
}

/// The themes: the current theme's row, then a row for each saved one, in the order they were
/// saved (with none, no row for them; Save as…'s line, while it's open, is between the two). A row is
/// the name, chips for what its halves look
/// like (a saved theme's ☀ and ☾ apply that half to the current theme, its ◐ both; one that's in
/// use, value for value, is outlined in its accent and a press does nothing) and its buttons: the
/// current theme's chips open its Edit…, and it has Edit… and Save as…; a saved theme's, Edit… and
/// Delete. `appearance` is the one the window shows.
fn themes(s: &SettingsWindow, sheet: &SettingsSheet, ui: &Ui, appearance: Appearance) -> El {
    let card = ui.headed_card("themes-card", |ui| theme_rows(s, sheet, ui, appearance));
    col().key(themes::SETTING).w_full().gap(ui.spacing().s4).child(card)
}

fn theme_rows(s: &SettingsWindow, sheet: &SettingsSheet, ui: &Ui, appearance: Appearance) -> Vec<El> {
    let looks = s.looks();
    let active = looks.theme();
    let mut rows = vec![active_row(&looks, sheet, ui)];
    rows.extend(save_as(sheet, ui));
    // The first chip takes the focus as the section does: an undo's, or the first theme's ◐.
    let wanted = match (&sheet.chip, first(sheet, themes::SETTING)) {
        (Some(chip), true) if s.saved.get(&chip.name).is_some() => Some(chip.clone()),
        (_, true) => s.saved.list().first().map(|p| Chip { name: p.name.clone(), half: None }),
        (_, false) => None,
    };
    let saved = s.saved.list().iter().enumerate().map(|(i, saved)| {
        let name = saved.name.as_str();
        let [light, dark] = Appearance::BOTH.map(|half| chip_colors(&saved.theme.get(half).build().tokens));
        let of = |half: Appearance| if half == Appearance::Dark { dark } else { light };
        let chip = |half: Option<Appearance>| {
            let halves = half.map_or(Appearance::BOTH.to_vec(), |h| vec![h]);
            let in_use = halves.iter().all(|h| saved.theme.get(*h) == active.get(*h));
            let shown: Vec<_> = halves.iter().map(|h| of(*h)).collect();
            let help = match (half, in_use) {
                (None, false) => display::settings::apply_both(name),
                (None, true) => display::settings::both_in_use(name),
                (Some(half), false) => display::settings::apply_half(name, half.label()),
                (Some(half), true) => display::settings::half_in_use(name, half.label()),
            };
            let accent = of(half.unwrap_or(appearance)).2;
            let glyph = match half {
                None => Icon::Both,
                Some(Appearance::Light) => Icon::Light,
                Some(Appearance::Dark) => Icon::Dark,
            };
            let chip = HalfChip {
                glyph,
                pages: shown.iter().map(|c| c.0).collect(),
                texts: shown.iter().map(|c| c.1).collect(),
                accent,
                in_use,
                help,
            };
            let focus = wanted.as_ref().is_some_and(|w| w.name == saved.name && w.half == half);
            let key = format!("preset-{i}-{}", half.map_or("both", Appearance::key));
            let apply: Box<dyn Fn(&mut SettingsWindow)> = Box::new(move |s| themes::apply(s, i, half));
            ui.half_chip(key, chip, focus, apply)
        };
        let button = |what: &str, label: &str, accessible: String| ui.button(format!("preset-{i}-{what}"), label).accessible(&accessible);
        let edit =
            button("edit", "Edit…", format!("Edit {name}")).fill().on_press(move |s: &mut SettingsWindow| themes::edit(s, i)).build();
        let delete = button("delete", "Delete", format!("Delete {name}"))
            .asks_first(display::settings::DELETE_ASKS, &display::settings::delete_again(name))
            .fill()
            .on_press(move |s: &mut SettingsWindow| themes::delete(s, i))
            .build();
        let (light, dark) = (chip(Some(Appearance::Light)), chip(Some(Appearance::Dark)));
        ui.theme_row(&format!("preset-{i}"), name, Some(chip(None)), light, dark, edit, delete)
    });
    rows.extend(saved);
    rows
}

/// What a theme's chip shows of a half: its Background, its Text and its Accent.
fn chip_colors(tokens: &Kit) -> (rune::Color, rune::Color, rune::Color) {
    (tokens.c.page, tokens.c.text_base, tokens.c.bg_accent)
}

/// The current theme's row: its chips, which open its Edit…, Edit… and Save as….
fn active_row(looks: &Looks, sheet: &SettingsSheet, ui: &Ui) -> El {
    let [light, dark] = Appearance::BOTH.map(|half| {
        let (page, text, accent) = chip_colors(looks.active(half).ui.tokens());
        let glyph = if half == Appearance::Light { Icon::Light } else { Icon::Dark };
        let help = display::settings::edit_active_half(half.label());
        let chip = HalfChip { glyph, pages: vec![page], texts: vec![text], accent, in_use: false, help };
        let edit: Box<dyn Fn(&mut SettingsWindow)> = Box::new(themes::edit_active);
        ui.half_chip::<SettingsWindow>(format!("active-{}", half.key()), chip, false, edit)
    });
    let edit = ui
        .button("active-edit", "Edit…")
        .accessible("Edit the current theme")
        .fill()
        .first_focus(first(sheet, "look_preset"))
        .on_press(themes::edit_active)
        .build();
    let save = ui.button("save-as-open", "Save as…").fill().disabled(sheet.save_as.is_some()).on_press(themes::save_as).build();
    ui.theme_row("look_preset", "Current theme", None, light, dark, edit, save)
}

/// The sheet over Settings of the theme being edited: its name ("Current theme" for the Active
/// one), the editor, and Done; then the Style dropdown's list, while it's open.
fn edit_sheet(s: &SettingsWindow, sheet: &SettingsSheet, ui: &Ui, room: Room, window: Option<(f32, f32)>, overlays: &mut Vec<El>) {
    let Some(open) = sheet.edit() else { return };
    let (title, theme) = match &open.target {
        Target::Active => ("Current theme".to_owned(), s.looks().theme().clone()),
        Target::Saved(name) => match s.saved.get(name) {
            Some(saved) => (name.as_str().to_owned(), saved.theme.clone()),
            None => return,
        },
    };
    let mut menu = Vec::new();
    // Both windows show the theme being edited, so each half's look is the one it shows, in this
    // window: its blocks keep their state and move on its clock (a segment's hover and focus). Each lies on
    // a fill of its own, whatever the sheet is.
    let looks = s.looks();
    let [light, dark] = Appearance::BOTH.map(|a| looks.shown(a).clone());
    let [light_ui, dark_ui] = [&light, &dark].map(|look| look.ui.in_window(&s.locals).on(Ground::Panel).into_owned());
    let halves = [Half { ui: &light_ui, resolved: &light.resolved }, Half { ui: &dark_ui, resolved: &dark.resolved }];
    let content = |ui: &Ui| {
        let body = self::editor(&theme, &open.editor, sheet, ui, halves, room, open.focus.is_none(), open.focus, &mut menu);
        let restore = {
            use crate::model::settings::{RESTORE, restorable, restore_defaults};
            let apart = theme.light.style.id() != theme.dark.style.id();
            let menu_open = open.editor.menu == Some((RESTORE, Side::Both));
            let toggle = |s: &mut SettingsWindow| toggle_menu(s, RESTORE, Side::Both);
            let button = Restore { key: "edit-restore", apart, open: menu_open, toggle, restore: restore_defaults, close: close_menu };
            restore_defaults_button(button, |side| restorable(&theme, side), ui, &mut menu)
        };
        (body, Some(restore))
    };
    ui.over_sheet(
        EDIT,
        &title,
        EDITOR_WIDTH,
        window,
        content,
        |s: &mut SettingsWindow| {
            escape(s);
        },
        Some(Box::new(themes::cancel)),
        themes::close,
        overlays,
    );
    overlays.extend(menu);
}

/// What a Restore Defaults button does: its key, whether another style (icon) is in each half, whether its
/// pull-down is open, and what toggles it, restores a side and closes it.
pub(super) struct Restore<'a> {
    pub key: &'a str,
    pub apart: bool,
    pub open: bool,
    pub toggle: fn(&mut SettingsWindow),
    pub restore: fn(&mut SettingsWindow, Side),
    pub close: fn(&mut SettingsWindow),
}

/// The footer's Restore Defaults button, `key`: one button while both halves show the same style
/// (icon), resetting both; with another in each, a pull-down of Light, Dark and Both. Disabled
/// while what it would reset is at its defaults (a pull-down's entry too). Tab reaches it with Full
/// Keyboard Access off. The theme's editor's and Customize's alike: `restorable` says what
/// each side has to restore, `open` whether the pull-down is open.
pub(super) fn restore_defaults_button(
    Restore { key, apart, open, toggle, restore, close }: Restore<'_>,
    restorable: impl Fn(Side) -> bool,
    ui: &Ui,
    layer: &mut Vec<El>,
) -> El {
    let (light, dark) = (Side::Only(Appearance::Light), Side::Only(Appearance::Dark));
    let button = ui.button(key, display::app::restore_defaults()).tab_stop();
    if !apart {
        return button.disabled(!restorable(Side::Both)).on_press(move |s: &mut SettingsWindow| restore(s, Side::Both)).build();
    }
    let trigger = button.disabled(!restorable(Side::Both)).on_press(move |s: &mut SettingsWindow| toggle(s)).build();
    let entry = |id: &'static str, label: &str, side: Side| match restorable(side) {
        true => Entry::Choice { id: id.into(), label: label.to_owned(), value: None, hint: None, icon: None, checked: None },
        false => Entry::Disabled { id: id.into(), label: label.to_owned(), hint: None, icon: None, checked: None, why: None },
    };
    let entries = vec![entry("light", "Light", light), entry("dark", "Dark", dark), entry("both", "Both", Side::Both)];
    ui.menu_at_least(
        0.0,
        format!("{key}-menu"),
        trigger,
        open.then_some(MenuAt::Below),
        entries,
        move |s: &mut SettingsWindow, id: &str, _: &mut rune::Tx| match id {
            "light" => restore(s, light),
            "dark" => restore(s, dark),
            _ => restore(s, Side::Both),
        },
        close,
        layer,
    )
}

/// How wide Save as…'s field is. It's not in [`FIELDS`]: it shows only while Save as… is open.
const SAVE_AS_WIDTH: f32 = 160.0;

/// How wide the editor's sheet gets, and the App icon's.
const EDITOR_WIDTH: f32 = 760.0;
const ICONS_WIDTH: f32 = 600.0;

/// The App icon's row, one line: what it is, the icon each Appearance shows now, small (both,
/// each with a ☀ or ☾ at its corner, while they differ; one while they're the same), Edit… (the icon's settings) and Choose… (which
/// opens its sheet of every icon).
fn app_icon(icon: &AppIcon, sheet: &SettingsSheet, ui: &Ui, faces: [(rune::Color, rune::Color); 2]) -> El {
    let label = display::settings::setting_label("app_icon");
    if icon.manifest.is_none() {
        let unread = vec![("The icons can't be read".to_owned(), Tone::Error)];
        return ui.setting_row("app_icon", label, el(), unread);
    }
    let [dark, light] = icon.sides().unwrap_or_default();
    // One icon while both halves draw the same.
    let same = dark == light && icon.drawing(&light, Appearance::Light) == icon.drawing(&dark, Appearance::Dark);
    let (on_light, on_dark) = (art(icon, &light, Appearance::Light), art(icon, &dark, Appearance::Dark));
    let one = |name: &str, art: Art, of: Option<InAppearance>| {
        ui.small_picture(&format!("app-icon-preview-{name}"), Pictured::One(art, of)).key(name.to_owned())
    };
    let [light_face, dark_face] = faces;
    let previews = if same {
        vec![one("one", on_light, None)]
    } else {
        vec![
            one("light", on_light, Some(InAppearance { dark: false, face: light_face })),
            one("dark", on_dark, Some(InAppearance { dark: true, face: dark_face })),
        ]
    };
    let preview = row().key("app-icon-preview").gap(ui.spacing().s2).center_y().children(previews).a11y_hidden();
    // Only an icon with settings of its own has them to edit.
    let customize = crate::model::settings::customize::customizable(icon).then(|| {
        let edit = ui.button("app-icon-edit", "Edit…").accessible("Edit the App icon").fill();
        ui.theme_edit_column(edit.on_press(crate::model::settings::customize::open).build())
    });
    let choose = ui
        .button("app-icon-choose", "Choose…")
        .accessible("Choose the App icon")
        .fill()
        .first_focus(first(sheet, "app_icon"))
        .on_press_tx(|s: &mut SettingsWindow, tx| {
            let keys = tx.focus_visible();
            choose_icons(s);
            // From the keyboard, the sheet starts on the icon in use.
            if keys {
                focus_icon_in_use(s, tx);
            }
        })
        .build();
    // One line: the caption (whole on hover, while it's cut), the previews, Edit… and Choose…. With no room for all of it, the
    // setting's name keeps its width and the caption gives way, cut in its middle.
    let name = icon_name(icon, icon.choice.as_ref());
    let caption = ui.text(Role::Name, &name).quiet().cut(Cut::Middle).tip(icon_full_name(icon, icon.choice.as_ref()));
    let caption = caption.build().key("app_icon-note").min_w(0.0).shrink();
    let caption = ui.clipped(caption);
    // The theme rows' two columns, as far apart as theirs, so Edit… and Choose… stand under their buttons.
    let buttons = row().gap(ui.spacing().s3).center_y().children(customize).child(ui.theme_last_column(choose));
    let controls = row().gap(ui.spacing().s4).center_y().min_w(0.0).shrink().child(caption).child(preview).child(buttons);
    ui.setting_row_in("app_icon", label, controls, Vec::new(), crate::ui::Fit::Compact)
}

/// The icon `id` as `half` shows it, for a picture.
fn art<'a>(icon: &'a AppIcon, id: &'a str, half: Appearance) -> Art<'a> {
    Art { image: icon.image_in(id, half), id, drawing: icon.drawing_in(id, half) }
}

/// The faces of the App icon's chips and marks, `(page, text)` of ☀ then ☾: the current theme's
/// Light look and Dark one, as the themes' own chips draw them, so they follow its colors.
fn chip_faces(looks: &Looks) -> [(rune::Color, rune::Color); 2] {
    Appearance::BOTH.map(|a| {
        let (page, text, _) = chip_colors(looks.active(a).ui.tokens());
        (page, text)
    })
}

/// The App icon's sheet (#87): Pairs, a row for each designed pair, its two icons split on the
/// diagonal, which a press applies (both halves); then Icons, a row for Follow style, every icon
/// there is and each image added, each with ◐ ☀ ☾ under its name
/// ([`chip_choice`](crate::model::settings::chip_choice), [`chip_in_use`]), ☀ drawn light and ☾ dark;
/// then "+ Add image…". Rows are in two columns where two fit; a row with anything in use is filled.
/// An added image's row has an × on hover. An image file dropped on the sheet is added too. Done
/// closes it.
#[allow(clippy::too_many_arguments)]
fn icon_sheet(
    icon: &AppIcon,
    sheet: &SettingsSheet,
    ui: &Ui,
    appearance: Appearance,
    faces: [(rune::Color, rune::Color); 2],
    columns: usize,
    window: Option<(f32, f32)>,
    overlays: &mut Vec<El>,
) {
    if sheet.icons().is_none() {
        return;
    }
    let Some(manifest) = &icon.manifest else { return };
    let name = |id: &str| icon.name(id);
    let tiles = icon_tiles(icon);
    // A tile's keys: the arrows move the focus to the tile beside it, picking nothing; Return picks
    // it, over the sheet's Done, while the keyboard's focus shows on the tile itself.
    let keys = |tile: El, key: String, pick: PickTile| {
        let tiles = tiles.clone();
        tile.on_key(move |s: &mut SettingsWindow, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::default() {
                return false;
            }
            match ev.key {
                Key::Up | Key::Down | Key::Left | Key::Right => {
                    if let Some(to) = tile_beside(&tiles, columns, &key, &ev.key) {
                        tx.focus(to.clone(), true);
                        tx.scroll_into_view(to);
                    }
                }
                Key::Enter if tx.focus_visible() && tx.focused() == Some(key.as_str()) => pick(s, tx),
                _ => return false,
            }
            true
        })
    };
    let content = |ui: &Ui| {
        let pairs = manifest.pairs().iter().enumerate().map(|(i, pair)| {
            let help = display::settings::use_icon_pair(&name(&pair.light), &name(&pair.dark));
            ui.tip_signs(&help);
            let in_use = pair_in_use(icon, i);
            let key = format!("icon-pair-{i}");
            let tile = ui.list_row(
                key.clone(),
                &pair.name,
                &pair.name,
                &help,
                in_use,
                in_use,
                |ui, active| {
                    let shows =
                        Pictured::Pair { light: art(icon, &pair.light, Appearance::Light), dark: art(icon, &pair.dark, Appearance::Dark) };
                    let picture = ui.row_picture(&key, shows, active);
                    ListRowParts { picture, chips: Vec::new(), remove: None }
                },
                move |s: &mut SettingsWindow| choose_pair(s, i),
            );
            keys(tile, key, Box::new(move |s, _| choose_pair(s, i)))
        });
        let row = |key: String, id: Option<&str>, shows: Art<'_>, label: &str, help: &str, remove: Option<usize>| {
            let shown = id.map_or_else(|| "the theme's icon".to_owned(), name);
            let halves = [None, Some(Appearance::Light), Some(Appearance::Dark)];
            let action = match id {
                None => display::settings::follow_theme_help().to_owned(),
                Some(_) => display::settings::use_icon(&shown, "Light and Dark"),
            };
            let both = id.map(str::to_owned);
            let lit = halves.iter().any(|half| chip_in_use(icon, id, *half));
            let parts = |ui: &Ui, active: bool| {
                let chips = halves.map(|half| {
                    let in_use = chip_in_use(icon, id, half);
                    let help = match (half, id) {
                        (None, None) => display::settings::follow_theme_help().to_owned(),
                        (None, Some(_)) => display::settings::use_icon(&shown, "Light and Dark"),
                        (Some(half), _) => display::settings::use_icon(&shown, half.label()),
                    };
                    let id = id.map(str::to_owned);
                    ui.icon_chip(
                        format!("{key}-{}", half.map_or("both", Appearance::key)),
                        half.map(|h| h == Appearance::Dark),
                        faces,
                        in_use,
                        help,
                        move |s: &mut SettingsWindow| choose_chip(s, id.as_deref(), half),
                    )
                });
                let remove = remove.zip(id.map(str::to_owned)).map(|(i, gone)| {
                    ui.button(format!("icon-image-{i}-remove"), "×")
                        .icon(Icon::Close)
                        .ghost()
                        .accessible(&format!("Remove {}", name(&gone)))
                        .on_press(move |s: &mut SettingsWindow| remove_image(s, &gone))
                        .build()
                });
                let picture = ui.row_picture(&key, Pictured::One(shows, None), active);
                ListRowParts { picture, chips: chips.to_vec(), remove }
            };
            let tile =
                ui.list_row(key.clone(), label, &action, help, chip_in_use(icon, id, None), lit, parts, move |s: &mut SettingsWindow| {
                    choose_chip(s, both.as_deref(), None)
                });
            let picked = id.map(str::to_owned);
            keys(tile, key, Box::new(move |s, _| choose_chip(s, picked.as_deref(), None)))
        };
        let themes = icon.style_icon(appearance == Appearance::Dark).unwrap_or_else(|| manifest.default().id.clone());
        let mut rows = vec![row(
            "icon-follow".into(),
            None,
            art(icon, &themes, appearance),
            "Follow theme",
            "The icon of the theme each Appearance shows",
            None,
        )];
        for one in manifest.icons() {
            rows.push(row(format!("icon-{}", one.id), Some(&one.id), art(icon, &one.id, appearance), &one.name, &one.name, None));
        }
        for (i, id) in icon.added.iter().enumerate() {
            rows.push(row(format!("icon-image-{i}"), Some(id), art(icon, id, appearance), &name(id), &name(id), Some(i)));
        }
        rows.push(keys(ui.list_add("icon-add", choose_image), "icon-add".into(), Box::new(choose_image)));
        let mut body = col()
            .key("app_icon_tiles")
            .w_full()
            .gap(ui.spacing().s4)
            .child(ui.text(Role::Heading, "Pairs").cut(Cut::End).build())
            .child(ui.list_grid(pairs.collect()))
            .child(ui.text(Role::Heading, "Icons").cut(Cut::End).build())
            .child(ui.list_grid(rows))
            .on_drop_files(|s: &mut SettingsWindow, files, _| files.iter().for_each(|f| add_image(s, f)))
            .accepts_extensions(&crate::ui::IMAGES);
        if let Some(why) = sheet.refused(Row::Image) {
            body = body.child(ui.setting_note("image", why.to_owned(), Tone::Error));
        }
        (body, None)
    };
    ui.over_sheet(
        "icons",
        display::settings::setting_label("app_icon"),
        ICONS_WIDTH,
        window,
        content,
        |s: &mut SettingsWindow| {
            escape(s);
        },
        None,
        close_icons,
        overlays,
    );
}

/// What Return on an App icon tile does.
type PickTile = Box<dyn Fn(&mut SettingsWindow, &mut Tx)>;

/// Whether `setting`'s control takes focus as the sheet opens.
fn first(sheet: &SettingsSheet, setting: &str) -> bool {
    sheet.focus == Some(setting)
}
