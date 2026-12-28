//! Styles, as properties: a block resolves whole through style → parent → Phantom; every style
//! there is is well formed; a theme reads back what it keeps, and whatever `gui.json`
//! holds reads as a theme with what was reset named; a change rebuilds only the half it changes.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;
use rune_kit::Kit;
use serde_json::{Value as Json, json};

use super::setting::tests::{SAMPLE as SAMPLE_SETTINGS, values_of};
use super::setting::{Kind, Value};
use super::theme::{Appearance, Looks, SETTING, Stored, StoredHalf, Theme};
use super::*;
use crate::ui::blocks::{Band, Highlight, TabBar};
use crate::ui::{Icon, ProgressBar, StatusDot};

/// A style other than Phantom, with a setting of every kind: it draws its own status dot and
/// copy icon, a progress bar that follows its Motion setting, and its App icon follows its Shape.
pub struct Sample;

pub static SAMPLE: Sample = Sample;

static SAMPLE_COPY: rune::Icon = rune::Icon { name: "sample-copy", view: 24.0, body: "" };

/// The key Sample's progress bar draws with, as its Motion setting says.
pub fn sample_bar_key(motion: bool) -> &'static str {
    if motion { "sample-bar-moving" } else { "sample-bar-still" }
}

impl Style for Sample {
    fn id(&self) -> &'static str {
        "sample"
    }
    fn name(&self) -> &'static str {
        "Sample"
    }
    fn parent(&self) -> Option<&'static dyn Style> {
        Some(&phantom::PHANTOM)
    }
    fn settings(&self) -> &'static [Setting] {
        &SAMPLE_SETTINGS
    }
    fn build(&self, settings: &Values) -> Built {
        let motion = settings.get("pulse") == Some(Value::Toggle(true));
        let tokens = Kit::neutral(false);
        let mut resolved = super::setting::Resolved::default();
        let accent = match settings.get("accent") {
            Some(Value::Color(Some(rgb))) => rgb,
            _ => SAMPLE_ACCENT,
        };
        resolved.set_color("accent", accent);
        Built {
            colors: crate::style::Colors::of(&tokens),
            grounds: Default::default(),
            spacing: crate::style::Spacing::phantom(),
            tokens,
            blocks: BlockOverrides {
                icons: Some(Rc::new(|icon| (icon == Icon::Copy).then_some(&SAMPLE_COPY))),
                progress_bar: Some(Rc::new(move |_: &Ui, _: &crate::ui::ProgressData| rune::el().key(sample_bar_key(motion)))),
                status_dot: Some(StatusDot { draw: Rc::new(|_: &Ui, _| rune::el()), width: 0.0 }),
                ..Default::default()
            },
            screens: Default::default(),
            app_icon: if settings.get("shape") == Some(Value::Choice("round")) { "full-moon" } else { "dark-hour" },
            motion: Default::default(),
            power_saving: Default::default(),
            pane_motion: phantom::PANE_MOTION,
            row_motion: Default::default(),
            resolved,
        }
    }
}

/// Sample's Accent until one is picked.
pub const SAMPLE_ACCENT: super::setting::Rgb = super::setting::Rgb::Srgb([0x33, 0x66, 0xff]);

/// A style in a generated chain: what it draws itself, and its parent.
struct Link {
    blocks: BlockOverrides,
    screens: ScreenOverrides,
    parent: Option<&'static dyn Style>,
}

// SAFETY: a link is leaked by the test case that builds it and only ever reached from that
// case's thread; `Sync` is only for the registry's statics, which never hold a link.
unsafe impl Sync for Link {}

