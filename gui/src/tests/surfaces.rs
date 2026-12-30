//! Every surface that offers commands, in every context, as one table (#486): the menu bar's menus
//! (each front window), the row menu, the file menu, the keys, the main window's palette, and
//! whether ⌘P opens Settings' palette and what it lists there. It's compared with `surfaces.txt`,
//! first written from the build before commands were declared once, so the declarations changed
//! nothing a person sees but what they meant to. `PHANTOM_WRITE_SURFACES=1` writes the file anew instead, for a change that means to.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::commands::{Command, on_files, on_files_offered, on_torrents, on_torrents_offered};
use crate::menu_bar::{Around, Item, Keys, Menu, Own, Pick, build};
use crate::model::palette::{self, Entry};
use crate::model::settings::{AppIcon, Tab};
use crate::model::{common_priority, recent};
use crate::shortcuts::command_of;
use crate::style::setting::Value;
use crate::style::theme::{Appearance, Looks};
use crate::ui;

const AROUNDS: [(&str, Around); 4] = [
    ("main", Around { front: Some(Which::Main), panel: false }),
    ("settings", Around { front: Some(Which::Settings), panel: false }),
    ("no window", Around { front: None, panel: false }),
    ("panel", Around { front: Some(Which::Main), panel: true }),
];

fn own_line(own: &Own, indent: &str) -> String {
    let keys = match own.keys {
        Keys::None => String::new(),
        Keys::Matched(k) => format!("  [{}]", k.hint()),
        Keys::Shown(k) => format!("  ({})", k.hint()),
    };
    let tick = if own.checked { "✓ " } else { "" };
    format!("{indent}{tick}{}{keys}{}  #{}", own.title, if own.enabled { "" } else { "  (greyed)" }, own.id)
}

fn menu_lines(menu: &Menu) -> Vec<String> {
    let mut lines = vec![format!("  {}:", menu.name)];
    for item in &menu.items {
        match item {
            Item::Separator => lines.push("    —".into()),
            Item::Own(own) => lines.push(own_line(own, "    ")),
            Item::Submenu { title, enabled, items } => {
                lines.push(format!("    {title} ▸{}", if *enabled { "" } else { "  (greyed)" }));
                lines.extend(items.iter().map(|i| own_line(i, "        ")));
            }
            Item::Standard { action, title, keys, enabled, shown, .. } => lines.push(format!(
                "    {title}  {}{}{}  @{action}",
                keys.hint(),
                if *enabled { "" } else { "  (greyed)" },
                if *shown { "" } else { "  (hidden)" }
            )),
            Item::System { title, keys, .. } => {
                lines.push(format!("    {title}{}", keys.map_or(String::new(), |k| format!("  {}", k.hint()))))
            }
        }
    }
    lines
}

fn ui_entries(entries: &[ui::Entry], indent: &str, out: &mut Vec<String>) {
    for e in entries {
        match e {
            ui::Entry::Choice { id, label, value, hint, icon, checked } => {
                let value = value.as_ref().map_or(String::new(), |v| format!(" ({v})"));
                out.push(format!("{indent}{label}{value}  {hint:?} {icon:?} {checked:?}  #{id}"))
            }
            ui::Entry::Disabled { id, label, icon, checked, .. } => {
                out.push(format!("{indent}{label} (disabled) {icon:?} {checked:?}  #{id}"))
            }
            ui::Entry::Sub { id, label, icon, entries, open } => {
                out.push(format!("{indent}{label} ▸ {icon:?} open: {open}  #{id}"));
                ui_entries(entries, &format!("{indent}    "), out);
            }
            ui::Entry::Separator => out.push(format!("{indent}—")),
        }
    }
}

fn palette_lines(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| {
            format!(
                "    {:?} | {} | {:?} | {:?} | {:?} | {:?} | choices: {} | {:?}",
                e.group, e.label, e.hint, e.icon, e.place, e.value, e.has_choices, e.kind
            )
        })
        .collect()
}

