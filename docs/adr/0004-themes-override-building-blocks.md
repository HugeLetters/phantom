# Themes override building blocks, not whole screens

> **Words (#87):** "theme" below means what is now a **Style**; a **Theme** is a style with its settings ([ADR 0011's amendment](0011-look-presets.md#amendment-new-names)).

Screens describe what is shown and which actions exist, and draw everything through Phantom's own `ui` building blocks (panel, button, row, progress bar…), never through rune-kit or raw styling directly. A theme works in three layers, each overriding the one below: **tokens** (palette, spacing, timing curves), **building blocks** drawn with tokens, and **screens** composed of blocks. Each theme builds on a parent (Phantom, the default theme, which is complete), which the app hands it ([ADR 0016](0016-styles-build-input-blocks.md#what-a-style-builds-on)). A building block is the theme's or its parent's as a whole, so a block never mixes two themes' geometry and a partial theme still yields a working app.

A screen override is a last resort for a genuinely different layout (the torrent list as a grid of cards), still built from shared blocks; a theme that only wants a block to look different (a jagged progress bar) overrides the block. The screens are Phantom's, so what a theme is (the kit's `Style`) doesn't speak of them: gui asks each theme for its own beside it (`AppStyle::screens`, [#1552](https://github.com/HugeLetters/phantom/issues/1552)), Phantom's unless it says otherwise. Every theme shows the same data: a screen override may show less, never something different. When a theme needs a hook a screen doesn't expose, the hook is added to the screen for every theme; themes never reach into a screen's internals. A screen also registers the commands it offers ([ADR 0013](0013-commands-declared-once-offered-by-what-is-shown.md)), so a screen that shows less offers less. The `Theme` interface follows [ADR 0011](0011-look-presets.md). A theme may declare its own settings (e.g. turning off its animations); a generic settings screen shows them, so a theme never draws its own settings UI.

The **App icon** is independent of the look ([GUI glossary](../../gui/GLOSSARY.md)): it follows the active Theme Look unless the user picks one, so switching themes never overrides a deliberate choice. A theme declares nothing about the system's Appearance, and has no palettes: a variant is a theme setting or another theme. Which theme and settings are shown, per Appearance, is the Look Preset's business ([ADR 0011](0011-look-presets.md)).

What macOS draws itself stays outside "everything themeable": the menu bar, and the folder picker
(Move to ▸'s Other…, Add's when there's no default folder), which only takes a title and a starting
folder. A field edited in place is the field block (`Blocks::field`), so a theme draws that too.

Themes are built into the app (Rust code with their assets in their own folder). User-made themes loaded at runtime, as herdr-app does with layout files and scripted mods, are out of scope.

## Settings a style doesn't have

(#417)

- **No Editions or conditional settings.** A setting may change a style's colors, but never which settings there are or their defaults. Close variants that need that (Persona 5 and Persona 5 Royal; Persona 3 Reload's Full Moon and Dark Hour, #12) are separate styles that share code: one type given its look, as `Reload` is (`gui/src/style/reload/mod.rs`).
- **The colors in the kit's `Colors` are derived only:** a style works them out from its palette, and none is a setting.
- **No type, shadow or tempo settings.** Text size is the app-wide zoom. *Motion* only turns motion on or off.
- **No density** (#428, built and dropped): Compact was cramped, as Rune's own controls keep their height. Worth another look if a style can set that height.
- **No transparency in a picked color:** a translucent color is picked as it's seen on the surface.

## Considered options

- **Color tokens only**: can't express themes that differ in shape and motion, not just palette.
- **A separate set of views per theme**: duplicates behaviour and doubles every change.
- **User-made themes with a scripting layer**: what gives herdr-app its range, but it needs a stable scripting API and runs untrusted code; far more than Phantom needs.
