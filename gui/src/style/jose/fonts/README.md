# Jose's shop's face

Open Runde Bold, the one face the shop's letters are set in. Phantom builds it into itself (`include_bytes!` in
[`../fonts.rs`](../fonts.rs)) and hands it to Rune's text engine at startup, so only Phantom sees it, only while it runs,
the same on every platform. It's never installed on the system. If it fails to load, the system's fonts take its place.

The design is drawn in SF Compact Rounded. Apple licenses that for its own platforms' interfaces and doesn't let an app
bundle it, so this is a stand-in: Inter with its corners rounded.

It's under the SIL Open Font License 1.1; the licence text is beside it.

| File | Face | Version | From | SHA-256 |
|---|---|---|---|---|
| `OpenRunde-Bold.otf` | Open Runde Bold (700) | 1.0.1 | [lauridskern/open-runde](https://github.com/lauridskern/open-runde), tag `v1.0.1`, `src/desktop/OpenRunde-Bold.otf` | `995f115d11590c73ed95cd58bf12db0417f8757986d95c9be773faf1583310fd` |

Checked: the file matches upstream byte for byte (its git blob hash at the tag, `9e1e22b5…`).

Licence: `OpenRunde-OFL.txt` (the repository's `LICENSE.txt` at `v1.0.1`).
