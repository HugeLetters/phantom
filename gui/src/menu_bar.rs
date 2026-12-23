//! The menu bar, as data: every menu with its items, built from the command list (`commands`) and
//! the app's state, so names and keys are the list's. `platform::menu_bar` shows it; a pick comes
//! back as its [`Pick`] ([`run`]), done only if the menu built then still offers the very same one,
//! for the same torrents: a menu left open acts on what it was opened for, or not at all.
//!
//! Unlike the row menu and the palette, what doesn't apply is greyed, and titles are in title case;
//! but the commands that hide when off ([`commands::Decl::hide_when_off`]) are left out then.
//! What's behind an open dialog, menu or palette, or behind Settings or a file picker, is greyed.
//! A key runs once: the Torrent menu's are only shown ([`Keys::Shown`]) and run in the window
//! (`shortcuts`), so a field keeps its ⌫ and Space; the others are AppKit's to match
//! ([`Keys::Matched`]), and the window never sees one it matched.
//!
//! The same menus are the band's main menu (☰) off the Mac (`views::main_menu`): an item of
//! macOS's says what it does there ([`Elsewhere`]), as AppKit's action does on the Mac.

use client::display::Sentence;
use proto::TorrentId;
use rune::Tx;

use crate::commands::{self, Command, Context, Focus, InApp, OnFiles, OnTorrents, Spec, TOGGLE_KEY};
use crate::model::layout::Column;
use crate::model::{Phantom, selected_torrents};
use crate::overlay::{self, Overlay};
use crate::shortcuts::{Chord, Named, chord};
use crate::ui::Icon;
use crate::windows::Which;

/// What's around the app's own state: the window in front (none: every one is closed or minimized),
/// and whether a panel of macOS's (a file picker, About) has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    pub front: Option<Which>,
    pub panel: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub name: &'static str,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Separator,
    /// Phantom's own.
    Own(Own),
    Submenu {
        title: &'static str,
        enabled: bool,
        items: Vec<Own>,
    },
    /// One of macOS's standard items Phantom words, greys or leaves out: its AppKit action, which
    /// hands the window its key.
    Standard {
        action: &'static str,
        title: String,
        keys: Chord,
        enabled: bool,
        shown: bool,
        elsewhere: Elsewhere,
    },
    /// One of macOS's that's left as it is.
    System {
        title: &'static str,
        keys: Option<Chord>,
        elsewhere: Elsewhere,
    },
}

/// What an item of macOS's does in the main menu, where AppKit isn't.
#[derive(Clone, Debug, PartialEq)]
pub enum Elsewhere {
    /// Its key, sent to the window as if typed, as AppKit's action hands it on (Edit's items, Quit).
    Key,
    /// A pick of Phantom's own.
    Pick(Pick),
    /// The Mac's alone (About, Hide): the main menu leaves it out.
    MacOnly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub id: String,
    pub title: String,
    /// The command's icon, as declared (`commands::Spec::icon`): Phantom's own menus draw it (the
    /// main menu, off the Mac); the macOS menu bar shows none.
    pub icon: Option<Icon>,
    pub keys: Keys,
    pub enabled: bool,
    pub checked: bool,
    pub pick: Pick,
    /// Why it's greyed, as its tip says (`commands::Offer::why`): the service's answer, where
    /// that's what stops it.
    pub why: Option<Sentence>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keys {
    None,
    /// Matched by AppKit before the window sees the press: the item runs, or, greyed, nothing does.
    Matched(Chord),
    /// Shown beside the item while its menu is open; AppKit never matches it in a closed menu.
    Shown(Chord),
}

/// What a pick of an item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Settings,
    App(InApp),
    CloseWindow,
    /// The command, on these torrents: the selection when the menu was built.
    Torrents(OnTorrents, Vec<TorrentId>),
    Column(Column),
    Sort(Column),
    MainWindow,
    /// Window ▸ Minimize and Zoom off the Mac, which AppKit does there.
    Minimize,
    Zoom,
}