/// Every chord any command has, Space first.
fn chords() -> Vec<crate::shortcuts::Chord> {
    let mut all: Vec<crate::shortcuts::Chord> = crate::shortcuts::keys(crate::commands::OnTorrents::Pause).to_vec();
    for c in Command::all() {
        for k in c.spec().keys {
            if !all.contains(k) {
                all.push(*k);
            }
        }
    }
    all
}

/// The main window's surfaces, as they are now.
fn main_surfaces(d: &Desk, out: &mut Vec<String>) {
    let s = &d.main.state;
    // Settings in front only while it shows.
    for (name, around) in AROUNDS.into_iter().filter(|(_, a)| d.shown().settings || a.front != Some(Which::Settings)) {
        out.push(format!(" menu bar, {name} in front:"));
        for menu in build(s, around) {
            out.extend(menu_lines(&menu));
        }
    }
    out.push(" row menu:".into());
    let ctx = crate::commands::Context::main(s, crate::commands::Focus::List);
    let rows = crate::views::row_menu::entries(&on_torrents_offered(s), &ctx, &recent::offered(s), None);
    ui_entries(&rows, "    ", out);
    out.push(" file menu:".into());
    let files = crate::views::file_menu::entries(&on_files_offered(s), &ctx, common_priority(&s.table, &s.torrents, &s.pane), None);
    ui_entries(&files, "    ", out);
    out.push(" keys (torrent list):".into());
    for chord in chords() {
        let command = command_of(&chord.event());
        let offered = command.map(|c| s.mounted.offers(c));
        out.push(format!("    {} → {:?}, offered: {offered:?}", chord.hint(), command.map(|c| c.spec().id)));
    }
    out.push(" keys (file list):".into());
    for chord in chords() {
        let ev = chord.event();
        let file = crate::commands::OnFiles::ALL.into_iter().find(|c| c.spec().keys.iter().any(|k| k.matches(&ev)));
        out.push(format!("    {} → {:?}, offered: {:?}", chord.hint(), file.map(|c| c.spec().id), file.map(|c| s.mounted.offers(c))));
    }
    out.push(" main palette:".into());
    out.extend(palette_lines(&palette::entries(s)));
}

/// Settings' surfaces: its palette, and whether ⌘P opens it, by the menu bar's item and by the key.
fn settings_surfaces(d: &mut Desk, out: &mut Vec<String>) {
    if let Some(sheet) = &d.settings.state.sheet {
        out.push(format!(
            " over Settings: icons {}, customize {}, edit {}, save as {}",
            sheet.icons().is_some(),
            sheet.customize().is_some(),
            sheet.edit().is_some(),
            sheet.save_as.is_some()
        ));
    }
    if !d.shown().settings {
        out.push(" Settings isn't shown".into());
        return;
    }
    let settings = AROUNDS[1].1;
    let front = d.shown().front;
    for by in ["menu", "key"] {
        d.front(Which::Settings);
        if by == "menu" {
            d.main.update(move |s, tx| crate::menu_bar::run(s, &Pick::App(crate::commands::InApp::Palette), settings, tx));
        } else {
            d.key(KeyEvent { key: Key::Command('p'), mods: Mods { cmd: true, ..Mods::default() } });
        }
        d.settle();
        let opened = d.settings.state.palette.is_open();
        out.push(format!(" ⌘P in Settings by the {by}: {}", if opened { "opens" } else { "nothing" }));
        // What it lists, where it opens.
        if opened && by == "key" {
            out.push(" settings palette:".into());
            out.extend(palette_lines(&palette::entries(&d.settings.state)));
        }
        if opened {
            palette::close(&mut d.settings.state);
            d.settle();
        }
    }
    if let Some(front) = front {
        d.front(front);
        d.settle();
    }
}

fn step(d: &mut Desk, name: &str, at: &mut impl FnMut(&mut Desk, &str)) {
    d.settle();
    at(d, name);
}

fn key(d: &mut Desk, key: Key, cmd: bool) {
    d.key(KeyEvent { key, mods: Mods { cmd, ..Mods::default() } });
    d.settle();
}

