# Phantom architecture

Phantom is a BitTorrent client for macOS (it builds and its tests run on Linux too). A background
**service** runs the torrents, on librqbit; the **app** (GUI) and the **`phantom` command** are
clients that talk to it over a Unix socket (on Windows a named pipe). This page is the map of the crates; each crate's own doc
goes one level down.

Words follow [GLOSSARY.md](GLOSSARY.md) and the glossary of the domain you touch
([gui](gui/GLOSSARY.md), [service](service/GLOSSARY.md)). Why the big choices were made:
[docs/adr/](docs/adr/). How to add a command, a setting or a message: the `RECIPES.md` of
[gui](gui/RECIPES.md), [service](service/RECIPES.md) and [proto](proto/RECIPES.md).

## Crates

```mermaid
flowchart TD
  gui["gui<br/><i>the app</i>"]
  kit["kit<br/><i>the shared UI parts</i>"]
  thieves["thieves<br/><i>the Phantom Thieves style</i>"]
  cli["cli<br/><i>phantom</i>"]
  client["client<br/><i>what every client shares</i>"]
  service["service<br/><i>the background process</i>"]
  lifecycle["lifecycle<br/><i>a torrent's rules, pure</i>"]
  undo["undo<br/><i>Undo's machine, pure</i>"]
  settings["settings_changes<br/><i>the settings' machine, pure</i>"]
  machine["machine<br/><i>the Machine trait</i>"]
  proto["proto<br/><i>the messages</i>"]
  cases["cases<br/><i>parallel property tests</i>"]
  docktile["docktile<br/><i>the Dock tile plugin, macOS</i>"]

  gui --> client
  gui --> kit
  gui --> thieves
  thieves --> kit
  gui --> docktile
  cli --> client
  gui -. headless .-> lifecycle
  gui -. headless .-> undo
  gui -. headless .-> settings
  service --> lifecycle
  service --> undo
  service --> settings
  undo --> lifecycle
  client --> machine
  lifecycle --> machine
  undo --> machine
  settings --> machine
  gui --> machine
  service --> machine
  service -. tests .-> client
  service -. tests .-> cases
```

An arrow means "imports". A dotted arrow is a dev-dependency (only tests use it) or, marked headless, an optional one: only `gui`'s feature `headless` (its fake service, demo scenes and headless runs; on by default, off in what users install) imports it. Every crate but
`machine`, `kit`, `thieves`, `cases` and `docktile` imports `proto`, so those arrows aren't drawn (`scripts/check-crate-map.sh`, run by CI's Lint job, fails when this diagram and the Cargo.toml files disagree). Clients never import
`service`. Only `service` uses librqbit (our fork: [docs/research/librqbit.md](docs/research/librqbit.md)).

| Crate | Owns | Read next |
|---|---|---|
| `proto` | The contract: every request, answer and snapshot, as data; where the data dir and socket are; the build id; the rule that a program run from Cargo's build folder needs `PHANTOM_DATA_DIR`. | [`proto/src/lib.rs`](proto/src/lib.rs) |
| `machine` | What a machine is: the `Machine` trait, `every!` samples, and the test harness (feature `harness`). | [`machine/src/lib.rs`](machine/src/lib.rs) |
| `lifecycle` | A torrent's rules both the engine and the GUI's fake run: its lifecycle, a Move's stages, the gate, what progress counts, seeding. Pure: no I/O. | [lifecycle/ARCHITECTURE.md](lifecycle/ARCHITECTURE.md) |
| `undo` | Undo's machine: the stack, a lane per torrent, what clients see of the torrents as steps make them. Pure. | [`undo/src/lib.rs`](undo/src/lib.rs) |
| `settings_changes` | The service's settings and their changes, the ones `UndoSetting` takes back. Pure. | [`settings_changes/src/lib.rs`](settings_changes/src/lib.rs) |
| `client` | What the CLI and the app share: the connection to the service, one method per request, and all text people see (`display`; one that names a path is a `Sentence`, whose pieces the GUI draws and the CLI prints whole). | [`client/src/lib.rs`](client/src/lib.rs) |
| `cli` | `phantom`: parses arguments, asks through `client`, prints. | [`cli/src/main.rs`](cli/src/main.rs) |
| `service` | The background process: the socket, its lifetime, the settings, keeping awake, and the engine, which runs the torrents on librqbit. | [service/ARCHITECTURE.md](service/ARCHITECTURE.md) |
| `gui` | The app: windows, model, views, styles, themes, commands, Undo's list, and an in-memory fake service for tests and headless runs (feature `headless`, off in what users install). | [gui/ARCHITECTURE.md](gui/ARCHITECTURE.md) |
| `kit` | The shared UI parts: buttons, lists, menus, dialogs and the rest, with what they do, and what a style is, which draws them, with the neutral basis (tokens, lengths, plain drawings) a whole style starts from. Nothing of Phantom's in it, so another app can use it. | [`kit/src/lib.rs`](kit/src/lib.rs) |
| `thieves` | Persona 5: Phantom Thieves, a whole style: its blocks, fonts, palette, shapes and shader. It draws with `kit` and Rune alone, so another app can use it; `gui` puts Phantom's ghost into it. | [`thieves/src/lib.rs`](thieves/src/lib.rs) |
| `docktile` | macOS only (empty elsewhere): the Dock tile plugin in the bundle's `Contents/PlugIns/`, which shows the App icon the user chose on a pinned tile while Phantom isn't running, the Dark or Light half by the system's Appearance, which it watches (#71); the keys the app keeps the pictures under. | [`docktile/src/lib.rs`](docktile/src/lib.rs) |
| `cases` | Test-only: proptest's macros, with cases run side by side, for property tests that wait on an engine. | [`cases/src/lib.rs`](cases/src/lib.rs) |