impl Style for Link {
    fn id(&self) -> &'static str {
        "link"
    }
    fn name(&self) -> &'static str {
        "Link"
    }
    fn parent(&self) -> Option<&'static dyn Style> {
        self.parent
    }
    fn settings(&self) -> &'static [Setting] {
        &[]
    }
    fn build(&self, _: &Values) -> Built {
        Built {
            colors: crate::style::Colors::of(&Kit::neutral(false)),
            grounds: Default::default(),
            spacing: crate::style::Spacing::phantom(),
            tokens: Kit::neutral(false),
            blocks: self.blocks.clone(),
            screens: self.screens.clone(),
            app_icon: "phantom",
            motion: Default::default(),
            power_saving: Default::default(),
            pane_motion: phantom::PANE_MOTION,
            row_motion: Default::default(),
            resolved: Default::default(),
        }
    }
}

static ICON_A: rune::Icon = rune::Icon { name: "a", view: 24.0, body: "" };
static ICON_B: rune::Icon = rune::Icon { name: "b", view: 24.0, body: "" };

/// What one link of a chain draws itself: each block or not, and which icons.
#[derive(Clone, Copy, Debug)]
struct Draws {
    bar: bool,
    dot: bool,
    /// The Highlight (a tab is one), the tab bar and the band's free room (#33).
    tabs: (bool, bool, bool),
    /// None, the copy icon, or every icon but the check.
    icons: u8,
    details: bool,
    button: bool,
    toggle: bool,
    backdrop: bool,
}

fn draws() -> impl Strategy<Value = Draws> {
    (any::<bool>(), any::<bool>(), any::<(bool, bool, bool)>(), 0..3u8, any::<bool>(), any::<(bool, bool, bool)>()).prop_map(
        |(bar, dot, tabs, icons, details, (button, toggle, backdrop))| Draws { button, toggle, backdrop, bar, dot, tabs, icons, details },
    )
}

impl Draws {
    /// What the link draws: a closure of its own for each block it draws.
    fn overrides(self) -> (BlockOverrides, ScreenOverrides) {
        let icons: Option<crate::ui::blocks::Icons> = match self.icons {
            0 => None,
            1 => Some(Rc::new(|icon| (icon == Icon::Copy).then_some(&ICON_A))),
            _ => Some(Rc::new(|icon| (icon != Icon::Check).then_some(&ICON_B))),
        };
        let blocks = BlockOverrides {
            keys: None,
            surface: None,
            text: None,
            either: None,
            icons,
            button: self
                .button
                .then(|| Rc::new(|_: &Ui, _: &crate::ui::ButtonData, _: &crate::ui::ButtonWiring| rune::el()) as crate::ui::blocks::Button),
            toggle: self
                .toggle
                .then(|| Rc::new(|_: &Ui, _: &crate::ui::ToggleData, _: &crate::ui::ToggleWiring| rune::el()) as crate::ui::blocks::Toggle),
            progress_bar: self.bar.then(|| Rc::new(|_: &Ui, _: &crate::ui::ProgressData| rune::el()) as ProgressBar),
            speed: self.bar.then(|| Rc::new(|_: &Ui, _: &crate::ui::SpeedData| rune::el()) as crate::ui::speed::DrawSpeed),
            status_dot: self.dot.then(|| StatusDot { draw: Rc::new(|_: &Ui, _| rune::el()), width: 0.0 }),
            warning_sign: self
                .dot
                .then(|| Rc::new(|_: &Ui, _: &crate::ui::warning::WarningData| rune::el()) as crate::ui::warning::DrawWarningSign),
            highlight: self.tabs.0.then(|| {
                Rc::new(|_: &Ui, _: &crate::ui::HighlightData, content: rune::El, _: &crate::ui::HighlightWiring| content) as Highlight
            }),
            tab_bar: self.tabs.1.then(|| Rc::new(|_: &Ui, _: &crate::ui::TabsData, _, _: &crate::ui::TabsWiring| rune::el()) as TabBar),
            band: self.tabs.2.then(|| Rc::new(|_: &Ui, _| rune::el()) as Band),
            field: None,
            backdrop: self.backdrop.then(|| crate::ui::Backdrop {
                draw: Rc::new(|_: &Ui, _: &crate::ui::BackdropData, el: rune::El| el),
                exit: None,
                draws_tips: false,
                header_lines: true,
            }),
            divider: None,
            page_cut: None,
            picture: None,
        };
        let screens = ScreenOverrides {
            details: self.details.then(|| Rc::new(|_: &Phantom, _: &Ui, _: &TorrentInfo, _| rune::el()) as DetailsScreen),
            palette: None,
        };
        (blocks, screens)
    }
}