/// The menu bar for the app as it is.
pub fn build(s: &Phantom, around: Around) -> Vec<Menu> {
    let main = around.front == Some(Which::Main) && !around.panel;
    let ctx = context(s, around);
    // The window's own commands: not behind a dialog, a menu or the palette.
    let live = ctx.live();
    let settings = around.front == Some(Which::Settings) && !around.panel;
    let field = around.panel || if settings { s.settings_told.field } else { main && main_field(s) };
    vec![
        Menu {
            name: "Phantom",
            items: vec![
                Item::System { title: "About Phantom", keys: None, elsewhere: Elsewhere::MacOnly },
                own("settings", "Settings…", Keys::Matched(letter(',')), true, Pick::Settings, None),
                Item::Separator,
                Item::System { title: "Hide Phantom", keys: Some(letter('h')), elsewhere: Elsewhere::MacOnly },
                Item::Separator,
                Item::System { title: "Quit Phantom", keys: Some(letter('q')), elsewhere: Elsewhere::Key },
            ],
        },
        Menu {
            name: "File",
            items: vec![
                // Also with Settings in front, or with no window: the main one comes back for it.
                app(InApp::AddFile, &ctx),
                Item::Separator,
                own(
                    "close-window",
                    "Close Window",
                    Keys::Matched(letter('w')),
                    around.front.is_some() || around.panel,
                    Pick::CloseWindow,
                    None,
                ),
            ],
        },
        edit(s, &ctx, field, settings),
        torrent(s, &ctx, main && s.screen.files_focused && s.mounted.offers(commands::OnFiles::MoveToTrash)),
        view(s, live, around),
        Menu {
            name: "Window",
            items: vec![
                Item::Standard {
                    action: "performMiniaturize:",
                    title: "Minimize".into(),
                    keys: letter('m'),
                    enabled: around.front.is_some(),
                    shown: true,
                    elsewhere: Elsewhere::Pick(Pick::Minimize),
                },
                Item::System { title: "Zoom", keys: None, elsewhere: Elsewhere::Pick(Pick::Zoom) },
                Item::Separator,
                own("main-window", "Phantom", Keys::None, true, Pick::MainWindow, None),
            ]
            .into_iter()
            .chain(windows(s))
            .collect(),
        },
        Menu { name: "Help", items: Vec::new() },
    ]
}

/// The Window menu's list of windows. The Mac's is two sources: Phantom's own "Phantom", which
/// brings the main window back also when it's closed, and AppKit's list of the app's windows
/// (Rune sets `NSApp.windowsMenu`), which has Settings, titled "Settings", while it's open. So the
/// declaration lists Settings as one of macOS's own (not placed on the Mac, where AppKit has it)
/// while it shows (`Phantom::settings_told`), and a pick of it brings Settings to the front, as
/// AppKit's entry does; the main menu (☰) off the Mac draws it from here.
fn windows(s: &Phantom) -> Option<Item> {
    s.settings_told.shown.then_some(Item::System { title: "Settings", keys: None, elsewhere: Elsewhere::Pick(Pick::Settings) })
}

/// The main window's context as the menu bar sees it: what has the keyboard, the disk looked at when
/// an item is picked, not while the menu is built.
fn context(s: &Phantom, around: Around) -> Context<'_> {
    let focus = if around.panel {
        Focus::Panel
    } else if around.front != Some(Which::Main) {
        Focus::Away
    } else if !matches!(overlay::up(s), None | Some(Overlay::Notices)) && s.menu != crate::menu::Menu::Open(crate::menu::Open::Main) {
        // The main menu is the menu bar's stand-in: what it greys is what's behind it.
        Focus::Modal
    } else if main_field(s) {
        Focus::Field
    } else {
        Focus::List
    };
    let mut ctx = Context::main(s, focus);
    ctx.looked = ctx.looked.assuming_there(ctx.selected.torrents.iter().map(|t| t.id));
    ctx.palette = crate::model::palette::opens(s);
    ctx
}

