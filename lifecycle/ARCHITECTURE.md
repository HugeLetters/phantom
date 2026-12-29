# lifecycle

The rules a torrent follows, which both shells run: the service's engine and the GUI's fake. Pure,
no I/O: each module decides over plain data, and the shell carries out what it says. Undo and the
service's settings are their own crates (`undo`, `settings_changes`). A [machine](../machine/src/lib.rs)
reference: every other machine uses the names of `lib.rs`. Each module's interface is documented at
the top of its own file.

```mermaid
flowchart TD
  lib["lib: a torrent's lifecycle<br/>Wants × Phase, decide / next / answer"]
  moving["moving: a Move's stages"]
  ladder["moving::ladder: may it start"]
  gate["gate: whose file is it"]
  seeding["seeding: limits and rounds"]
  disk["disk: what a size check found (data)"]
  counting["counting: what progress counts"]
  streaming["streaming: which files stream"]
  lib --> disk
  lib --> moving
  lib --> seeding
  moving --> disk
  moving --> ladder
  ladder --> lib
  gate --> disk
  gate --> lib
  disk --> gate
  seeding --> lib
  streaming --> lib
```

## The torrent's lifecycle (`lib`)

A torrent's lifecycle, the engine's and the GUI's fake's: what's wanted, its phase, `decide`, `next` and `answer` (what each action would do now, #89) ([ADR 0006](../docs/adr/0006-torrent-lifecycle-as-an-actor.md)).

## A Move's stages (`moving`)

`moving`: a Move's stages (#24: taken out of librqbit, copying, removing the old, or restoring; a Rename, #331, is a Move within its destination under a new name), the engine's and the fake's (with `moving::ladder`, #526: whether a Move or a Rename starts at all, its refusals in their order, a file missing, the folder, the name, another torrent's files, something not a folder on the way, a clash, one copy over facts gathered up front (`moving::Asked`: its files, the folder, what's at its new name and at its new paths, each required), which the engine reads on disk, the fake on its pretend one and the engine model from its own; the caller names the torrent in the refusals that carry its name; and which clashing files an answer renames, under which names, with what's held, `ladder::renames`; the oracle keeps its own safety rule).


## What progress counts (`counting`)

`counting::counted` (#783): how much of each file is shown had, and the bar, over facts each caller works out as it knows them (`counting::Torrent`: whether it's halted, where its check is, whether librqbit holds it, and per file what librqbit has of it, its priority, where it is and whether its note differs; each required). It counts running torrents only (ADR 0015, rule 3): a halted one (`State::halted`: Unchecked, Missing files, Files don't match, Destination unavailable, Error) shows no number, of itself or any file. Of a running one, a file missing, unreadable, not its own or let go of counts none; one whose note differs counts none while librqbit doesn't hold the torrent (ADR 0014: no check read it); any other counts what librqbit says. The engine fills it from its actor, the fake from its pretend disk (no notes: none differs), the engine model from its own facts: the model checks facts, not counts.

## Seeding (`seeding`)

`seeding`: seeding limits, a round's count of what it uploaded and how long it seeded, and when it reached a limit.

## Streaming (`streaming`)

`streaming` (#126): which files Open streams to a player and which go on being streamed, and the one list of the kinds that can be (video only, for now).

## What a size check finds (`disk`)

What a size check finds as plain data (`disk`), and rule 10's compare at a start (`differs_at_start`): only the file a note names, of the size and settled modified time it keeps (`Kept`), starts its torrent without a Check. The engine reads both from disk; the fake makes them up.

## The gate (`gate`)

`gate`: the gate's decisions over plain facts (#374, [ADR 0015](../docs/adr/0015-one-model-for-files.md)), the engine's and the fake's: what a check's end finds of each file (`judged`: its own or not, from what it reads now: a piece that matches, other bytes, the note, an empty file; no memory of earlier checks), and what a Delete, a Move (`takes`: every file if each at its path is noted, else only the noted) and Replace take. Rule 6's stub (`off`, `off_read`: whether a file set Off is the torrent's where it is, is read first, or is a stub in Phantom's folder) and rule 2's charge of a piece shared with a file that changed since noted (`charged`, over `disk::changed_since_noted`, #912).

The decisions on a file read without its bytes are rows in these tables, each row with the rule (1–10) it implements (`off` and `as_kept` are beside them):

- `judge(noted, reading) -> Own | Theirs`: a check's verdict on one file (rule 2), from what its pieces sum up to (`Found::add`, `Found::reading`).
- `may(act, file) -> Allow | Deny(Status)`: one file. `act` is Make, Write or Adopt (the grant), Carry or PlaceOver (a Move; whether the copy's staged name is still there decides if the same file at the path is its landed rename or the person's link, #863), TrashOrRemove (a Delete) or Vouch (a note kept anew, rule 10, asked only of a file written since). The grant's rows also read whether a noted file of the torrent is gone (`File::gone`, #864): then nothing is made or written.
- `may_start(torrent)`: whether librqbit may run a torrent, decided once, before any file is granted (its drive away, a let-go, a file that can't be its own as it was, a check not noted yet).
- `resumes(as_kept, pieces)`: rule 10's compare, the same at a start, a Move's end, a destination back and an undo.

The engine reads the facts and acts on the answer; `grant` is `may`'s Write, then Adopt rows.

## Tests

Each machine's table runs over every state × event pair from the `every!` samples (`samples.rs`,
feature `harness`); see [`machine`](../machine/src/lib.rs) for the harness.