/// The chain `links` (the style first) ending at Phantom, as styles, and what each link draws.
fn chain(links: &[Draws]) -> (&'static dyn Style, Vec<(BlockOverrides, ScreenOverrides)>) {
    let drawn: Vec<_> = links.iter().map(|d| d.overrides()).collect();
    let mut parent: &'static dyn Style = &phantom::PHANTOM;
    for (blocks, screens) in drawn.iter().rev().cloned() {
        parent = Box::leak(Box::new(Link { blocks, screens, parent: Some(parent) }));
    }
    (parent, drawn)
}

/// That `resolved` is the first link's own along the chain, or, none drawing it, no link's.
fn nearest<T: ?Sized>(resolved: &Rc<T>, own: Vec<Option<&Rc<T>>>) -> bool {
    match own.iter().flatten().next() {
        Some(first) => Rc::ptr_eq(resolved, first),
        None => own.iter().flatten().all(|o| !Rc::ptr_eq(resolved, o)),
    }
}

proptest! {
    /// Each block, each icon and each screen is drawn whole by the first style along the chain
    /// that draws it, else by Phantom.
    #[test]
    fn a_block_resolves_whole_through_style_then_parent_then_phantom(links in proptest::collection::vec(draws(), 0..5)) {
        let (style, drawn) = chain(&links);
        let look = Look::build(&ThemeHalf::defaults(style));
        let blocks = look.ui.blocks();
        prop_assert!(nearest(&blocks.button, drawn.iter().map(|(b, _)| b.button.as_ref()).collect()), "the button");
        prop_assert!(nearest(&blocks.toggle, drawn.iter().map(|(b, _)| b.toggle.as_ref()).collect()), "the toggle");
        prop_assert!(nearest(&blocks.progress_bar, drawn.iter().map(|(b, _)| b.progress_bar.as_ref()).collect()), "the progress bar");
        prop_assert!(nearest(&blocks.speed, drawn.iter().map(|(b, _)| b.speed.as_ref()).collect()), "a speed");
        prop_assert!(nearest(&blocks.status_dot.draw, drawn.iter().map(|(b, _)| b.status_dot.as_ref().map(|d| &d.draw)).collect()), "the status dot");
        prop_assert!(nearest(&blocks.warning_sign, drawn.iter().map(|(b, _)| b.warning_sign.as_ref()).collect()), "the warning sign");
        prop_assert!(nearest(&blocks.highlight, drawn.iter().map(|(b, _)| b.highlight.as_ref()).collect()), "the Highlight");
        prop_assert!(nearest(&blocks.tab_bar, drawn.iter().map(|(b, _)| b.tab_bar.as_ref()).collect()), "the tab bar");
        prop_assert!(nearest(&blocks.band, drawn.iter().map(|(b, _)| b.band.as_ref()).collect()), "the band's free room");
        prop_assert!(nearest(&blocks.backdrop.draw, drawn.iter().map(|(b, _)| b.backdrop.as_ref().map(|b| &b.draw)).collect()), "the Backdrop");
        prop_assert!(nearest(&look.screens.details, drawn.iter().map(|(_, s)| s.details.as_ref()).collect()), "the details pane");
        for icon in <Icon as machine::Every>::every() {
            let expected = drawn.iter().find_map(|(b, _)| b.icons.as_ref().and_then(|f| f(icon))).unwrap_or(phantom::icon(icon));
            prop_assert!(std::ptr::eq(blocks.icon(icon), expected), "{:?}", icon);
        }
    }

    /// A block draws with its style half's settings: Sample's progress bar follows its Motion.
    #[test]
    fn a_block_follows_its_theme_halfs_settings(settings in values_of(&SAMPLE_SETTINGS)) {
        let motion = settings.get("pulse") == Some(Value::Toggle(true));
        let look = Rc::new(Look::build(&ThemeHalf { style: &SAMPLE, settings }));
        let view = |look: &Rc<Look>, _: &mut rune::Cx<Rc<Look>>| look.ui.progress_bar(&crate::ui::ProgressData { key: "bar", status: &proto::Status::Downloading, bar: crate::ui::Bar::Fraction(0.5) });
        let mut rt = rune::Runtime::new(look, view, (200.0, 100.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        prop_assert!(rt.find(sample_bar_key(motion)).is_some(), "drawn as Motion {} says", motion);
        prop_assert!(rt.find(sample_bar_key(!motion)).is_none());
    }
}

static PAUSE_OF_THE_STYLE: rune::Icon = rune::Icon { name: "theme-pause", view: 24.0, body: "" };
static RENAME_OF_THE_PARENT: rune::Icon = rune::Icon { name: "parent-rename", view: 24.0, body: "" };

/// A style provides the icon of any command by drawing that `ui::Icon` in its `BlockOverrides.icons`;
/// a command it doesn't draw has its parent's, then Phantom's. The menus and the palette draw
/// `ui.icon(spec.icon)`, so a command is drawn as its look says.
#[test]
fn a_style_draws_any_commands_icon_and_the_rest_fall_back_to_its_parent_then_phantom() {
    let overriding = |icon: Icon, with: &'static rune::Icon| BlockOverrides {
        icons: Some(Rc::new(move |i| (i == icon).then_some(with))),
        ..Default::default()
    };
    let parent: &'static dyn Style = Box::leak(Box::new(Link {
        blocks: overriding(Icon::Rename, &RENAME_OF_THE_PARENT),
        screens: Default::default(),
        parent: Some(&phantom::PHANTOM),
    }));
    let style: &'static dyn Style = Box::leak(Box::new(Link {
        blocks: overriding(Icon::Pause, &PAUSE_OF_THE_STYLE),
        screens: Default::default(),
        parent: Some(parent),
    }));
    let look = Look::build(&ThemeHalf::defaults(style));
    let mut drawn = 0;
    for command in crate::commands::Command::all() {
        let Some(icon) = command.spec().icon else { continue };
        let expected = match icon {
            Icon::Pause => &PAUSE_OF_THE_STYLE,
            Icon::Rename => &RENAME_OF_THE_PARENT,
            other => phantom::icon(other),
        };
        assert!(std::ptr::eq(look.ui.icon(icon), expected), "{:?}", command.spec().id);
        drawn += 1;
    }
    assert!(drawn > 10, "the commands have icons to draw: {drawn}");
}

