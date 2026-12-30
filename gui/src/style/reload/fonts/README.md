# Persona 3 Reload's faces

Titles, names, numbers, and units with buttons, each in a face of its own, built into Phantom (`include_bytes!` in
[`../fonts.rs`](../fonts.rs)) and handed to Rune's text engine at startup. They're never installed on the system.

Each is under the SIL Open Font License 1.1; its licence text is beside it. None reserves its name.

| File | Face | Version | From | SHA-256 |
|---|---|---|---|---|
| `InterTight-BlackItalic.ttf` | Inter Tight Black Italic: titles | 3.004 | made by [`make.py`](make.py) from [google/fonts](https://github.com/google/fonts/tree/main/ofl/intertight) `InterTight-Italic[wght].ttf` | `44fbf14d750b11226108b2ff4dd45aa164d909d80f3afad845384892d7d999da` |
| `InterTight-Lean.ttf` | the same, leaning 18°, Latin only: status words | 3.004 | made by [`make.py`](make.py) from the same file | `6f83e36d32c9b54a3dd5ee1aa8a892c1919d842bab02a21bfb20c96c88823968` |
| `AlegreyaSans-Bold.ttf` | Alegreya Sans Bold: names and what's read | 2.004 | [google/fonts](https://github.com/google/fonts/tree/main/ofl/alegreyasans), unchanged | `a3055a1893759bdbd7504bb22abc583769e7974c49353176eac0b03792c9fb8e` |
| `Jost-Italic.ttf` | Jost Italic (100–900): numbers | 3.710 | [google/fonts](https://github.com/google/fonts/tree/main/ofl/jost) `Jost-Italic[wght].ttf`, unchanged | `15a6f7e3e11f9e8e338a583a6fe03e8f6b1d9ce877efa3fe579282b6c1cb15fe` |
| `SofiaSansCondensed-Italic.ttf` | Sofia Sans Condensed Italic (1–1000): units, tags, buttons | 4.101 | [google/fonts](https://github.com/google/fonts/tree/main/ofl/sofiasanscondensed) `SofiaSansCondensed-Italic[wght].ttf`, unchanged | `5832d10c7277b70baf954c3a9f5e235da075daa187dfa59c86b8e62649f81250` |

Inter Tight isn't shipped as its variable file because the strokes of its letters overlap, which shows as lines inside
an outlined letter. `make.py` stamps the time it ran, so a file it makes again differs in its checksum.

Names in other scripts: Alegreya Sans and Inter Tight have Latin with Vietnamese, Cyrillic and Greek. Hebrew, Arabic,
Chinese, Japanese and Korean come from the system's own faces. Numbers and units are only ever Phantom's own words.

Licences: `InterTight-OFL.txt`, `AlegreyaSans-OFL.txt`, `Jost-OFL.txt` and `SofiaSansCondensed-OFL.txt`, each the
`OFL.txt` beside the font there.
