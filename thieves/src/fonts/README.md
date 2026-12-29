# Phantom Thieves' faces

The three faces Phantom Thieves' ransom letters are set in, one static weight each, the weight the
letters ask for. Phantom builds them into itself (`include_bytes!` in [`../fonts.rs`](../fonts.rs))
and hands them to Rune's text engine at startup, so only Phantom sees them, only while it runs,
the same on every platform. They're never installed on the system. A face that fails to load
falls back to the system's fonts.

Each is under the SIL Open Font License 1.1; its licence text is beside it.

| File | Face | Version | From | SHA-256 |
|---|---|---|---|---|
| `Besley-Black.ttf` | Besley Black (900) | 2.001 | [indestructible-type/Besley](https://github.com/indestructible-type/Besley), tag `2.01`, `fonts/ttf/Besley-Black.ttf` | `25ec6e9ad311cf8bf1ebbcf0dfbd43c2ff4859ca9e973356d44be469244f6192` |
| `Jost-800-Heavy.ttf` | Jost\* Heavy (800) | 3.500 | [indestructible-type/Jost](https://github.com/indestructible-type/Jost), tag `3.5`, `fonts/ttf/Jost-800-Heavy.ttf` | `49dc5298af51af84c90e26a5ddc60126c0eb43be78a93aae1f77ba274d8ff295` |
| `Nunito-Bold.ttf` | Nunito Bold (700) | 3.602 | Google Fonts' static instance, `https://fonts.gstatic.com/s/nunito/v32/XRXI3I6Li01BKofiOc5wtlZ2di8HDFwmRTM.ttf` (upstream [googlefonts/nunito](https://github.com/googlefonts/nunito) ships only the variable font) | `1a025dfce6e6e03bbe31ba82277ec5ed96df8b8dd58b3df6267269490b90b1dc` |

Checked: Besley's and Jost's files match upstream byte for byte (their git blob hashes at the tag,
`47e17d64…` and `ef303152…`). Google Fonts publishes no checksum for its static instances; the
Nunito file was the same on two downloads.

Licences: `Besley-OFL.txt` (Besley's `OFL.txt` at `2.01`), `Jost-OFL.txt` (Jost's `OFL.txt` on
`master`: the `3.5` tag has its text without the copyright line), `Nunito-OFL.txt`
([google/fonts](https://github.com/google/fonts) `ofl/nunito/OFL.txt`).

Jost's family name is `Jost*`, with the asterisk, as its makers name it.