/// Every style there is: a unique id, its parent chain ending at Phantom, its settings' keys
/// unique and each choice's default one of its choices.
#[test]
fn every_style_is_well_formed() {
    let ids: Vec<_> = styles().iter().map(|t| t.id()).collect();
    for (i, style) in styles().iter().enumerate() {
        assert!(!ids[..i].contains(&style.id()), "{} twice", style.id());
        assert_eq!(find(style.id()).map(|t| t.id()), Some(style.id()));
        let mut at = *style;
        for _ in 0..styles().len() {
            match at.parent() {
                Some(parent) => at = parent,
                None => break,
            }
        }
        assert_eq!(at.id(), "phantom", "{}'s chain ends at Phantom", style.id());
        let keys: Vec<_> = style.settings().iter().map(|s| s.key).collect();
        for (j, setting) in style.settings().iter().enumerate() {
            assert!(!keys[..j].contains(&setting.key), "{}.{} twice", style.id(), setting.key);
            if let Kind::Choice { choices, default, .. } = setting.kind {
                assert!(choices.iter().any(|c| c.id == default), "{}.{}'s default", style.id(), setting.key);
            }
        }
    }
}

/// Each file a style bundles is a face Rune reads: one it can't is left out in silence.
#[test]
fn every_styles_fonts_load() {
    let mut rt =
        rune::Runtime::new((), |_: &(), _: &mut rune::Cx<()>| rune::el(), (100.0, 100.0), rune::Env { system_dark: true, scale: 1.0 });
    let mut loaded = 0;
    for style in styles().iter().chain(begun()) {
        for (i, file) in style.fonts().iter().enumerate() {
            assert!(!rt.add_font(*file).is_empty(), "{}'s font {i}", style.id());
            loaded += 1;
        }
    }
    assert!(loaded > 0, "a style has some");
}

