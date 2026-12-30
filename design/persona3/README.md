# Persona 3 Reload's styles: the design (#12)

Phantom's two Persona 3 styles:
- **Persona 3: Full Moon**, blue, after the menus' water;
- **Persona 3: Dark Hour**, green, after the hour itself.

| | |
|---|---|
| [SPEC.md](SPEC.md) | every part that's built: what it looks like, how it moves and why; and what isn't designed yet |
| [`gui/src/style/reload/`](../../gui/src/style/reload/mod.rs) | the code of both: one implementation, `Reload`, given its look |
| [its fonts](../../gui/src/style/reload/fonts/README.md) | where each comes from, its licence, and how two of them are made |
| [ADR 0009](../../docs/adr/0009-persona-themes-drawn-in-code.md) | why everything is drawn in code |
| [How to iterate](../persona5/ITERATING.md) | what made design rounds fast or slow, for either game |

They go into the app part by part: a part is designed in rounds of mockups, built, compared with its mockup in the running app,
and merged. There's no sketch crate, as Persona 5 has: the app is the reference.

## Pictures

Each part has a scene in `gui/src/scenes.rs` whose name starts with `reload`: `reload`, `reload-details`, `reload-dialog`,
`reload-settings-theme`… In these, `--theme light` is Full Moon and `--theme dark` is Dark Hour. Run them with
`PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR` set to temporary folders:

```sh
target/debug/phantom-gui --snap out.png --scene reload-details --size 960x600 --scale 2 --theme light --at 3
```

- `--at 3`: past everything that opens.
- `PHANTOM_SCENE_SETTINGS` has both styles' settings, as `gui.json` keeps them:
  `{"tone": "light", "primary": {"srgb": [154, 77, 255]}}`.
- Settings' scenes need `--window settings --size 720x560`.

## The game's own pictures

Its footage, screenshots, sounds and fonts are copyrighted: none of them is in this repo, an issue or a PR, and nothing here is
traced from them. The shapes, the shaders and the icons are our own, and the fonts are free ones chosen for their likeness.