/// The Remove key, on the selection.
fn remove(d: &mut Desk) {
    d.key(crate::shortcuts::keys(crate::commands::OnTorrents::Remove)[0].event());
    d.settle();
}

/// Walks through the contexts as a person would, calling `at` in each, by its name.
fn walk(mut at: impl FnMut(&mut Desk, &str)) {
    let mut cut = torrent(2, "Cut");
    cut.status = Status::Paused;
    // Album's first file is on disk, so its Open, Reveal and Move to Trash are offered.
    // Album's first file was placed (it has an original), and Cut renamed: their Original items.
    cut.original_name = Some("Cut (2010)".into());
    let file = |index, path: &str, on_disk| File {
        original: (index == 0).then(|| "Disc 1/Intro.flac".into()),
        index,
        path: path.into(),
        size_bytes: MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk,
        too_big: None,
    };
    let service = MemoryService::new()
        .undo_takes(1.0)
        .with_torrents(vec![torrent(0, "a"), torrent(1, "Album"), cut])
        .with_files(1, vec![file(0, "01 Intro.flac", true), file(1, "02 Song.flac", false), file(2, "Cover/front.jpg", false)]);
    let mut d = desk(service);
    d.main.set_viewport((960.0, 900.0), 2.0);
    d.settings.set_viewport((600.0, 900.0), 2.0);
    // The shipped icons, so that the App icon has an Edit….
    d.settings.state.app_icon = AppIcon::new(Some(super::settings::manifest()), None, Looks::default().app_icons(), |_| {});
    d.settle();
    step(&mut d, "nothing selected", &mut at);
    tap(&mut d.main, "rows/1");
    step(&mut d, "Album selected", &mut at);
    d.main.state.prefs.set_tab(crate::model::layout::PaneTab::Info);
    step(&mut d, "Album selected, Info in sight", &mut at);
    d.main.state.prefs.set_tab(crate::model::layout::PaneTab::Files);
    d.settle();
    tap(&mut d.main, "files/viewport/rows/0");
    step(&mut d, "Album's first file selected, the file list focused", &mut at);
    tap(&mut d.main, "rows/2");
    step(&mut d, "Cut (paused) selected", &mut at);
    // #711: the two commands that show only while they apply: a check and a move under way, and
    // files that don't match. The service lists them for no torrent here, so Cut's actions say so.
    d.main.update(|s, _| {
        let torrent = s.torrents.iter_mut().find(|t| t.id == 2).expect("Cut is listed");
        let was = torrent.actions.clone();
        let state_bound = [Action::CancelCheck, Action::CancelMove];
        torrent.actions = proto::Actions::new(|a| if state_bound.contains(&a) { proto::Answer::Does } else { was.get(a).clone() });
    });
    at(&mut d, "Cut selected, a check and a move under way");
    key(&mut d, Key::Command('a'), true);
    step(&mut d, "every torrent selected", &mut at);
    tap(&mut d.main, "rows/0");
    remove(&mut d);
    step(&mut d, "a removed: something to undo", &mut at);
    tap(&mut d.main, "rows/1");
    right_click_row(&mut d.main, 1);
    step(&mut d, "the row menu open", &mut at);
    key(&mut d, Key::Escape, false);
    d.main.update(|s, _| palette::open(s));
    step(&mut d, "the main palette open", &mut at);
    d.main.update(palette::dismiss);
    d.main.state.moving = crate::model::moving::Moving::showing(crate::model::moving::Clash {
        id: 1,
        name: "Album".into(),
        to: proto::AbsolutePath::new("/Films").unwrap(),
        files: vec![proto::AbsolutePath::new("/Films/Album/a").unwrap()],
        remaining: 0,
        at: 1,
        of: 1,
        apply_to_rest: false,
        renames: None,
        places: false,
        all: Vec::new(),
        show_all: false,
        renaming: None,
        other: None,
        explained: None,
    });
    step(&mut d, "a clash dialog", &mut at);
    d.main.state.moving = Default::default();
    tap(&mut d.main, "magnet-field");
    step(&mut d, "the link field focused", &mut at);
    d.main.update(|_, tx| tx.blur());
    // Settings.
    d.key(KeyEvent { key: Key::Command(','), mods: Mods { cmd: true, ..Mods::default() } });
    d.wait(0.5);
    for tab in Tab::ALL {
        crate::model::settings::show_tab(&mut d.settings.state, tab);
        step(&mut d, &format!("Settings on {}", tab.label()), &mut at);
    }
    d.settings.update(crate::model::settings::show_icons);
    step(&mut d, "the App icon sheet", &mut at);
    d.settings.update(|s, _| {
        let opened = s.app_icon.tints.clone();
        let sheet = s.sheet.as_mut().expect("Settings shows");
        // In the App icon sheet's place: one sheet is over Settings at a time.
        let customize = crate::model::settings::customize::Customize { opened, picker: None, split: Default::default(), menu: false };
        sheet.over = Some(crate::model::settings::Over::Customize(customize));
    });
    step(&mut d, "Customize, in the App icon sheet's place", &mut at);
    d.settings.update(|s, _| crate::model::settings::close_over(s));
    d.settings.update(|s, _| crate::model::settings::themes::edit_active(s));
    step(&mut d, "the Theme sheet, of the current theme", &mut at);
    let set = |d: &mut Desk, half, key: &'static str, value| {
        let mut look = d.main.state.looks.borrow().theme().get(half).clone();
        let _ = look.settings.set(key, value);
        d.main.state.looks.borrow_mut().set(half, look);
        d.settle();
    };
    set(&mut d, Appearance::Light, "corners", Value::Choice("round"));
    set(&mut d, Appearance::Dark, "tone", Value::Choice("light"));
    step(&mut d, "the Theme sheet, the halves differing", &mut at);
    d.main.state.looks.borrow_mut().set(Appearance::Dark, crate::style::ThemeHalf::defaults(&crate::style::tests::SAMPLE));
    step(&mut d, "the Theme sheet, a theme in each half", &mut at);
    // Done: the looks set above are kept for Save as…; closing any other way discards them.
    d.settings.update(|s, _| crate::model::settings::themes::close(s));
    d.settings.update(|s, _| crate::model::settings::themes::save_as(s));
    step(&mut d, "Save as…", &mut at);
    d.settings.update(|s, tx| {
        if let Some(save_as) = s.sheet.as_mut().and_then(|sheet| sheet.save_as.as_mut()) {
            save_as.name = rune::TextEdit::new("Night");
        }
        crate::model::settings::themes::save(s, tx);
    });
    step(&mut d, "Settings with a saved theme", &mut at);
    d.settings.update(|s, _| crate::model::settings::themes::edit(s, 0));
    step(&mut d, "the Theme sheet, of the saved theme", &mut at);
    d.settings.update(|s, _| crate::model::settings::close_over(s));
    step(&mut d, "Settings again, nothing over it", &mut at);
    d.close_button(Which::Settings);
    step(&mut d, "Settings closed", &mut at);
    // #468: ⌘Z on a Remove, its put-back under way: the torrent's commands are greyed in the menu
    // bar (with nothing open, which would grey it all) and its row menu, and left out of the palette.
    tap(&mut d.main, "rows/2");
    remove(&mut d);
    key(&mut d, Key::Command('z'), true);
    tap(&mut d.main, "rows/2");
    step(&mut d, "Cut being put back by an undo, selected, nothing open", &mut at);
    right_click_row(&mut d.main, 2);
    step(&mut d, "Cut being put back by an undo, its row menu open", &mut at);
}

