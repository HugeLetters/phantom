//! Styles, as properties: a slot reaches its parent's; every style
//! there is is well formed; a theme reads back what it keeps, and whatever `gui.json`
//! holds reads as a theme with what was reset named; a change rebuilds only the half it changes.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;
use rune_kit::Kit;
use serde_json::{Value as Json, json};

use super::setting::harness::{SAMPLE as SAMPLE_SETTINGS, values_of};
use super::setting::{Kind, Setting, Value};
use super::theme::{Appearance, Looks, SETTING, Stored, StoredHalf, Theme};
use super::*;
use crate::ui::{Blocks, Icon, Mark, MarkData, Tone};

/// A style other than Phantom, with a setting of every kind: it draws its own
/// copy icon, a progress bar that follows its Motion setting, and its App icon follows its Shape.
pub struct Sample;

pub static SAMPLE: Sample = Sample;

static SAMPLE_COPY: rune::Icon = rune::Icon { name: "sample-copy", view: 24.0, body: "" };

/// The key Sample's progress bar draws with, as its Motion setting says.
pub fn sample_bar_key(motion: bool) -> &'static str {
    if motion { "sample-bar-moving" } else { "sample-bar-still" }
}

impl AppStyle for Sample {
    fn app_icon(&self, settings: &Values, _: Appearance) -> &'static str {
        if settings.get("shape") == Some(Value::Choice("round")) { "full-moon" } else { "dark-hour" }
    }
}

impl Style for Sample {
    fn id(&self) -> &'static str {
        "sample"
    }
    fn name(&self) -> &'static str {
        "Sample"
    }
    fn settings(&self) -> &'static [Setting] {
        &SAMPLE_SETTINGS
    }
    fn build(&self, settings: &Values, parent: Parent) -> Built {
        let parent = parent(false);
        let icons = parent.blocks.icons.clone();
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
            tokens,
            blocks: Blocks {
                icons: Rc::new(move |icon| if icon == Icon::Copy { &SAMPLE_COPY } else { icons(icon) }),
                progress_bar: Rc::new(move |_: &Ui, _: &crate::ui::ProgressData| rune::el().key(sample_bar_key(motion))),
                ..parent.blocks
            },
            resolved,
            ..parent
        }
    }
}

/// Sample's Accent until one is picked.
pub const SAMPLE_ACCENT: super::setting::Rgb = super::setting::Rgb::Srgb([0x33, 0x66, 0xff]);

/// A shader that never ends hangs the machine's graphics: each of the `loops` in `shader` counts from 0 to a number, `most`
/// at the highest.
pub(crate) fn every_loop_ends(shader: &str, loops: usize, most: u32) {
    let code: Vec<&str> = shader.lines().map(|l| l.split("//").next().unwrap_or_default().trim()).collect();
    assert!(!code.iter().any(|l| l.contains("while") || l.starts_with("loop")));
    let found: Vec<&str> = code.into_iter().filter(|l| l.contains("for (")).collect();
    assert_eq!(found.len(), loops);
    for l in found {
        let [from, to, step]: [&str; 3] = l.split(';').collect::<Vec<_>>().try_into().expect("three parts");
        let name = from.strip_prefix("for (var ").and_then(|f| f.strip_suffix(" = 0")).expect("from 0");
        let end = to.trim().strip_prefix(&format!("{name} < ")).expect("up to an end");
        let count = end.parse().ok().or_else(|| {
            let line = shader.lines().find(|l| l.starts_with(&format!("const {end}: i32 = ")))?;
            line.trim_end_matches(';').rsplit(' ').next()?.parse::<u32>().ok()
        });
        assert!(count.is_some_and(|n| n <= most), "{l}");
        assert!(step.trim().starts_with(&format!("{name}++) {{")), "{l}");
    }
}

