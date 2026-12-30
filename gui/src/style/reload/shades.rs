//! Every color of Persona 3 Reload's two styles, as data: what each is for, how it goes with the two a person picks
//! ([`Role`]), and what it is while nothing is picked. Nothing else here has a color of its own: [`super::palette`] works
//! these out for what's picked, and the other files and the shaders are given the result.
//!
//! A shade is `[dark, light]`, Full Moon's then Dark Hour's; `-` where a look draws no such thing. Small text is at
//! least 4.5:1 on what's really behind it, whatever is picked (the tests of [`super::palette`]).

use rune::Color;

use super::palette::Look;
use super::rule::Hex;
use On::{Card, Panel, Pill, Trough};
use Role::{Between, Itself, Main, Pressed, Scenic, Second, Through, Warns, Written};

/// How a shade goes with the picked colors ([`super::rule`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// A shade of the primary color: its hue, or the lighter or darker one beside it. A gray stays.
    Main,
    /// The same, for what's looked at and not read: by day as light as its hue is at its most vivid.
    Scenic,
    /// The same, for what's read in a color: by day nearly gray where the primary color is red, which an error is in.
    Written,
    /// The same, for what lets the scenery through as this does: it keeps the light it has over white, not its own.
    Through(On),
    /// The primary color as it's picked, on a round button; and that button pressed.
    Itself,
    Pressed,
    /// The secondary color, or a shade of it.
    Second,
    /// As far from the primary color's hue to the secondary's as with nothing picked.
    Between,
    /// What went wrong, needs attention or goes to the Trash. It keeps its hue, and as much contrast with this as it has with
    /// nothing picked.
    Warns(On),
}

/// What something lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    Panel,
    Card,
    Pill,
    /// The inside of a progress bar.
    Trough,
}

impl On {
    pub fn shade(self) -> &'static Shade {
        match self {
            On::Panel => &Skin::panel,
            On::Card => &Skin::card,
            On::Pill => &Controls::pill,
            On::Trough => &Gauge::dark,
        }
    }
}

/// One shade: its name, how it goes with what's picked, and each look's `[dark, light]`.
#[derive(Debug)]
pub struct Shade {
    #[cfg(test)]
    pub name: &'static str,
    pub role: Role,
    looks: [Option<[u32; 2]>; 2],
}

impl Shade {
    /// It in `look` with nothing picked, `None` where that draws no such thing.
    pub fn of(&self, look: Look, light: bool) -> Option<Hex> {
        self.looks[look as usize].map(|tones| tones[usize::from(light)])
    }
}

macro_rules! looks {
    (-) => {
        None
    };
    ([$dark:literal $light:literal]) => {
        Some([$dark, $light])
    };
}