/// The table: every surface in every context walked.
fn table() -> String {
    let mut out = Vec::new();
    walk(|d, name| {
        out.push(format!("== {name}"));
        main_surfaces(d, &mut out);
        settings_surfaces(d, &mut out);
    });
    out.join("\n") + "\n"
}

/// Every menu, row menu, key and palette list, in every context, is as `surfaces.txt` has it: on
/// macOS, whose menu bar, keys and names it lists.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "surfaces.txt is macOS's")]
fn every_surface_in_every_context_is_as_it_was() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/surfaces.txt");
    let now = table();
    if std::env::var_os("PHANTOM_WRITE_SURFACES").is_some() {
        std::fs::write(&path, &now).expect("written");
        return;
    }
    let was = std::fs::read_to_string(&path).expect("surfaces.txt");
    if now != was {
        // Each line that differs, under the context and the surface it's in.
        let (mut step, mut surface, mut diff) = (String::new(), String::new(), Vec::new());
        for (i, (a, b)) in was.lines().zip(now.lines()).enumerate() {
            if a.starts_with("==") {
                step = a.to_owned();
            } else if a.starts_with(' ') && !a.starts_with("  ") {
                surface = a.to_owned();
            }
            if a != b && diff.len() < 40 {
                diff.push(format!("line {}, {step} /{surface}\n  was: {a}\n  now: {b}", i + 1));
            }
        }
        let lines = (was.lines().count(), now.lines().count());
        panic!("the surfaces changed ({} lines, now {}):\n{}", lines.0, lines.1, diff.join("\n"));
    }
}