proptest! {
    /// Every style's App icon, whatever its settings, is one that ships, so Follow style always
    /// shows it.
    #[test]
    fn every_styles_app_icon_ships(look in theme_half()) {
        let m = crate::platform::app_icon::Manifest::load(&crate::platform::app_icon::manifest_dir()).expect("the shipped icons");
        let icon = Look::build(&look).app_icon;
        prop_assert!(m.icon(icon).is_some(), "{}'s App icon {} doesn't ship", look.style.id(), icon);
    }
}

/// Today's look: the fresh theme is Phantom's tokens as they were, rune-kit's neutral kit,
/// light in Light and dark in Dark, its icons and its App icon the bundle's own.
#[test]
fn a_fresh_install_shows_phantom_light_in_light_and_dark_in_dark() {
    let looks = Looks::default();
    for (appearance, dark) in [(Appearance::Light, false), (Appearance::Dark, true)] {
        let look = looks.shown(appearance);
        let shown = looks.theme().get(appearance);
        assert_eq!(shown.style.id(), "phantom");
        assert_eq!(shown.settings.get(phantom::TONE), Some(Value::Choice(if dark { "dark" } else { "light" })));
        assert_eq!(look.ui.tokens().c.page, Kit::neutral(dark).c.page);
        assert_eq!(look.ui.tokens().dark, dark);
    }
    assert_eq!(looks.app_icons(), crate::platform::app_icon::Icons::One { icon: "phantom".into() });
}