## At runtime

```mermaid
flowchart LR
  ui["gui / cli"] --> client --"socket (proto)"--> service --> librqbit
  service -. "decide, on every event" .-> rules["lifecycle, undo, settings_changes"]
  fake["gui's fake service"] -. "the same rules" .-> rules
```

`lifecycle`, `undo` and `settings_changes` are the functional core: `decide(state, event)` and
`next(state)`, no I/O. Two shells run them and carry out what they say: the service's engine, with
librqbit and real files, and the GUI's fake, with a pretend librqbit and disk. Both run the same
rules, so the GUI's tests prove the engine's rules.

## Principles

- **A right model makes edge cases disappear.** Many special cases mean the model is wrong or too
  loose. Fix the model (its states, who owns what, the types) so the case can't happen or follows
  from the general rule; don't add another branch.
- **Odd scenarios test the model; they aren't features.** "Delete while moving" or "the drive
  vanishes mid-check" ask whether the model already covers them. The answer should be "yes, by
  the general rule", not new code.
- **Less logic, not fewer lines.** A better model often adds lines and removes branches; that's
  the trade we want. Leave out what nothing needs yet.
- **One thought-out shape over many cases.** Code that keeps asking what kind of thing it holds
  usually means the model is missing a concept. Prefer one shape whose behaviour follows from it,
  not a struct full of optional fields. A real sum type is fine when the cases genuinely differ.
- **Parse, don't validate** ([lexi-lambda](https://lexi-lambda.github.io/blog/2019/11/05/parse-don-t-validate/)):
  check input once at the edge and turn it into a type that can only hold valid values.
- **The service states typed reasons; clients word them.** Refusals and errors cross the protocol
  as data, never as sentences. Wording lives in `client`, shared by the CLI and the GUI.
- **State with rules is a state machine; long-lived concurrent state is an actor.** A flag or an
  `Option` that decides what may happen next is a machine's state in hiding: write the
  state × event table out, every pair decided (#110). An actor owns the state no one else
  touches. Every machine uses the same names, in a `machine` module (`State`, `Event`, `Do`,
  `decide`, `next`), and implements `machine::Machine`; `lifecycle` is the reference.
- **Events over polling.** What can tell us that it changed isn't asked over and over. Where something must be polled, that
  stays at the edge, so the rest still sees events (#478).
- **Everything on screen is ours to theme.** No native-looking controls; native stays only where
  macOS draws outside the window ([ADR 0004](docs/adr/0004-themes-override-building-blocks.md)).
- These are heuristics and taste, not rules.

## Rules

- What depends on the system (a `cfg` on `target_os`/`unix`/`windows`, `std::os::`, `libc::`) lives in a `platform` module (`client`, `gui`, `service`, `proto`), one per system behind a small interface; `scripts/check-platform-seam.sh` (CI's Lint job) fails on any outside one that isn't in its allowlist, each entry with its reason.
- The shared UI parts (`kit`) know nothing of Phantom, and a style (`gui/src/style/<name>/`, or a crate of its own, `thieves`) draws with them and Rune alone, so that it can become a package another app uses, as `kit` is (#1552); `scripts/check-style-seam.sh` (CI's Lint job) fails on any use past that.
- Each module gets the narrowest input it needs: a helper takes the table state, not the app.
- Tests go through interfaces: GUI behaviour through `model` and the views against the fake
  service, the engine against a real session in a temp dir, the protocol end to end through
  `client`.
- A fake fakes only the mechanics: where data lives, I/O, time. Every decision it makes comes from
  the same code the real implementation calls, never a copy. A rule the fake needs and can't reach
  moves into shared code first (`lifecycle`, `undo`, `settings_changes`); a fake that decides on its own is a design bug.
- Tests assert properties, not hand-written outcomes: a machine's table over every state × event
  pair, generated event sequences against the same rows, and the engine and the GUI over
  generated sequences against a reference model. A new behaviour or a bug starts there; an
  example test is the exception, and the PR says why. Each crate's doc names its harnesses.
- Hard parts go to dedicated, well-maintained crates rather than our own code; agree on each new
  dependency with the user before adding it.