/// Every command a surface offers (listed, or greyed in the menu bar), in every context walked, has
/// that context in its scope; and every command is offered in some context walked.
#[test]
fn every_command_is_offered_only_within_its_scope() {
    use crate::commands::{InApp, Sheet};
    let mut seen: Vec<Command> = Vec::new();
    walk(|d, step| {
        if step.starts_with("Album's first file") {
            // The disk looked at, as the file menu does when it opens: Open and Reveal for the file.
            crate::model::look_at_file(&mut d.main.state);
        }
        if step == "the Theme sheet, a theme in each half" {
            // Something to restore in Dark too.
            let mut look = d.main.state.looks.borrow().theme().get(Appearance::Dark).clone();
            let _ = look.settings.set("pulse", Value::Toggle(false));
            d.main.state.looks.borrow_mut().set(Appearance::Dark, look);
            d.settle();
        }
        let s = &d.main.state;
        let main = (Which::Main, Sheet::Closed);
        let mut offered: Vec<((Which, Sheet), Command, &str)> = Vec::new();
        offered.extend(on_torrents(s).into_iter().map(|c| (main, c.into(), "the row menu")));
        offered.extend(on_files(s).into_iter().map(|c| (main, c.into(), "the file menu")));
        let actions = |entries: Vec<Entry>| -> Vec<Command> {
            entries
                .into_iter()
                .filter_map(|e| match e.kind {
                    palette::Kind::Action(c) => Some(c),
                    // Sort by… is a row that opens the columns.
                    palette::Kind::Setting(palette::SettingRef::SortBy) => Some(InApp::SortBy.into()),
                    _ => None,
                })
                .collect()
        };
        offered.extend(actions(palette::entries(s)).into_iter().map(|c| (main, c, "the main palette")));
        let settings = d.shown().settings.then(|| {
            let ctx = palette::Host::context(&d.settings.state);
            (ctx.window, ctx.sheet)
        });
        for (_, around) in AROUNDS {
            for own in build(s, around).iter().flat_map(Menu::own) {
                let (at, command) = match own.pick {
                    Pick::App(InApp::Palette) if around.front == Some(Which::Settings) => match settings {
                        Some(at) => (at, InApp::Palette.into()),
                        None => continue,
                    },
                    Pick::App(c) => (main, c.into()),
                    Pick::Torrents(c, _) => (main, c.into()),
                    _ => continue,
                };
                offered.push((at, command, "the menu bar"));
            }
        }
        if let Some(at) = settings {
            offered.extend(actions(palette::entries(&d.settings.state)).into_iter().map(|c| (at, c, "Settings' palette")));
        }
        for ((window, sheet), c, surface) in offered {
            assert!(c.scope().holds(window, sheet), "{c:?} in {surface}, {window:?} with {sheet:?} open ({step})");
            seen.push(c);
        }
    });
    for c in Command::all() {
        assert!(seen.contains(&c), "{c:?} is offered nowhere");
    }
}