/// Every style's resolved tokens, bit for bit, at every combination of its choices (Tone among
/// them, so both Appearances), with its colors following and with each set by hand to a fixed
/// byte pattern: one line per combination in `tokens.golden`, a hash of every token's exact value
/// (`f32`'s `Debug` is its shortest exact form). A change that should move a color reblesses it
/// with `PHANTOM_BLESS=1`; one that shouldn't (P3 storage, #470) leaves it as it is. Linux only:
/// the math goes through the platform's `powf` and `cbrt`, whose last bit may differ on macOS.
#[cfg(target_os = "linux")]
#[test]
fn every_styles_tokens_are_as_they_were() {
    /// FNV-1a: stable across builds, unlike std's hasher.
    fn fnv(text: &str) -> u64 {
        proto::fnv1a(text.as_bytes())
    }
    let mut dump = String::new();
    for style in styles() {
        let mut combos: Vec<Values> = vec![Values::defaults(style.settings())];
        for setting in style.settings() {
            if let Kind::Choice { choices, .. } = setting.kind {
                combos = combos
                    .iter()
                    .flat_map(|v| {
                        choices.iter().map(move |c| {
                            let mut v = v.clone();
                            assert!(v.set(setting.key, Value::Choice(c.id)));
                            v
                        })
                    })
                    .collect();
            }
        }
        for by_hand in [false, true] {
            for values in &combos {
                let mut values = values.clone();
                if by_hand {
                    for (i, setting) in style.settings().iter().enumerate() {
                        if let Kind::Color { .. } = setting.kind {
                            let n = i as u8;
                            let rgb = super::setting::Rgb::Srgb([
                                n.wrapping_mul(37),
                                n.wrapping_mul(91).wrapping_add(40),
                                255 - n.wrapping_mul(13),
                            ]);
                            assert!(values.set(setting.key, Value::Color(Some(rgb))));
                        }
                    }
                }
                let choices: Vec<_> = values.iter().filter(|(s, _)| matches!(s.kind, Kind::Choice { .. })).map(|(_, v)| v).collect();
                let built = style.build(&values);
                let k = &built.tokens;
                let resolved: Vec<_> = style.settings().iter().filter_map(|s| Some((s.key, built.resolved.color(s.key)?.hex()))).collect();
                let tokens = format!(
                    "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {resolved:?} {:?}",
                    k.dark,
                    k.c,
                    k.elevation,
                    k.blend_over,
                    k.forced,
                    k.roles,
                    built.colors,
                    built.resolved.every_warning()
                );
                dump.push_str(&format!("{} {choices:?} by_hand={by_hand} {:016x}\n", style.id(), fnv(&tokens)));
            }
        }
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/style/tokens.golden");
    if std::env::var_os("PHANTOM_BLESS").is_some() {
        std::fs::write(path, &dump).unwrap();
    }
    let golden = std::fs::read_to_string(path).unwrap_or_default();
    assert!(golden == dump, "tokens.golden differs; what it would hold:\n<<<golden\n{dump}golden>>>");
}

/// Any style with any values for its settings.
pub(crate) fn theme_half() -> impl Strategy<Value = ThemeHalf> {
    (0..styles().len()).prop_flat_map(|i| {
        let style = styles()[i];
        values_of(style.settings()).prop_map(move |settings| ThemeHalf { style, settings })
    })
}

/// A settings key: mostly one some style has, sometimes any.
fn key() -> impl Strategy<Value = String> {
    let known: Vec<String> = styles().iter().flat_map(|t| t.settings()).map(|s| s.key.to_owned()).collect();
    prop_oneof![3 => proptest::sample::select(known), 1 => "[a-z]{1,6}"]
}

pub(crate) fn theme() -> impl Strategy<Value = Theme> {
    (theme_half(), theme_half()).prop_map(|(light, dark)| Theme { light, dark })
}

/// JSON of any shape, small.
fn junk() -> impl Strategy<Value = Json> {
    prop_oneof![
        Just(json!(null)),
        any::<bool>().prop_map(Json::Bool),
        any::<i32>().prop_map(|n| json!(n)),
        "[a-z#0-9]{0,8}".prop_map(Json::String),
        Just(json!([])),
        Just(json!({ "x": 1 })),
    ]
}

proptest! {
    #[test]
    fn a_theme_reads_back_what_it_keeps(theme in theme()) {
        let stored: Stored = serde_json::from_value(serde_json::to_value(theme.stored()).unwrap()).unwrap();
        let (read, reset) = Theme::read(&stored);
        prop_assert_eq!(read, theme);
        prop_assert!(reset.is_empty());
    }

    /// Each half is repaired from what a fresh install has for that half: whatever its settings
    /// hold, it reads as its style with each key kept, or, of the wrong kind or missing, as a fresh
    /// install's half has it (its style's default when that half is another style's), an unknown
    /// one dropped, each one not kept named in words; a half naming no style there is reads as a
    /// fresh install's half, named; the other half is as it was.
    #[test]
    fn a_stored_theme_reads_each_half_repaired_from_a_fresh_installs(
        theme in theme(),
        dark in any::<bool>(),
        junk_keys in proptest::collection::btree_map(key(), junk(), 0..4),
        missing in proptest::collection::btree_set(key(), 0..3),
        other_unknown in any::<bool>(),
    ) {
        let (here, there) = if dark { (Appearance::Dark, Appearance::Light) } else { (Appearance::Light, Appearance::Dark) };
        let mut stored = theme.stored();
        let (mine, other) = if dark { (&mut stored.dark, &mut stored.light) } else { (&mut stored.light, &mut stored.dark) };
        for key in &missing {
            mine.settings.remove(key);
        }
        mine.settings.extend(junk_keys.clone());
        if other_unknown {
            *other = StoredHalf { style: "gone".into(), settings: Default::default() };
        }
        let mine = mine.clone();
        let (read, reset) = Theme::read(&stored);
        let style = theme.get(here).style;
        let fresh = Theme::fresh();
        // What a fresh install has for this half, where it's this style.
        let base = |key: &str| match fresh.get(here) {
            look if look.style.id() == style.id() => look.settings.get(key),
            _ => style.settings().iter().find(|s| s.key == key).map(|s| s.kind.default()),
        };
        let read_here = read.get(here);
        prop_assert_eq!(read_here.style.id(), style.id());
        let mut named = Vec::new();
        // A key by the label of the first style with it, else as it is.
        let words = |key: &str| {
            let label = styles().iter().flat_map(|t| t.settings()).find(|s| s.key == key).map_or(key, |s| s.label);
            format!("{label} in {}", here.label())
        };
        for setting in style.settings() {
            let key = setting.key;
            let kept = read_here.settings.get(key);
            match mine.settings.get(key).map(|json| setting.kind.read(json)) {
                Some(Some(value)) => prop_assert_eq!(kept, Some(value), "{} kept", key),
                Some(None) => {
                    prop_assert_eq!(kept, base(key), "{} back to a fresh install's", key);
                    named.push((format!("{SETTING}.{}.{key}", here.key()), words(key)));
                }
                None => prop_assert_eq!(kept, base(key), "{} missing: a fresh install's, unnamed", key),
            }
        }
        for key in mine.settings.keys().filter(|k| style.settings().iter().all(|s| s.key != k.as_str())) {
            named.push((format!("{SETTING}.{}.{key}", here.key()), words(key)));
        }
        if other_unknown {
            prop_assert_eq!(read.get(there), fresh.get(there));
            named.push((format!("{SETTING}.{}", there.key()), format!("Style in {}", there.label())));
        } else {
            prop_assert_eq!(read.get(there), theme.get(there));
        }
        // Each named, and in words, as the settings-reset notice lists them.
        let mut reset: Vec<(String, String)> =
            reset.into_iter().map(|name| { let words = super::theme::reset_label(&name).expect("a name of the preset"); (name, words) }).collect();
        reset.sort();
        named.sort();
        prop_assert_eq!(reset, named);
    }

    /// Setting a half's style half rebuilds that half's look and only it, and keeps the theme;
    /// the same look again rebuilds nothing and keeps nothing. Each half's look is always built
    /// from what the theme holds for it.
    #[test]
    fn a_change_rebuilds_only_the_half_it_changes(start in theme(), changes in proptest::collection::vec((any::<bool>(), theme_half()), 1..8)) {
        let kept = Rc::new(RefCell::new(Vec::new()));
        let mut looks = Looks::new(start, { let kept = kept.clone(); move |p: &Theme| kept.borrow_mut().push(p.clone()) });
        for (dark, look) in changes {
            let appearance = Appearance::of(dark);
            let before = Appearance::BOTH.map(|a| looks.shown(a).clone());
            let changed = *looks.theme().get(appearance) != look;
            let kept_before = kept.borrow().len();
            looks.set(appearance, look.clone());
            prop_assert_eq!(looks.theme().get(appearance), &look);
            for (a, before) in Appearance::BOTH.into_iter().zip(before) {
                let rebuilt = !Rc::ptr_eq(looks.shown(a), &before);
                prop_assert_eq!(rebuilt, changed && a == appearance, "{:?} rebuilt", a);
                let (shown, built) = (looks.shown(a), Look::build(looks.theme().get(a)));
                prop_assert_eq!(shown.ui.tokens().c.page, built.ui.tokens().c.page, "{:?} drawn from what the preset holds", a);
                prop_assert_eq!(shown.ui.tokens().dark, built.ui.tokens().dark);
                prop_assert_eq!(shown.app_icon, built.app_icon);
            }
            prop_assert_eq!(kept.borrow().len(), kept_before + usize::from(changed));
            if changed {
                let last = kept.borrow().last().cloned();
                prop_assert_eq!(last.as_ref(), Some(looks.theme()));
            }
        }
    }
}