/// Each group a struct of colors, with its rows as they're written here.
macro_rules! shades {
    ($($(#[$about:meta])* $group:ident: $Group:ident {
        $($(#[$doc:meta])* $name:ident: $role:expr => $full_moon:tt $dark_hour:tt,)*
    })*) => {
        $(
            $(#[$about])*
            #[derive(Clone, Copy, Debug, PartialEq)]
            pub struct $Group {
                $($(#[$doc])* pub $name: Color,)*
            }

            #[allow(non_upper_case_globals, reason = "each is named as its field is")]
            impl $Group {
                $(pub const $name: Shade = Shade {
                    #[cfg(test)]
                    name: concat!(stringify!($group), ".", stringify!($name)),
                    role: $role,
                    looks: [looks!($full_moon), looks!($dark_hour)],
                };)*

                /// Every one of them, by its name.
                #[cfg(test)]
                pub fn each(&self) -> Vec<(&'static str, Color)> {
                    vec![$(($Group::$name.name, self.$name)),*]
                }

                /// Each as `turn` has it.
                pub fn new(mut turn: impl FnMut(&'static Shade) -> Color) -> $Group {
                    $Group {
                        $($name: turn(&$Group::$name),)*
                    }
                }
            }
        )*
    };
}

shades! {
    skin: Skin {
        /// Plain text.
        ink: Main => [0xffffff 0x050a3c] [0xf3ffe6 0x04240f],
        /// A torrent's name.
        name: Written => [0x7ff4ff 0x0a35c8] [0xa4ffb0 0x0b6b30],
        /// What's beside what matters.
        muted: Written => [0xbccaff 0x3c4a8c] [0x9ad4a5 0x3a5f42],
        /// The details pane, a dialog.
        panel: Through(Panel) => [0x0b0f63 0xf3fbff] [0x062713 0xf6fde9],
        /// A card of Settings, straight on the scenery.
        card: Through(Card) => [0x001c70 0xf6fcff] [0x062713 0xf8feec],
        /// The veil over the scenery, and what floats.
        deep: Main => [0x04063a 0xd6f2ff] [0x02100a 0xdcf3c8],
        /// A bar's fill, the focus.
        accent: Main => [0x38e4ff 0x0a7be0] [0x4dfa62 0x1c8a3e],
        /// Hairlines and borders.
        line: Main => [0x2a35a8 0x8fcdf2] [0x1c5a30 0xa4d48c],
        /// What's chosen: a white bar, by day a dark one, and the edge that shows behind it.
        bar: Main => [0xffffff 0x050a3c] [0xf6ffe4 0x04240f],
        edge: Second => [0xff1450 0xff1450] [0xffe600 0xffe600],
        /// The bar's ink, and that of a status's word and mark on it and of the line round a progress bar.
        on_bar: Main => [0x000000 0xffffff] [0x000000 0xf6ffe4],
        word_on_bar: Main => [0x040940 0xffffff] [0x03240f 0xf6ffe4],
        /// A selected row's strip where the keyboard isn't; and the ink on it, of a name under the pointer, and of a notice's
        /// line.
        strip: Main => [0x050733 0xa6dcfb] [0x010a05 0xbfe6a0],
        strip_ink: Main => [0xffffff 0x050a3c] [0xffffff 0x04240f],
        /// The keyboard's mark, and the light under the pointer.
        light: Scenic => [0x4ff0ff 0x12b4ff] [0x7dff8e 0x7ddc3c],
        /// The triangle behind the column title the list is sorted by, whose words are in [`Self::ink`].
        sorted: Main => [0x1a69ff 0x3c9cf5] [0x0c853a 0x5fa83a],
        danger: Warns(Panel) => [0xffa6b1 0xb8002e] [0xffa9a1 0xb3141c],
        warning: Warns(Panel) => [0xffd35a 0x7a4300] [0xffb84d 0x7a4300],
        success: Main => [0x6bf5ff 0x005a80] [0x7dff8e 0x0a6636],
        /// What's under what floats, as a shadow.
        shadow: Main => [0x000000 0x0a2a80] [0x000000 0x0a3a18],
        /// Behind the words over a section: the slab, and what shows past its end.
        section: Main => [0x0016e9 0xffffff] [0x075d29 0xfdfff6],
        section_shade: Scenic => [0x04063a 0x1c98ee] [0x02100a 0x6cc23a],
    }
    /// A progress bar, and what failed.
    gauge: Gauge {
        /// Round a bar and behind its fill, and the thin line round it.
        dark: Main => [0x040940 0xffffff] [0x03240f 0xffffff],
        rim: Main => [0x6f8bff 0x3f6fe0] [0x5fae74 0x4a9a55],
        /// The fill by what goes on: coming down, stopped, all there, checked or moved.
        live: Main => [0x3ceaff 0x0698ec] [0x7dff8e 0x3ba636],
        paused: Main => [0xbccaff 0x808ec6] [0x9ad4a5 0x7b987c],
        finished: Main => [0x4f86ff 0x1f3fe0] [0x35a457 0x0f7a38],
        checked: Main => [0xe2eaff 0x7f93d8] [0xdfffd9 0x8db58c],
        /// A bar that failed.
        failed: Warns(Trough) => [0xf0142f 0xf0142f] [0xf0142f 0xf0142f],
        /// The word of a status that says what's wrong, and an error's sign.
        failing: Warns(Panel) => [0xffb9c4 0xb0002c] [0xffb3ae 0xad1018],
        failing_mark: Warns(Panel) => [0xff8088 0xe0103a] [0xff8088 0xdd1830],
    }
    /// The controls: buttons, fields, segments, tabs, the switch and the checkbox.
    controls: Controls {
        /// A pill, pressed, and its thin edge on a panel and straight on the scenery.
        pill: Main => [0x0a1030 0xffffff] [0x04170d 0xfdfff6],
        pill_pressed: Main => [0x18225f 0xcdeeff] [0x0f3821 0xd6f2b8],
        edge: Main => [0x8296f5 0x4672e4] [0x66b381 0x478f50],
        edge_on_scenery: Main => [0xaebcff 0x1f49d0] [0x8fd8a8 0x1c6a34],
        /// The letters on it, and those of what isn't chosen.
        label: Written => [0x4df2ff 0x0a35c8] [0x8dffae 0x0b6b30],
        muted: Written => [0xa9b7f2 0x3c4a8c] [0x9ad4a5 0x3a5f42],
        /// What's chosen or leads, pressed, and the letters on it.
        chosen: Main => [0xffffff 0x050a3c] [0xf6ffe4 0x04240f],
        chosen_pressed: Main => [0xc5cfff 0x2b37a0] [0xc9e2b4 0x1d5c34],
        on_chosen: Main => [0x0a1030 0xffffff] [0x04170d 0xf6ffe4],
        /// The keyboard's outline.
        outline: Main => [0xffffff 0x050a3c] [0xf6ffe4 0x04240f],
        /// A switch's part while it's off.
        unlit: Main => [0x95a6ea 0x5468ac] [0x86c79b 0x4d7a55],
        /// What puts something in the Trash, and its letters.
        brick: Warns(Card) => [0xc83810 0xc83810] [0xc83810 0xc83810],
        brick_pressed: Warns(Card) => [0x9c2a08 0x9c2a08] [0x9c2a08 0x9c2a08],
        brick_edge: Warns(Card) => [0xffa27d 0x8a2404] [0xffa27d 0x8a2404],
        on_brick: Main => [0xffffff 0xffffff] [0xffffff 0xffffff],
        /// What says that something needs attention, or went wrong: its fill, pressed, and its letters.
        warns: Warns(Card) => [0xffd35a 0xa85600] [0xffb84d 0xa85600],
        warns_pressed: Warns(Card) => [0xd9ac35 0x8a4600] [0xd9942c 0x8a4600],
        on_warns: Main => [0x10142e 0xffffff] [0x04170d 0xffffff],
        fails: Warns(Card) => [0xe01030 0xe01030] [0xe01030 0xe01030],
        fails_pressed: Warns(Card) => [0xb50a25 0xb50a25] [0xb50a25 0xb50a25],
        on_fails: Main => [0xffffff 0xffffff] [0xffffff 0xffffff],
        /// A row's own round button, and pressed on the bar of what's chosen; its icon, and that on the bar.
        round: Itself => [0x5a7af6 0x5a7af6] [0x309c5c 0x309c5c],
        round_pressed: Pressed => [0x3a56cf 0x3a56cf] [0x1f7541 0x1f7541],
        on_row_pressed: Main => [0x3a4580 0x5f6fd8] [0x2c5a3d 0x4d8f62],
        glyph: Main => [0xffffff 0xffffff] [0xffffff 0xffffff],
        glyph_on_bar: Main => [0xffffff 0x050a3c] [0xffffff 0x04240f],
        /// What comes out from under a control the pointer is on, and from under a brick one.
        shadow: Second => [0xff1450 0xff1450] [0xffe600 0xffe600],
        shadow_destructive: Main => [0xffffff 0x050a3c] [0xffe600 0x04240f],
        /// A brick one's edge while that's out.
        brick_edge_hovered: Warns(Card) => [0xffa27d 0x8a2404] [0xf6ffe4 0x8a2404],
        /// What's off.
        off_fill: Main => [0x1b2372 0xd3e6f3] [0x123a22 0xdbe8cc],
        off_ink: Main => [0x7f8fdc 0x7486b4] [0x5f9e72 0x7c9a78],
        /// The marks of what was refused.
        wrong: Warns(Pill) => [0xff8f96 0xd0103a] [0xff9a90 0xcc1a2a],
    }
    /// A modal, and the edge of all that floats.
    modal: Modal {
        /// The thin edge, of what floats too.
        edge: Main => [0x4d5bd8 0x4a9be8] [0x3f8f55 0x6db45c],
        /// Its corners, and the bottom right one of a modal that puts something in the Trash.
        slab: Scenic => [0x0016e9 0x79d8ff] [0x075d29 0xb9e870],
        brick: Warns(Panel) => [0x982900 0xffa27d] [0x8f2f00 0xffa27d],
        /// The outlined "?", and the "!".
        mark: Main => [0xffffff 0x0a1f9e] [0xf3ffe6 0x064a20],
        mark_brick: Warns(Panel) => [0xff8a5c 0x8a1c00] [0xff8a5c 0x8a1c00],
        /// What covers the window behind it.
        dim: Main => [0x02021c 0x0a4fc4] [0x010a05 0x0f6a26],
        /// The light behind the feathers it opens in.
        lit: Main => - [0x4a963a 0xf0ffb0],
        /// A tooltip.
        slip: Main => [0x050547 0xffffff] [0x03210f 0xfdfff6],
        /// A line between the parts of what floats.
        rule: Scenic => [0x3f55ff 0x6cc4f5] [0x2fbf5a 0x9ad468],
        /// The rims of the circles it closes by, the wide one and the thin one.
        rim_wide: Main => [0x1886f0 0x1886f0] [0xaae246 0x8fca2c],
        rim_thin: Main => [0xb4fdff 0xffffff] [0xb9e04a 0xfbffe0],
    }
    /// The details pane's strip and how it opens. All are opaque: a
    /// see-through one is mixed with the pane's here.
    plunge: Plunge {
        /// The strip along its top.
        strip: Scenic => [0x6bf5ff 0x12b4ff] [0x7dff8e 0x7ddc3c],
        /// Foam, its white heart and its darker twin behind it; the feathers, and the brighter half of the gust's edge.
        foam: Main => [0xb4fdff 0xa5e8ff] [0x010603 0x062a12],
        core: Main => [0xffffff 0xffffff] [0xf1ffb0 0xfbffd8],
        twin: Scenic => [0x1359ba 0x3aa4f4] [0x010603 0x062a12],
        /// A bubble's rim and what's in it; the gust's edge and the light behind it.
        rim: Scenic => [0x8af6ff 0x2f9df2] [0xcdf062 0xb4e03c],
        inside: Scenic => [0x1535ba 0xd9f4ff] [0x1c6a30 0xd8f0a4],
    }
    /// The foam a modal opens in.
    foam: Foam {
        /// White foam and the heart of a ball: the near ones, and the far, which are a shade darker.
        near: Scenic => [0xb4fdff 0xa5e8ff] -,
        near_heart: Scenic => [0xffffff 0xffffff] -,
        far: Scenic => [0x7fe3fb 0x74d2fb] -,
        far_heart: Scenic => [0xc4fbff 0xc4f4ff] -,
        /// A clear bubble's rim, which a ball goes to as it opens, and its light.
        rim: Scenic => [0x8af6ff 0x3aa8f6] -,
        glint: Scenic => [0xffffff 0xffffff] -,
        shadow: Scenic => [0x1886f0 0x1874e0] -,
        /// What's in a bubble behind the panel, in one in front of it, and in a ball that has opened.
        inside: Scenic => [0x2878ff 0x8fdcff] -,
        inside_front: Scenic => [0x3896ff 0x8fdcff] -,
        opened: Scenic => [0x328cff 0x8fdcff] -,
    }
}

/// What a white bar becomes beside a secondary color that's nearly white too, by night: the primary color's bright shade;
/// and that pressed.
pub fn bright(look: Look) -> [Hex; 2] {
    match look {
        Look::FullMoon => [0x38e4ff, 0x0f9df0],
        Look::DarkHour => [0x7dff8e, 0x5fd67d],
    }
}

/// What comes out from under a button that puts something in the Trash, by night, where the secondary color doesn't show there.
pub fn white(look: Look) -> Hex {
    match look {
        Look::FullMoon => 0xffffff,
        Look::DarkHour => 0xf6ffe4,
    }
}

/// What the primary and the secondary color are until they're picked: a round button's, and the edge's behind the bar.
pub fn todays(look: Look) -> [Hex; 2] {
    match look {
        Look::FullMoon => [0x5a7af6, 0xff1450],
        Look::DarkHour => [0x309c5c, 0xffe600],
    }
}

/// How opaque things are, and how light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    /// The light under the pointer, at its strongest.
    pub lit: f32,
    /// How light (relative luminance) what's under a list is at most; by day, at least.
    pub limit: f32,
    /// How opaque the details pane is, and a card of Settings.
    pub pane: f32,
    pub card: f32,
    /// What covers the window behind a dialog.
    pub dim: f32,
    /// The shadow of what floats.
    pub shadow: f32,
    /// The wide rim of the circles a modal closes by.
    pub rim: f32,
}

pub fn shares(look: Look, light: bool) -> Shares {
    let night = Shares { lit: 0.36, limit: 0.064, pane: 0.93, card: 0.80, dim: 0.5, shadow: 0.5, rim: 0.62 };
    let day = Shares { lit: 0.34, limit: 0.72, pane: 0.94, shadow: 0.3, ..night };
    match (look, light) {
        (Look::FullMoon, false) => night,
        (Look::FullMoon, true) => day,
        (Look::DarkHour, false) => Shares { lit: 0.33, limit: 0.062, rim: 0.75, ..night },
        (Look::DarkHour, true) => Shares { lit: 0.42, card: 0.90, rim: 0.75, ..day },
    }
}

/// A color of a scene, or a run of them one after the other: its name in the shader, and each as `[dark, light]`.
pub struct Tint {
    pub name: &'static str,
    pub role: Role,
    pub shades: &'static [[u32; 2]],
}

const fn tint(name: &'static str, role: Role, shades: &'static [[u32; 2]]) -> Tint {
    Tint { name, role, shades }
}

/// The colors of `look`'s scene, in the order its shader is given them.
pub fn scene(look: Look) -> &'static [Tint] {
    match look {
        Look::FullMoon => &FULL_MOON,
        Look::DarkHour => &DARK_HOUR,
    }
}

/// Where a name has two colors, they're those in open water and under a list. There by night all are dark and of one blue,
/// and by day pale.
static FULL_MOON: [Tint; 17] = [
    // The open water from the window's top to its foot, and under a list.
    tint("WATER", Scenic, &[[0x12d8fb, 0x7fecff], [0x149cf6, 0x5cd9ff], [0x0a72e2, 0x3cc2fc], [0x0346cc, 0x2aaef6], [0x0408b4, 0x1c98ee]]),
    tint("WATER_LISTED", Scenic, &[[0x0614a0, 0xb2e7ff], [0x040c7c, 0xc6eeff], [0x02034c, 0xd6f3ff]]),
    // The light round the moon, and what the water scatters of it in front of it.
    tint("GLOW", Scenic, &[[0x35c4ff, 0xb8f3ff], [0x0826ac, 0xf6fdff]]),
    tint("HAZE", Scenic, &[[0x5fd4ff, 0xbdf2ff], [0x0a2fbe, 0xeefbff]]),
    // The waves round the moon: those that lean to it, and those that lean away.
    tint("LIT", Scenic, &[[0x5fe0ff, 0xb6f2ff], [0x0a2fbc, 0xe6f9ff]]),
    tint("UNLIT", Scenic, &[[0x0a58e8, 0x1a94ec], [0x040a78, 0x9fdcfa]]),
    // The surface at the top: what's between its patches, a patch, a pale one.
    tint("SURFACE", Scenic, &[[0x16b2fb, 0x46ccfb], [0x0716a4, 0xb4e8ff]]),
    tint("PATCH", Scenic, &[[0x1ce6ff, 0x8deeff], [0x0b2cb4, 0xcdf3ff]]),
    tint("PALE", Scenic, &[[0x74fbff, 0xe2fdff], [0x1140c8, 0xedfbff]]),
    // The moon: its face, its seas, its rim, and flecks of it far away.
    tint("FACE", Scenic, &[[0xf6ffff, 0xffffff], [0x1247e2, 0xedfaff]]),
    tint("SEAS", Scenic, &[[0x9fe6ff, 0x9fe0fa], [0x0b35c6, 0xcdeefd]]),
    tint("RIM", Scenic, &[[0x8fe9ff, 0xffffff], [0x0c3bd0, 0xf8fdff]]),
    tint("FLECKS", Scenic, &[[0x7fe4ff, 0xc4f3ff], [0x0a2fbe, 0xe8f9ff]]),
    // What floats: the bubbles, and the glass, which runs from one color to another.
    tint("BUBBLES", Scenic, &[[0x38bdff, 0xffffff], [0x1a52eb, 0xffffff]]),
    tint("GLASS", Second, &[[0xff3399, 0xff3d9a]]),
    tint("GLASS_LISTED", Between, &[[0x572bc2, 0xff8cc3]]),
    tint("GLASS_END", Between, &[[0x852ee6, 0x8a52f0], [0x4533db, 0xb9a0ff]]),
];

static DARK_HOUR: [Tint; 15] = [
    // The sky from the top down, the moon's glow in it, and the stars, which are drawn 255/200 as strong: this is the
    // approved color, .75 of red and .82 of blue to 1 of green, in whole numbers. By day there are none.
    tint("SKY", Scenic, &[[0x06212c, 0xa8e08c], [0x0a3535, 0xc4ec9c], [0x14523a, 0xdcf6b8]]),
    tint("GLOW", Scenic, &[[0x9ad63c, 0xfbffd2]]),
    tint("STARS", Main, &[[0x96c8a4, 0x000000]]),
    // Clouds from their shade to their light: high ones, and the strip before the moon.
    tint("CLOUD", Scenic, &[[0x0f4436, 0x93d084], [0x23683c, 0xb9e6a0], [0x5f9c42, 0xe0f7c0], [0xcfe86a, 0xfdffe6]]),
    tint("STRIP", Scenic, &[[0x1c5638, 0xa0d890], [0x44833a, 0xc2ea9e], [0x86b944, 0xe8f9bc], [0xe6f683, 0xffffee]]),
    // Over the horizon, and under the moon there.
    tint("HAZE", Scenic, &[[0x17583f, 0xc2eaa4], [0x4a8c48, 0xecfbc4]]),
    // The water, near and at the window's foot; its ripples, those in the moon's light, and the brightest.
    tint("SEA", Scenic, &[[0x0c3f32, 0xa4dc92], [0x05201c, 0x7cc87c]]),
    tint("RIPPLE", Scenic, &[[0x15503c, 0xbbe8a4], [0x4f8f3a, 0xdef6a8], [0xc4e05a, 0xfdffdc]]),
    // What the wind carries.
    tint("BLOWN", Main, &[[0x020d07, 0x0c3018]]),
    // What the scene's light becomes under a list, from the darkest to the lightest; and what all of that leans to, by night.
    tint("LISTED", Scenic, &[[0x020d07, 0xcbeab4], [0x072a1b, 0xd8f1c2], [0x0e4526, 0xe4f7d0], [0x2a6c26, 0xf5fde2]]),
    tint("SUNK", Scenic, &[[0x05221a, 0xe4f7d0]]),
    // The moon: its face, which is mottled; its seas, and the deep of them; a crater's lip; the band before its rim, and the rim.
    tint("FACE", Scenic, &[[0xe6f263, 0xfcffc8], [0xcfe353, 0xf4fbae]]),
    tint("SEAS", Scenic, &[[0x9dbe40, 0xdcee92], [0x7ea43a, 0xc2dc7a]]),
    tint("LIP", Scenic, &[[0xf3fb8a, 0xffffee]]),
    tint("RIM", Scenic, &[[0xb9e052, 0xeaf8a4], [0xecff8e, 0xffffe4]]),
];