/// A shader put together from several files doesn't run if two of them give something the same name, and what it draws is
/// missing with no more than a line in the log.
pub(crate) fn no_name_is_given_twice(shader: &str) {
    let mut seen = std::collections::HashSet::new();
    for line in shader.lines() {
        let Some(rest) = ["const ", "fn ", "struct ", "var<private> "].iter().find_map(|of| line.strip_prefix(of)) else { continue };
        let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
        assert!(seen.insert(name), "{name} is given twice");
    }
    assert!(!seen.is_empty());
}

/// Rune draws a thing whose shader it doesn't take without it, with no more than a line in the log, and what it takes changes
/// with its version.
pub(crate) fn rune_takes(shader: &str) {
    if let Err(why) = rune_wgsl::parse_and_validate(&format!("{}\n{shader}", rune::ELEMENT_SHADER_PRELUDE_WGSL)) {
        panic!("{why}");
    }
}

#[test]
fn rune_takes_thieves_shader() {
    rune_takes(include_str!("../../../thieves/src/stars.wgsl"));
}

/// Whether `style`'s slot is its own, or its parent's as it was handed in. A style that never asks for its parent
/// draws every slot itself, the kit's plain drawings it takes being its choice; Phantom is the parent, and draws none
/// of another's.
pub(crate) fn draws_its_own<T: ?Sized>(style: &'static dyn AppStyle, slot: fn(&Blocks) -> &Rc<T>) -> bool {
    thread_local!(static LENT: RefCell<Option<Blocks>> = const { RefCell::new(None) });
    fn parent(dark: bool) -> Built {
        let built = phantom::built(dark);
        LENT.set(Some(built.blocks.clone()));
        built
    }
    LENT.set(None);
    let built = style.build(&Values::defaults(style.settings()), parent);
    style.id() != phantom::PHANTOM.id() && LENT.take().is_none_or(|lent| !Rc::ptr_eq(slot(&lent), slot(&built.blocks)))
}

/// A style that extends another, or, with none, what the app hands in, changing what it's told to.
struct Extends(Option<&'static dyn AppStyle>, fn(&mut Built));

impl AppStyle for Extends {}

impl Style for Extends {
    fn id(&self) -> &'static str {
        "extends"
    }
    fn name(&self) -> &'static str {
        "Extends"
    }
    fn settings(&self) -> &'static [Setting] {
        &[]
    }
    fn build(&self, settings: &Values, parent: Parent) -> Built {
        let mut built = self.0.map_or_else(|| parent(true), |style| style.build(settings, parent));
        (self.1)(&mut built);
        built
    }
}

thread_local!(static CALLED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) });

/// A mark's slot, noted as `name`, that draws a live one and leaves the others to its parent's.
fn the_rest_from_the_parent(built: &mut Built, name: &'static str) {
    let parent = built.blocks.mark.clone();
    built.blocks.mark = Rc::new(move |ui, d| {
        CALLED.with_borrow_mut(|c| c.push(name));
        if d.live { rune::el() } else { parent(ui, d) }
    });
}

/// A slot draws as its parent does by calling the slot it was handed: the next style's down, once each, to the
/// app's. What that one draws with is the look's own, its icons here, not the parent's.
#[test]
fn a_slot_draws_as_its_parent_does_down_to_the_apps() {
    static GRANDPARENT: Extends = Extends(None, |b| the_rest_from_the_parent(b, "grandparent"));
    // Leaves its marks alone.
    static PARENT: Extends = Extends(Some(&GRANDPARENT), |b| b.spacing.s1 = 3.0);
    static STYLE: Extends = Extends(Some(&PARENT), |b| {
        the_rest_from_the_parent(b, "style");
        let icons = b.blocks.icons.clone();
        b.blocks.icons = Rc::new(move |icon| {
            CALLED.with_borrow_mut(|c| c.push("its icons"));
            icons(icon)
        });
    });
    let ui = Look::build(&ThemeHalf::defaults(&STYLE)).ui;
    assert_eq!(ui.spacing().s1, 3.0);
    let called = |live| {
        CALLED.take();
        let mark = Mark::Icon { icon: Icon::Warning, size: 14.0 };
        ui.mark(MarkData { key: "sign", mark, tone: Tone::Warning, live });
        CALLED.take()
    };
    assert_eq!(called(true), ["style"]);
    assert_eq!(called(false), ["style", "grandparent", "its icons"]);
}