/// A text field of the main window has the focus.
fn main_field(s: &Phantom) -> bool {
    let clash = crate::model::moving::shown(s);
    let naming = clash.and_then(|c| c.renaming.as_ref()).is_some_and(|n| n.field.focused);
    let names = clash.and_then(|c| c.names.as_ref()).is_some_and(|n| n.fields.iter().any(|f| f.field.focused));
    // A file's Rename… field, in its row, and New Folder…'s, in Move to Folder…'s list.
    let file = s.placing.rename.as_ref().is_some_and(|r| r.field.focused);
    let folder = s.placing.folders.as_ref().and_then(|f| f.naming.as_ref()).is_some_and(|(field, _)| field.focused);
    s.palette.is_open() || (s.rename.id.is_some() && s.rename.field.focused) || s.magnet.focused || naming || names || file || folder
}

/// ⌘C and ⌘Z are a field's while one has the focus; else Copy is Copy Magnet Link, or with the file
/// list focused Copy File Path (`shortcuts::on_file_key`), and Undo the app's, as `Command::offer`
/// offers them.
fn edit(s: &Phantom, ctx: &Context, field: bool, settings: bool) -> Menu {
    let live = ctx.live();
    let offered = |c: Command| c.offer(ctx).enabled();
    let files = s.screen.files_focused && s.mounted.offers(OnFiles::CopyPath);
    let copy_command: Command = if files { OnFiles::CopyPath.into() } else { OnTorrents::CopyMagnet.into() };
    let copies = !field && offered(copy_command);
    let list = live && !field;
    // A main window's field has its own undo; Settings' only while it's edited (`menu_title`).
    let undo = if field && !settings { client::display::app::undo().to_owned() } else { crate::changes::menu_title(s) };
    let undoes = field || (live || settings) && offered(InApp::Undo.into());
    let copy = match (copies, files) {
        (false, _) => "Copy".into(),
        (true, true) => title_case(client::display::app::copy_command(client::display::app::Copied::Path, true)),
        (true, false) => title_case(client::display::app::copy_magnet_choice(ctx.selected.torrents.len())),
    };
    let redo = chord(Named::Letter('z'), true, true);
    Menu {
        name: "Edit",
        items: vec![
            standard("undo:", &undo, InApp::Undo.spec().keys[0], undoes, true),
            standard("redo:", "Redo", redo, field, field),
            Item::Separator,
            standard("cut:", "Cut", letter('x'), field, field),
            standard("copy:", &copy, letter('c'), field || copies, true),
            standard("paste:", if list { "Paste and Add" } else { "Paste" }, letter('v'), field || list, true),
            standard("selectAll:", "Select All", letter('a'), field || list && !s.torrents.is_empty(), true),
        ],
    }
}

/// `files`: the file list has the focus.
fn torrent(s: &Phantom, ctx: &Context, files: bool) -> Menu {
    use OnTorrents::{CancelCheck, CancelMove, Check, Delete, MoveTo, Open, Pause, Remove, Rename, Reveal};
    let ids = selected_torrents(&s.table);
    let selected = commands::Selected::of(&s.table, &s.torrents);
    let item = |c: OnTorrents, keys: Option<Chord>| {
        // ⌫ and ⌘⌫ are the file list's while it has the focus, so the items showing them show no
        // key then (and AppKit matches none), but still work picked.
        let keys = if files && matches!(c, Remove | Delete) { None } else { keys };
        let offer = Command::from(c).offer(ctx);
        let Spec { id, icon, .. } = c.spec();
        // The row menu's words, Delete being beside Remove here as there; title case, as the bar has it.
        let name = c.wording(selected.counted(c), true);
        let item = own(id, &title_case(&name), keys.map_or(Keys::None, Keys::Shown), offer.enabled(), Pick::Torrents(c, ids.clone()), icon);
        let item = saying(item, offer.why());
        // Cancel Check and the like are left out while they don't apply ([`Command::listed_in_bar`]).
        Command::from(c).listed_in_bar(ctx).then_some(item)
    };
    let of = |c: OnTorrents| item(c, c.spec().keys.first().copied());
    let sep = Some(Item::Separator);
    // The row menu's order: what it does to the torrent, where its files are, taking it off the list.
    let items = vec![
        item(commands::toggle(s).unwrap_or(Pause), Some(TOGGLE_KEY)),
        of(Check),
        of(CancelCheck),
        of(CancelMove),
        sep.clone(),
        of(Open),
        of(Reveal),
        of(MoveTo),
        of(Rename),
        sep.clone(),
        of(Remove),
        of(Delete),
    ];
    Menu { name: "Torrent", items: tidy(items.into_iter().flatten().collect()) }
}

