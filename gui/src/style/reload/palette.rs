//! The colors one of the two styles is drawn in: [`super::shades`]' table, worked out by [`super::rule`] for the Tone and the two
//! colors a person picked. It's a value, worked out once for a change of settings: the look is built with one, and its blocks
//! hand it to all that draws, the shaders too. So two looks in other colors can be alive at once.
//!
//! With nothing picked and Tone Dark it's the table's dark column, byte for byte.

use std::fmt::Write;

use rune::{Color, ShaderUniforms};

use super::rule::{self, Hex, Picks};
use super::shades::{self, Controls, Foam, Gauge, Modal, Plunge, Role, Shade, Shares, Skin};
use kit::style::oklab::{contrast, over};
use kit::style::setting::{Choice, Kind, Resolved, Rgb, Setting, Show, Value, Values};

/// Which of the two styles it is ([`super::Reload`]). They share every shape: only these colors and the scenery differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Blue, under water.
    FullMoon,
    /// Green, under the moon.
    DarkHour,
}

/// Light or Dark.
pub const TONE: &str = "tone";
pub const LIGHT: &str = "light";
pub const DARK: &str = "dark";
/// The color all but the errors come from, and the one beside it.
pub const PRIMARY: &str = "primary";
pub const SECONDARY: &str = "secondary";
/// What it gives Phantom's own App icon, among the colors it came to, as those go by the Tone too: the tile, the ghost, the eyes.
pub const GHOST: [&str; 3] = ["ghost-tile", "ghost", "ghost-eyes"];

pub const TONE_SETTING: Setting = Setting::new(
    TONE,
    "Tone",
    Kind::Choice {
        choices: &[Choice { id: LIGHT, label: "Light" }, Choice { id: DARK, label: "Dark" }],
        default: DARK,
        show: Show::Segments,
    },
)
.with_keywords(&["theme", "appearance", "colors", "dark", "light", "mode", "night", "day"]);
pub const PRIMARY_SETTING: Setting =
    Setting::new(PRIMARY, "Primary color", Kind::Color { follows: None }).with_keywords(&["accent", "main", "color", "blue", "green"]);
pub const SECONDARY_SETTING: Setting = Setting::new(SECONDARY, "Secondary color", Kind::Color { follows: Some(PRIMARY) })
    .with_keywords(&["accent", "second", "color", "edge"]);

/// What the secondary color, set by hand, is told against: how much contrast the edge of a control's shadow needs.
const SEEN: f64 = 3.0;

#[derive(Debug, PartialEq)]
pub struct Palette {
    pub look: Look,
    pub light: bool,
    pub skin: Skin,
    pub gauge: Gauge,
    pub controls: Controls,
    pub modal: Modal,
    pub plunge: Plunge,
    pub foam: Foam,
    pub shares: Shares,
    /// The scene's, as its shader is given them.
    scene: Vec<f32>,
    /// What Settings shows of the two picked.
    pub resolved: Resolved,
}

/// The color setting `key` set by hand.
fn picked(settings: &Values, key: &str) -> Option<Rgb> {
    match settings.get(key) {
        Some(Value::Color(rgb)) => rgb,
        _ => None,
    }
}

fn hex(rgb: Rgb) -> Hex {
    rgb.srgb().into_iter().fold(0, |hex, byte| hex << 8 | u32::from(byte))
}

/// What each shade of the table becomes.
struct Turned {
    look: Look,
    light: bool,
    picks: Picks,
    shares: Shares,
}

impl Turned {
    fn role(&self, role: Role, was: Hex, on: impl FnOnce(shades::On) -> [f64; 2]) -> Hex {
        let picks = &self.picks;
        match role {
            Role::Main => picks.main(was),
            Role::Scenic if self.light => picks.vivid(picks.main(was)),
            Role::Scenic => picks.main(was),
            Role::Written if self.light => picks.calmed(picks.main(was)),
            Role::Written => picks.main(was),
            Role::Through(as_this) => picks.through(was, self.opaque(as_this)),
            Role::Itself => picks.button(),
            Role::Pressed => picks.button_pressed(was),
            Role::Second => picks.second(was),
            Role::Between => picks.between(was),
            Role::Warns(ground) => {
                let [then, now] = on(ground);
                rule::warns(was, then, now)
            }
        }
    }