proptest! {
    /// A block draws with its style half's settings: Sample's progress bar follows its Motion.
    #[test]
    fn a_block_follows_its_theme_halfs_settings(settings in values_of(&SAMPLE_SETTINGS)) {
        let motion = settings.get("pulse") == Some(Value::Toggle(true));
        let look = Rc::new(Look::build(&ThemeHalf { style: &SAMPLE, settings }));
        let view = |look: &Rc<Look>, _: &mut rune::Cx<Rc<Look>>| look.ui.progress_bar(&crate::ui::ProgressData { key: "bar", doing: crate::ui::Doing::Running, words: "", bar: crate::ui::Bar::Fraction(0.5) });
        let mut rt = rune::Runtime::new(look, view, (200.0, 100.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        prop_assert!(rt.find(sample_bar_key(motion)).is_some(), "drawn as Motion {} says", motion);
        prop_assert!(rt.find(sample_bar_key(!motion)).is_none());
    }
}

static PAUSE_OF_THE_STYLE: rune::Icon = rune::Icon { name: "theme-pause", view: 24.0, body: "" };
static RENAME_OF_THE_PARENT: rune::Icon = rune::Icon { name: "parent-rename", view: 24.0, body: "" };

/// A style provides the icon of any command by drawing that `ui::Icon` in its `Blocks::icons`; one it doesn't draw it
/// asks its parent's for. The menus and the palette draw `ui.icon(spec.icon)`, so a command is drawn as its look says.
#[test]
fn a_style_draws_any_commands_icon_and_the_rest_are_its_parents() {
    fn draw(built: &mut Built, icon: Icon, with: &'static rune::Icon) {
        let parent = built.blocks.icons.clone();
        built.blocks.icons = Rc::new(move |i| if i == icon { with } else { parent(i) });
    }
    static PARENT: Extends = Extends(None, |b| draw(b, Icon::Rename, &RENAME_OF_THE_PARENT));
    static STYLE: Extends = Extends(Some(&PARENT), |b| draw(b, Icon::Pause, &PAUSE_OF_THE_STYLE));
    let look = Look::build(&ThemeHalf::defaults(&STYLE));
    let phantoms = crate::style::Look::phantom(true).ui;
    let mut drawn = 0;
    for command in crate::commands::Command::all() {
        let Some(icon) = command.spec().icon else { continue };
        let expected = match icon {
            Icon::Pause => &PAUSE_OF_THE_STYLE,
            Icon::Rename => &RENAME_OF_THE_PARENT,
            other => phantoms.icon(other),
        };
        assert!(std::ptr::eq(look.ui.icon(icon), expected), "{:?}", command.spec().id);
        drawn += 1;
    }
    assert!(drawn > 10, "the commands have icons to draw: {drawn}");
}

/// Every style there is: a unique id, its settings' keys unique and each choice's default one of its choices.
#[test]
fn every_style_is_well_formed() {
    let ids: Vec<_> = styles().iter().map(|t| t.id()).collect();
    for (i, style) in styles().iter().enumerate() {
        assert!(!ids[..i].contains(&style.id()), "{} twice", style.id());
        assert_eq!(find(style.id()).map(|t| t.id()), Some(style.id()));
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
        for half in Appearance::BOTH {
            let icon = look.app_icon(half);
            prop_assert!(m.icon(icon).is_some(), "{}'s App icon {} doesn't ship", look.style.id(), icon);
        }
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
                let built = style.build(&values, phantom::built);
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
            }
            prop_assert_eq!(kept.borrow().len(), kept_before + usize::from(changed));
            if changed {
                let last = kept.borrow().last().cloned();
                prop_assert_eq!(last.as_ref(), Some(looks.theme()));
            }
        }
    }
}