/// The palette's item is the front window's: Settings' opens there ([`run`]), as its palette offers
/// something, which it tells the main window (`Phantom::settings_told`).
fn view(s: &Phantom, live: bool, around: Around) -> Menu {
    let shown = s.screen.drawn_columns.borrow();
    let columns = crate::views::columns_menu::wanted(s, &shown);
    let tick = |prefix: &str, c: Column, enabled, checked, pick| Own {
        id: format!("{prefix}-{}", c.id()),
        title: c.title().into(),
        icon: None,
        keys: Keys::None,
        enabled,
        checked,
        pick,
        why: None,
    };
    let sorted = s.table.sort().map(|(c, _)| c.to_owned());
    let sorts = columns.iter().map(|&(c, _)| tick("sort", c, live, sorted.as_deref() == Some(c.id()), Pick::Sort(c))).collect();
    let columns = columns.iter().map(|&(c, on)| tick("column", c, live && *shown != [c], on, Pick::Column(c))).collect();
    Menu {
        name: "View",
        items: vec![
            Item::Submenu { title: "Columns", enabled: live, items: columns },
            Item::Submenu { title: "Sort By", enabled: live, items: sorts },
            Item::Separator,
            app(InApp::ActualSize, &context(s, around)),
            app(InApp::ZoomIn, &context(s, around)),
            app(InApp::ZoomOut, &context(s, around)),
            Item::Separator,
            app(InApp::Palette, &palette_context(s, around)),
        ],
    }
}

/// Where the palette's item is: the main window's context, or with Settings in front, Settings', as
/// it last told.
fn palette_context(s: &Phantom, around: Around) -> Context<'_> {
    match around.front {
        Some(Which::Settings) => {
            let focus = if around.panel { Focus::Panel } else { Focus::List };
            Context { palette: s.settings_told.palette, ..Context::empty(Which::Settings, focus) }
        }
        Some(Which::Main) | None => context(s, around),
    }
}

/// Does what a picked item does, if the menu bar still offers it ([`build`]).
pub fn run(s: &mut Phantom, pick: &Pick, around: Around, tx: &mut Tx) {
    let offered = build(s, around).iter().any(|menu| menu.offers(pick));
    if !offered {
        return;
    }
    match pick {
        Pick::Settings => s.settings.post(|w, _| crate::model::settings::open(w)),
        // In front, Settings opens its own palette.
        Pick::App(InApp::Palette) if around.front == Some(Which::Settings) => s.settings.post(|w, _| {
            if crate::model::palette::opens(w) {
                crate::model::palette::open(w);
            }
        }),
        Pick::App(command) => {
            if *command == InApp::AddFile && around.front != Some(Which::Main) {
                s.window.raise();
            }
            commands::run_in_app(s, *command, tx);
        }
        Pick::CloseWindow if around.panel => crate::platform::menu_bar::close_panel(),
        Pick::CloseWindow if around.front == Some(Which::Settings) => s.settings.post(|w, _| crate::model::settings::close_front(w)),
        Pick::CloseWindow => tx.close_window(),
        Pick::Torrents(command, _) => commands::run_on_torrents(s, *command, tx),
        Pick::Column(c) => {
            let shown = s.screen.drawn_columns.borrow().clone();
            s.prefs.toggle(*c, &shown);
        }
        Pick::Sort(c) => crate::model::sort_by(s, *c),
        Pick::MainWindow => s.window.raise(),
        Pick::Minimize => tx.minimize(),
        Pick::Zoom => tx.toggle_maximized(),
    }
}