    /// How opaque a panel or a card is.
    fn opaque(&self, on: shades::On) -> f64 {
        f64::from(if on == shades::On::Card { self.shares.card } else { self.shares.pane })
    }

    /// `shade`, which another look's table may have no value for: nothing draws it then.
    fn shade(&self, shade: &Shade) -> Hex {
        let Some(was) = shade.of(self.look, self.light) else { return 0 };
        self.role(shade.role, was, |ground| {
            let ground = ground.shade();
            // One that lets the scenery through is the lightest over white: that's what it keeps.
            let light = |hex| match ground.role {
                Role::Through(as_this) => rule::light_over_white(hex, self.opaque(as_this)),
                _ => rule::light(hex),
            };
            [ground.of(self.look, self.light).unwrap_or(0), self.shade(ground)].map(light)
        })
    }
}

impl Palette {
    /// `look`'s as `settings` have it.
    pub fn from_settings(look: Look, settings: &Values) -> Palette {
        let light = settings.get(TONE) == Some(Value::Choice(LIGHT));
        Palette::new(look, light, picked(settings, PRIMARY), picked(settings, SECONDARY))
    }

    /// `look`'s with `primary` and `secondary` picked, each if it is.
    pub fn new(look: Look, light: bool, primary: Option<Rgb>, secondary: Option<Rgb>) -> Palette {
        let todays = shades::todays(look);
        let set = Picks::new(todays, light, primary.map(hex), secondary.map(hex));
        // By day it's drawn as it's picked: it's an edge of what's dark there, and a shadow where it shows.
        let picks = if light { set } else { set.with_second(rule::seen(set.second)) };
        let shares = shades::shares(look, light);
        let turned = Turned { look, light, picks, shares };
        let of = |shade: &'static Shade| Color::srgb(turned.shade(shade));
        let mut p = Palette {
            look,
            light,
            skin: Skin::new(of),
            gauge: Gauge::new(of),
            controls: Controls::new(of),
            modal: Modal::new(of),
            plunge: Plunge::new(of),
            foam: Foam::new(of),
            shares,
            scene: Vec::new(),
            resolved: Resolved::default(),
        };
        p.step(&turned);
        p.shares.lit = p.lit(shares.lit, [Skin::light, Gauge::failing].map(|was| was.of(look, light).map(Color::srgb)));
        // A color past sRGB is drawn as it is where it's itself.
        if let Some(rgb) = primary.filter(|rgb| picks.button() == hex(*rgb)) {
            p.controls.round = rgb.color();
        }
        if let Some(rgb) = secondary.filter(|rgb| picks.second == hex(*rgb)) {
            p.skin.edge = rgb.color();
        }
        let scene = shades::scene(look).iter().flat_map(|tint| tint.shades.iter().map(|tones| (tint.role, tones[usize::from(light)])));
        // Below 2^24, so a float holds each as it is.
        p.scene = scene.map(|(role, was)| turned.role(role, was, |_| [0.0; 2]) as f32).collect();
        p.resolved = resolved(&p, &set, primary, secondary);
        p
    }

    /// What isn't one shade or another but the first that shows: the bar of what's chosen, a round button's icon, and what
    /// comes out from under a control.
    fn step(&mut self, Turned { look, light, picks, .. }: &Turned) {
        let bytes = |color: Color| hex(Rgb::of(color));
        let c = &mut self.controls;
        let dark = if *light { self.skin.ink } else { c.on_chosen };
        c.glyph = Color::srgb(rule::onto(bytes(c.round), [bytes(c.glyph), bytes(dark)], 3.0));
        if *light {
            c.shadow = Color::srgb(rule::onto(bytes(self.skin.panel), [bytes(c.shadow), bytes(self.skin.accent)], 3.0));
            return;
        }
        // A white bar before an edge nearly as white would be one with it.
        if rule::is_one(picks.second, bytes(self.skin.bar)) {
            let [bar, pressed] = shades::bright(*look).map(|shade| Color::srgb(picks.main(shade)));
            (self.skin.bar, c.chosen, c.chosen_pressed) = (bar, bar, pressed);
        }
        if picks.second != picks.todays[1] {
            let white = shades::white(*look);
            let clears = rule::clears(picks.second, bytes(c.brick));
            c.shadow_destructive = Color::srgb(if clears { picks.second } else { picks.main(white) });
        }
    }

