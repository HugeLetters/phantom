# Decisions

One file per decision a later change might undo. Read the one you're about to work against
before changing its area.

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-service-and-clients.md) | A background service runs the torrents; the app and CLI are clients | Current |
| [0002](0002-librqbit-in-our-own-service.md) | librqbit inside our own service, not an existing torrent daemon | Current; facts in [librqbit.md](../research/librqbit.md) |
| [0003](0003-rune-for-the-ui.md) | Rune for the UI, pinned to a dev revision | Current |
| [0004](0004-themes-override-building-blocks.md) | Themes override building blocks, not whole screens | Current |
| [0005](0005-macos-only-for-now.md) | macOS and Linux | Current; Linux's state is in [platform-parity.md](../platform-parity.md) |
| [0006](0006-torrent-lifecycle-as-an-actor.md) | The torrent lifecycle is what's wanted plus a phase, decided inside one actor | Current |
| [0007](0007-commands-answer-their-caller.md) | Commands answer whoever sent them; only live data is an event | Current |
| [0008](0008-undo-is-inverse-commands-in-the-service.md) | Undo is a stack of inverse commands, kept by the service | Amended by 0014, marked inline |
| [0009](0009-persona-themes-drawn-in-code.md) | Persona themes are drawn in code, with generated textures where shapes fall short | Current |
| [0010](0010-component-state-as-eased-amounts.md) | Component state is drawn from eased amounts, not per state | Amended by 0016: the eased amounts are a helper a style may use, not a store every block goes through |
| [0011](0011-look-presets.md) | Look Presets: a theme and its settings per Appearance | Current; the words are renamed by its amendment (Themes, Styles) |
| [0012](0012-the-record-in-a-database.md) | The torrents' records are a libsql database, saved as transactions of what changed | Current |
| [0013](0013-commands-declared-once-offered-by-what-is-shown.md) | Commands are declared once and offered by what's on screen | Current |
| [0014](0014-surprises-stop-check-decides.md) | Surprises stop; Check decides | Current; amended by 0015 |
| [0015](0015-one-model-for-files.md) | One model for files: three kinds of piece, file-by-file Move, one rule at start | Current; its plan is being built |
| [0016](0016-styles-build-input-blocks.md) | A style builds its input blocks whole; Phantom's wiring is attached to them | Current |
| [0017](0017-drive-news-is-never-leave-to-act.md) | What the drive watch says is news, never leave to act | Current |

**A new ADR** is titled with its decision as a sentence, and is about a page. It says what was decided and why, then
lists the options rejected, one line each with the reason and, where it's known, what would make it worth another look:
that list is what stops the question being argued again. How it's built isn't in it. Add it to this table in the same PR.

**An ADR changes only when its decision does,** not with the code that carries it out.

**Reopening one** needs a new argument, one the ADR didn't weigh. The new ADR, or the amendment,
names the record it reopens and marks what it supersedes there; this table's status follows.