impl Menu {
    /// Whether `pick` is one of the menu's, and enabled: Phantom's own, or one of macOS's that's a
    /// pick of Phantom's elsewhere.
    pub fn offers(&self, pick: &Pick) -> bool {
        let elsewhere = self.items.iter().any(|item| match item {
            Item::Standard { enabled, elsewhere: Elsewhere::Pick(p), .. } => *enabled && p == pick,
            Item::System { elsewhere: Elsewhere::Pick(p), .. } => p == pick,
            Item::Standard { .. } | Item::System { .. } | Item::Separator | Item::Own(_) | Item::Submenu { .. } => false,
        });
        elsewhere || self.own().any(|own| own.enabled && own.pick == *pick)
    }

    /// Phantom's own items, its submenus' too.
    pub fn own(&self) -> impl Iterator<Item = &Own> {
        self.items.iter().flat_map(|item| match item {
            Item::Own(own) => std::slice::from_ref(own),
            Item::Submenu { items, .. } => items.as_slice(),
            Item::Separator | Item::Standard { .. } | Item::System { .. } => &[],
        })
    }
}

fn letter(c: char) -> Chord {
    chord(Named::Letter(c), true, false)
}

fn own(id: &str, title: &str, keys: Keys, enabled: bool, pick: Pick, icon: Option<Icon>) -> Item {
    Item::Own(Own { id: id.into(), title: title.into(), icon, keys, enabled, checked: false, pick, why: None })
}

/// `item`, greyed, with `why` as its tip.
fn saying(item: Item, why: Option<Sentence>) -> Item {
    match item {
        Item::Own(own) if !own.enabled => Item::Own(Own { why, ..own }),
        other => other,
    }
}

fn app(command: InApp, ctx: &Context) -> Item {
    let Spec { id, name, keys, icon, .. } = command.spec();
    let offer = Command::from(command).offer(ctx);
    let item =
        own(id, &title_case(name), keys.first().map_or(Keys::None, |k| Keys::Matched(*k)), offer.enabled(), Pick::App(command), icon);
    saying(item, offer.why())
}

/// One of Edit's: where AppKit isn't, its key goes to the window.
fn standard(action: &'static str, title: &str, keys: Chord, enabled: bool, shown: bool) -> Item {
    Item::Standard { action, title: title.into(), keys, enabled, shown, elsewhere: Elsewhere::Key }
}

/// A command's name as menus have it: "Move to…" is "Move To…", "Reveal in Finder" stays, "Remove
/// (keep files)" is "Remove (Keep Files)".
fn title_case(name: &str) -> String {
    let words: Vec<&str> = name.split(' ').collect();
    let cased = words.iter().enumerate().map(|(i, word)| {
        let (open, word) = word.strip_prefix('(').map_or(("", *word), |rest| ("(", rest));
        let small = matches!(word, "a" | "an" | "and" | "in" | "of" | "or" | "the" | "to");
        let mut letters = word.chars();
        match letters.next() {
            // The first word, and the first inside a bracket, are capitalised even when small.
            Some(first) if !small || i == 0 || !open.is_empty() => open.chars().chain(first.to_uppercase()).chain(letters).collect(),
            _ => format!("{open}{word}"),
        }
    });
    cased.collect::<Vec<String>>().join(" ")
}

/// No separator first, last, or next to another: what was between them was left out.
fn tidy(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let after_one = out.last().is_none_or(|i| matches!(i, Item::Separator));
        if !(matches!(item, Item::Separator) && after_one) {
            out.push(item);
        }
    }
    if matches!(out.last(), Some(Item::Separator)) {
        out.pop();
    }
    out
}