    /// How strong the light under the pointer is, `most` in `todays`, the table's own light and the ink of what fails on it. A shade as
    /// light as the table's may be lighter where it's mixed with what's under it: then it's fainter, so what's on it reads as well.
    fn lit(&self, most: f32, todays: [Option<Color>; 2]) -> f32 {
        let limit = self.shares.limit;
        let ground = Color { r: limit, g: limit, b: limit, a: 1.0 };
        let now = [self.skin.light, self.gauge.failing];
        let then = [0, 1].map(|i| todays[i].unwrap_or(now[i]));
        // It fades along the row, and two lights mix differently at each strength.
        let holds = |much: f32| {
            [0.3, 0.42, 0.5, 0.75, 1.0].into_iter().all(|part| {
                let on = |[light, _]: [Color; 2], much: f32| over(light.alpha(much * part), ground);
                let (is, was) = (on(now, much), on(then, most));
                let as_light = if self.light { is.luminance() >= was.luminance() } else { is.luminance() <= was.luminance() };
                as_light && contrast(now[1], is) >= contrast(then[1], was)
            })
        };
        // In whole hundredths.
        (0..).map(|less| most - less as f32 / 100.0).find(|much| *much <= 0.0 || holds(*much)).unwrap_or(0.0).max(0.0)
    }

    /// How opaque the light is on a column's title, `much` with nothing picked: as much fainter as under the pointer ([`Self::lit`]).
    pub fn boxed(&self, much: f32) -> f32 {
        much * self.shares.lit / shades::shares(self.look, self.light).lit
    }

    /// `to` with the scene's colors after what it has.
    pub fn given(&self, to: ShaderUniforms) -> ShaderUniforms {
        self.scene.iter().fold(to, |to, color| to.f32(*color))
    }
}

/// Where the shader of `look`'s scene finds each of its colors, if `before` values come first.
pub fn places(look: Look, before: usize) -> String {
    let (mut code, mut at) = (String::new(), before);
    for tint in shades::scene(look) {
        writeln!(code, "const {}: u32 = {at}u;", tint.name).expect("a string takes it");
        at += tint.shades.len();
    }
    code
}

/// What each of the two comes to, and what's told of one set by hand that isn't drawn as it is.
fn resolved(p: &Palette, set: &Picks, primary: Option<Rgb>, secondary: Option<Rgb>) -> Resolved {
    let mut resolved = Resolved::default();
    let srgb = |hex: Hex| Rgb::of(Color::srgb(hex));
    resolved.set_color(PRIMARY, primary.unwrap_or_else(|| srgb(set.main)));
    resolved.set_color(SECONDARY, secondary.unwrap_or_else(|| srgb(set.second)));
    // By night a lit ghost on a dark tile; by day a dark one on a bright tile, as Memento Mori's figure is before its sky.
    let s = &p.skin;
    let ghost = if p.light { [s.light, s.ink, s.panel] } else { [s.panel, s.light, s.deep] };
    for (key, color) in GHOST.into_iter().zip(ghost) {
        resolved.set_color(key, Rgb::of(color));
    }
    let button = set.button();
    if button != set.main {
        let [too, drawn] = if rule::light(button) > rule::light(set.main) { ["dark", "lighter"] } else { ["light", "darker"] };
        resolved.warn(PRIMARY, too_far(too, drawn));
    }
    let ratio = rule::contrast(set.second, hex(Rgb::of(p.skin.panel)));
    if secondary.is_some() && ratio < SEEN {
        // One decimal, rounded down, so a pair just short never reads as enough.
        resolved.warn(SECONDARY, hard_to_see((ratio * 10.0).floor() / 10.0, p.light));
    }
    resolved.make_room(PRIMARY, too_far("light", "lighter"));
    resolved.make_room(SECONDARY, hard_to_see(0.0, p.light));
    resolved
}

fn too_far(too: &str, drawn: &str) -> String {
    format!("Too {too} for a row's buttons: they're {drawn}.")
}

fn hard_to_see(ratio: f64, light: bool) -> String {
    let instead = if light { "Shadows are in the primary color." } else { "It's drawn lighter." };
    format!("Hard to see on a panel: {ratio:.1}:1 (needs {SEEN}:1). {instead}")
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::BOTH;
    use super::super::rule::is_one;
    use super::super::{columns, dark_hour, divider, full_moon};
    use super::*;
    use kit::style::oklab::oklch;

    /// What each group's colors are called, and are.
    fn each(p: &Palette) -> Vec<(String, Color)> {
        let groups = [p.skin.each(), p.gauge.each(), p.controls.each(), p.modal.each(), p.plunge.each(), p.foam.each()];
        groups.into_iter().flatten().map(|(name, color)| (name.to_owned(), color)).collect()
    }

    fn rgb(hex: Hex) -> Rgb {
        Rgb::Srgb([16, 8, 0].map(|by| (hex >> by) as u8))
    }

    fn bytes(color: Color) -> Hex {
        hex(Rgb::of(color))
    }

    pub const LOOKS: [Look; 2] = [Look::FullMoon, Look::DarkHour];

    /// Nothing picked and Tone Dark is the style as it was before either could be: `todays.golden` has every color it was in, by
    /// name, each look's.
    #[test]
    fn with_nothing_picked_every_color_is_todays() {
        let todays = include_str!("todays.golden");
        for (look, style) in LOOKS.into_iter().zip(BOTH) {
            let p = Palette::from_settings(look, &Values::defaults(kit::style::Style::settings(style)));
            assert_eq!(p, Palette::new(look, false, None, None), "{style}");
            let mut now = each(&p);
            let mut scene = p.scene.iter();
            for tint in shades::scene(look) {
                now.extend(
                    (0..tint.shades.len()).map(|i| (format!("{}.{i}", tint.name), Color::srgb(*scene.next().expect("it's given") as u32))),
                );
            }
            let mut told = 0;
            for line in todays.lines() {
                let [name, full_moon, dark_hour] = line.split(' ').collect::<Vec<_>>().try_into().expect("three words");
                let was = [full_moon, dark_hour][look as usize];
                if was == "-" {
                    continue;
                }
                told += 1;
                let (_, is) = now.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}"));
                assert_eq!(format!("#{:06x}", bytes(*is)), was, "{style}'s {name}");
            }
            let drawn = now
                .iter()
                .filter(|(name, _)| look == Look::FullMoon && name != "modal.lit" || look == Look::DarkHour && !name.starts_with("foam."));
            assert_eq!(told, drawn.count(), "{style}: the golden file has all of them");
        }
    }

    /// Picking the very colors they are changes nothing either, in both Tones.
    #[test]
    fn todays_colors_picked_by_hand_are_todays() {
        for (look, light) in every() {
            let [main, second] = shades::todays(look).map(rgb);
            let (none, both) = (Palette::new(look, light, None, None), Palette::new(look, light, Some(main), Some(second)));
            assert_eq!(each(&none), each(&both), "{look:?}, light: {light}");
            assert_eq!(none.scene, both.scene);
        }
    }

    fn every() -> impl Iterator<Item = (Look, bool)> {
        LOOKS.into_iter().flat_map(|look| [(look, false), (look, true)])
    }

    fn gray(light: f32) -> Color {
        Color { r: light, g: light, b: light, a: 1.0 }
    }

    /// The most light that's under a list, its veil over it; by day the least. A color's contrast depends on its light alone.
    pub fn under_the_list(p: &Palette) -> Color {
        gray(match (p.look, p.light) {
            // Even pure white gets no nearer to the limit, once the veil in `night.wgsl` has dimmed it.
            (Look::DarkHour, false) => 0.0545,
            _ => p.shares.limit,
        })
    }

    /// What's read or seen on what, and how much contrast it needs: small text 4.5:1 on every ground of its look, whatever is
    /// behind the pane's last few percent or a card's fifth, and the parts of the controls 3:1.
    fn pairs(p: &Palette) -> Vec<(String, Color, Color, f32)> {
        type Of = Vec<(&'static str, Color)>;
        macro_rules! of {
            ($group:ident: $($name:ident)*) => { vec![$((stringify!($name), p.$group.$name)),*] };
        }
        let mut all = Vec::new();
        let mut add = |needs: f32, inks: Of, grounds: &[(&'static str, Color)]| {
            for ((ink, color), (ground, on)) in inks.into_iter().flat_map(|ink| grounds.iter().map(move |ground| (ink, *ground))) {
                all.push((format!("{ink} on {ground}"), color, on, needs));
            }
        };
        let (s, c, m) = (&p.skin, &p.controls, &p.modal);
        // By night anything may be behind them. By day nothing is darker than a shard of glass in deep water, or a feather; and a
        // pane has the bar of what's chosen behind it.
        let darkest = match (p.light, p.look) {
            (false, _) => Color::BLACK,
            (true, Look::FullMoon) => gray(0.15),
            (true, Look::DarkHour) => gray(0.02),
        };
        let behind =
            |color: Color, opaque: f32, ends: [Color; 2]| ends.map(|end| ("it with the scenery through", over(color.alpha(opaque), end)));
        let list = ("the list", under_the_list(p));
        let panes = behind(s.panel, p.shares.pane, [if p.light { s.bar } else { Color::BLACK }, Color::WHITE]);
        let cards = behind(s.card, p.shares.card, [darkest, Color::WHITE]);
        let floats = [("slab", m.slab), ("slip", m.slip)];

        let read = [of!(skin: ink name muted danger warning success), of!(gauge: failing)].concat();
        add(4.5, read, &[[("panel", s.panel), ("deep", s.deep), list].as_slice(), &panes].concat());
        add(4.5, [of!(skin: strip_ink warning), of!(gauge: failing)].concat(), &[("strip", s.strip)]);
        // A notice's line, and a name under the pointer.
        add(4.5, of!(skin: strip_ink), &[("panel", s.panel), list]);
        // The title the list is sorted by, white by night, on its triangle; and any title on the box on it. The triangle need
        // only be seen, not read.
        let boxes = [columns::POINTED, columns::PRESSED, columns::DRAGGED]
            .map(|much| ("a title's box", over(s.light.alpha(p.boxed(much)), list.1)));
        add(4.5, of!(skin: ink), &[("sorted", s.sorted)]);
        add(4.5, of!(skin: ink), &boxes);
        add(1.95, of!(skin: sorted), &[list]);
        add(3.0, vec![("the pane's grip", over(divider::ink(p).alpha(divider::REST), list.1))], &[list]);
        // A modal's texts lie partly on its slabs, a notice's too, and a menu's on the one under the pointer. Only buttons lie on
        // the brick one, and words that say an error are in a tooltip or a sheet's row, clear of any slab.
        add(4.5, of!(skin: ink name muted warning success), &floats);
        // A notice's line, and its sign where it went wrong.
        add(4.5, of!(skin: strip_ink), &floats[..1]);
        add(3.0, of!(gauge: failing_mark), &floats[..1]);
        add(4.5, of!(skin: danger), &floats[1..]);
        add(4.5, of!(skin: on_bar word_on_bar), &[("bar", s.bar)]);
        add(4.5, of!(skin: ink muted danger warning success), &cards);
        add(3.0, of!(controls: edge unlit chosen shadow_destructive), &cards);
        add(3.0, if p.light { of!(controls: brick) } else { of!(controls: brick_edge) }, &cards);
        add(3.0, of!(controls: shadow), &[("panel", s.panel)]);
        add(4.5, of!(controls: label muted), &[("pill", c.pill), ("pill_pressed", c.pill_pressed)]);
        add(4.5, of!(controls: on_chosen), &[("chosen", c.chosen), ("chosen_pressed", c.chosen_pressed), ("unlit", c.unlit)]);
        add(4.5, of!(controls: on_brick), &[("brick", c.brick), ("brick_pressed", c.brick_pressed)]);
        add(4.5, of!(controls: on_warns), &[("warns", c.warns), ("warns_pressed", c.warns_pressed)]);
        add(4.5, of!(controls: on_fails), &[("fails", c.fails), ("fails_pressed", c.fails_pressed)]);
        // An icon, and what sets an outline off from the scenery.
        add(3.0, of!(controls: glyph), &[("round", c.round), ("round_pressed", c.round_pressed)]);
        add(3.0, of!(controls: glyph_on_bar), &[("on_chosen", c.on_chosen), ("on_row_pressed", c.on_row_pressed)]);
        add(3.0, of!(controls: unlit edge_on_scenery wrong), &[("pill", c.pill)]);
        add(3.0, of!(controls: chosen outline), &[("deep", s.deep)]);
        // Settings' round buttons: under an App icon they're on its sheet or the strip of what's in use, where a sign, read on
        // its pill, tells the button and not its edge; and one in use on the white bar is dark. The tight ring and a changed
        // color's white frame are told from the dark hairline by them.
        add(3.0, of!(controls: edge chosen outline), &[("panel", s.panel)]);
        add(3.0, of!(controls: chosen outline), &[("strip", s.strip)]);
        add(3.0, of!(controls: edge chosen outline), &[("pill", c.pill)]);
        add(3.0, of!(controls: outline), &cards);
        add(3.0, of!(controls: on_chosen), &[("bar", s.bar)]);
        if p.light {
            // Not a white trough's own: by night a bar's dark is told by the line round it.
            add(3.0, of!(gauge: live finished paused failed rim), &[("trough", p.gauge.dark)]);
            add(3.0, of!(skin: bar), &[list]);
        }
        all
    }

    fn reads(p: &Palette, what: &str) {
        for (pair, ink, ground, needs) in pairs(p) {
            let ratio = contrast(ink, ground);
            assert!(ratio >= needs, "{:?}, light: {}, {what}: {pair} is {ratio:.2}:1 of {needs}", p.look, p.light);
        }
    }

    /// The sRGB color at `hue` so light and so strong, 0 to 1 of what there can be.
    fn pick(hue: usize, lightness: f32, strong: f32) -> Rgb {
        let mut chroma = 0.0;
        while kit::style::oklab::fits_srgb(rune::oklch(lightness, chroma + 0.004, hue as f32)) && chroma < 0.4 {
            chroma += 0.004;
        }
        Rgb::Srgb(Rgb::of(rune::oklch(lightness, chroma * strong, hue as f32)).srgb())
    }

    #[test]
    fn everything_reads_with_nothing_picked() {
        for (look, light) in every() {
            reads(&Palette::new(look, light, None, None), "nothing picked");
        }
    }

    /// Every hue, pale and dark, weak and strong.
    #[test]
    fn everything_reads_whatever_the_primary_color() {
        for (look, light) in every() {
            for hue in (0..360).step_by(12) {
                for (lightness, strong) in [(0.25, 1.0), (0.25, 0.15), (0.45, 0.4), (0.65, 1.0), (0.65, 0.15), (0.8, 0.7), (0.93, 1.0)] {
                    let main = pick(hue, lightness, strong);
                    reads(&Palette::new(look, light, Some(main), None), &main.hex());
                }
            }
        }
    }

    #[test]
    fn everything_reads_whatever_the_secondary_color() {
        for (look, light) in every() {
            for (main, by) in [(None, 20), (Some(0xffcc00), 45), (Some(0xe01e2c), 45), (Some(0x9a4dff), 45)] {
                for hue in (0..360).step_by(by) {
                    for (lightness, strong) in [(0.1, 1.0), (0.45, 1.0), (0.65, 0.4), (0.93, 1.0), (0.97, 0.1)] {
                        let second = pick(hue, lightness, strong);
                        let what = format!("{} beside {main:x?}", second.hex());
                        reads(&Palette::new(look, light, main.map(rgb), Some(second)), &what);
                    }
                }
            }
        }
    }

    /// The secondary color follows the primary one until it's set by hand, and again once that's undone.
    #[test]
    fn the_secondary_color_follows_until_its_set_by_hand() {
        for (look, style) in LOOKS.into_iter().zip(BOTH) {
            let shown = |settings: &Values| {
                let resolved = Palette::from_settings(look, settings).resolved;
                [PRIMARY, SECONDARY].map(|key| resolved.color(key).expect("it comes to something").hex())
            };
            let mut settings = Values::defaults(kit::style::Style::settings(style));
            let todays = shades::todays(look).map(|c| format!("#{c:06x}"));
            assert_eq!(shown(&settings), todays, "{style}");
            let mut set = |key: &str, to: Option<Hex>| {
                assert!(settings.set(key, Value::Color(to.map(rgb))));
                settings.clone()
            };
            let [main, followed] = shown(&set(PRIMARY, Some(0x9a4dff)));
            assert_eq!(main, "#9a4dff");
            assert_ne!(followed, todays[1]);
            assert_eq!(shown(&set(SECONDARY, Some(0x20c080))), [main.as_str(), "#20c080"]);
            let [_, stays] = shown(&set(PRIMARY, Some(0xe07010)));
            assert_eq!(stays, "#20c080", "{style}: set by hand, it stays");
            set(PRIMARY, Some(0x9a4dff));
            assert_eq!(shown(&set(SECONDARY, None))[1], followed, "{style}: it follows again");
            assert_eq!(shown(&set(PRIMARY, None)), todays);
        }
    }

    /// The hue it has is as far from the primary's as Dark Hour's own two are, whatever that is, and a gray has the look's own.
    #[test]
    fn the_secondary_color_that_follows_is_another_hue() {
        for look in LOOKS {
            for hue in (0..360).step_by(5) {
                let main = pick(hue, 0.6, 1.0);
                let resolved = Palette::new(look, false, Some(main), None).resolved;
                let [(.., a), (.., b)] = [main, resolved.color(SECONDARY).expect("it's worked out")].map(|c| oklch(c.color()));
                let apart = (a - b + 180.0).rem_euclid(360.0) - 180.0;
                assert!(apart.abs() > 50.0, "{look:?}: {} is {apart:.0}° from it", main.hex());
            }
            let resolved = Palette::new(look, false, Some(rgb(0x808080)), None).resolved;
            assert_eq!(resolved.color(SECONDARY), Some(rgb(shades::todays(look)[1])));
        }
    }

    /// The primary color never turns the light on or off, however light it is.
    #[test]
    fn only_the_tone_makes_it_light() {
        for (look, style) in LOOKS.into_iter().zip(BOTH) {
            let mut settings = Values::defaults(kit::style::Style::settings(style));
            for (tone, light) in [(None, false), (Some(LIGHT), true), (Some(DARK), false)] {
                if let Some(tone) = tone {
                    assert!(settings.set(TONE, Value::Choice(tone)));
                }
                for main in [None, Some(0xfff4c0), Some(0x101018)] {
                    assert!(settings.set(PRIMARY, Value::Color(main.map(rgb))));
                    let p = Palette::from_settings(look, &settings);
                    let [ground, ink] = [p.skin.panel, p.skin.ink].map(|c| c.luminance());
                    assert_eq!((p.light, ground > ink), (light, light), "{style}, {tone:?}, {main:x?}");
                }
            }
        }
    }

    /// What went wrong, needs attention or goes to the Trash keeps its hue, whatever is picked.
    #[test]
    fn errors_keep_their_hue() {
        for (look, light) in every() {
            let warns = |p: &Palette| {
                let (s, g, c, m) = (p.skin, p.gauge, p.controls, p.modal);
                [
                    s.danger,
                    s.warning,
                    g.failed,
                    g.failing,
                    g.failing_mark,
                    c.brick,
                    c.brick_pressed,
                    c.brick_edge,
                    c.warns,
                    c.fails,
                    c.wrong,
                    m.brick,
                    m.mark_brick,
                ]
            };
            let todays = warns(&Palette::new(look, light, None, None));
            for main in [0x20a040, 0x1060f0, 0xd01020, 0xffd000, 0x808080, 0xf0f0f0] {
                for (was, is) in todays.into_iter().zip(warns(&Palette::new(look, light, Some(rgb(main)), None))) {
                    let ((l0, c0, h0), (l, c, h)) = (oklch(was), oklch(is));
                    let turned = ((h - h0 + 180.0).rem_euclid(360.0) - 180.0).abs();
                    assert!(turned < 3.0 && (l - l0).abs() < 0.03 && (c - c0).abs() < 0.03, "{look:?}, {main:06x}: {was:?} is {is:?}");
                }
            }
        }
    }

    /// The bar of what's chosen isn't lost in an edge as white as it.
    #[test]
    fn a_white_bar_steps_back_from_a_secondary_color_nearly_white() {
        for look in LOOKS {
            let bar = |second| Palette::new(look, false, None, Some(rgb(second))).skin.bar;
            let [white, stepped] = [bar(0x20c0ff), bar(0xfafafa)];
            assert_eq!(white, Palette::new(look, false, None, None).skin.bar);
            assert!(!is_one(0xfafafa, bytes(stepped)), "{look:?}: {stepped:?}");
        }
    }

    /// What isn't drawn as it's picked is said under its swatch, and nothing is until something is picked.
    #[test]
    fn a_pick_that_cant_be_drawn_as_it_is_has_a_warning() {
        for (look, light) in every() {
            let told = |main: Option<Hex>, second: Option<Hex>| {
                let resolved = Palette::new(look, light, main.map(rgb), second.map(rgb)).resolved;
                for key in [PRIMARY, SECONDARY] {
                    assert!(resolved.warnings(key).iter().all(|w| resolved.room(key).iter().any(|room| room.len() >= w.len())));
                }
                [PRIMARY, SECONDARY].map(|key| resolved.warnings(key).join(" "))
            };
            assert_eq!(told(None, None), ["", ""]);
            assert_eq!(told(Some(0x9a4dff), None), ["", ""], "what follows says nothing");
            assert_eq!(told(Some(0x101018), None)[0], "Too dark for a row's buttons: they're lighter.");
            assert_eq!(told(Some(0xffffff), None)[0], "Too light for a row's buttons: they're darker.");
            let sinks = if light { 0xfff0a0 } else { 0x101018 };
            assert!(told(None, Some(sinks))[1].starts_with("Hard to see on a panel: 1."), "{:?}", told(None, Some(sinks)));
        }
    }

    /// A color past sRGB is drawn as it is where it's itself; its shades come from the nearest in sRGB.
    #[test]
    fn a_color_past_srgb_stays_itself() {
        let green = Rgb::display_p3([0.1, 0.8, 0.2]).expect("a color");
        assert!(!green.fits_srgb());
        let p = Palette::new(Look::FullMoon, false, Some(green), None);
        assert_eq!((p.controls.round, p.resolved.color(PRIMARY)), (green.color(), Some(green)));
        let p = Palette::new(Look::FullMoon, false, None, Some(green));
        assert_eq!((p.skin.edge, p.resolved.color(SECONDARY)), (green.color(), Some(green)));
    }

    /// The scene's colors and what's before them fit in what Rune gives a shader.
    #[test]
    fn the_shaders_have_room_for_every_color() {
        for (look, light) in every() {
            let p = Palette::new(look, light, None, None);
            let before = [full_moon::BEFORE, dark_hour::BEFORE][look as usize];
            assert!(p.scene.len() + before <= 64, "{look:?}");
        }
    }
}
