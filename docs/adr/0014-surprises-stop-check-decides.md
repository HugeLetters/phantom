# Surprises stop; Check decides

Status: accepted; amended by [ADR 0015](0015-one-model-for-files.md), which replaces its bar, zero-piece rule, Move refusal, cancelled-check rule, crash handling of undo and Delete, and undo after a re-download. Amends [ADR 0008](0008-undo-is-inverse-commands-in-the-service.md): its no-check undo, all-or-nothing undo, crash-finishing and trashed-file reading are superseded, as marked there.

## Context

Most of Phantom's file recovery was built before the gate (#374), when stopping wasn't safe: librqbit writes over whatever sits at a path, so a torrent left with an unexpected file there could destroy it. So each surprise got its own path that went on, or restored something, without a Check: undo with no rehash, all-or-nothing undo, undos and Deletes finished after a crash, trashed files read and seeded from the Trash, the Trash watched for emptied files, kept-aside parts of trashed files, Move special cases. ADR 0008 rejected "finish an undo with what's back" for exactly this reason.

That convenience recovery is about a third of the file code (~3,300 implementation and ~6,500 test lines) and caused 24 of the area's ~54 bug issues, most of its flaky tests, and much of the drift between the engine model and the engine (13 "Engine model: …" issues). Each path needs its own crash points, model step, oracle routes and race cases, and every gate PR has to integrate trashed files (`in_trash`, `put_back`, `follow`). Estimates from a reading of the code, ±30%.

The gate makes stopping safe: nothing writes into a file Phantom hasn't verified, so "stop and let Check decide" can't destroy data.

## Decision

**A surprise stops the torrent in a named state; Check or Resume reads the disk and continues.** The states:

- **Missing files**: something it gets is absent.
- **Files don't match**: something there isn't Phantom's own, or doesn't hash.
- **Destination unavailable**: its destination can't be reached.
- **Error**: anything else, such as a Delete that couldn't finish.

Two things still happen without a press, as neither can lose data: a destination that comes back follows rule 10's compare (ADR 0015, #851): it is checked only if a file differs, and an Off file found gone loses its pieces.

**Only the person's Check or Resume gets a gone file from nothing** (#757, #688). A file Phantom made or a check read, gone when the torrent is added back to librqbit (a Move, a start, a let-go, an undo, its destination back) or when any other check reads it, is Missing files: the grant never makes a file a note names, and a check the person didn't ask for keeps that note.

**Every safety rule stays:** Phantom writes into no file it hasn't verified, erases nothing (it only moves files to the Trash), and the gate denies by default. Its decisions on #374 stand. So do Undo and Move to Trash as features, the undo stack and its rules (ADR 0008), Move's write-ahead rollback, `places.rs`, the oracle, and `parts.rs` for Off and ungranted files.

**What goes:**

- **Undo without a Check.** Every undo of a Remove, Delete or Move to Trash ends in a Check of the whole torrent: it rehashes instead of seeding at once.
- **All-or-nothing undo and crash-finishing.** An undo refused before anything moves still changes nothing. One that fails or is cut short by a crash after it began leaves what came back, and the Check shows the rest as Missing files. A Delete that can't finish leaves its torrent listed in Error; Delete again finishes it. (*Amended by [ADR 0015](0015-one-model-for-files.md): a Delete cut short by a crash is finished at the next start; if it can't be then, it fails like any Delete.*) Absorbed entries go.
- **Reading trashed files.** Move to Trash closes the file and forgets its pieces at once (one let-go); nothing is read or seeded from the Trash, so the Trash isn't watched. A piece that was on its way as a file went to the Trash may still leave bytes of it kept aside. They're never written into the file in the Trash. They go into it once it's back and the torrent's own again, even while the torrent is stopped, and until then the torrent isn't Done ([#1640](https://github.com/HugeLetters/phantom/issues/1640)).
- **Move special cases.** No Move or Rename while any file the torrent gets is missing on disk, whatever it's doing: one rule, read from the files as a size check finds them just before ("Check first", or during a check "wait for the check to finish"). Any surprise mid-move rolls it back, and the torrent shows Missing files.
- **#372's crash record** of which files were missing: the gate's note decides after a crash.
- **The in-run "is it back?" check** (`Seen`, `check_ended`, a check's `returning` files): a file put at a missing file's path while the torrent runs is checked, and the gate judges it, as after a crash or a stop. Another file there shows Files don't match, as it does after a restart, where it showed Missing files.
- **#361 and gate PR 7** ("notes may skip checks") are parked, to revisit only if check time becomes a real complaint.

**Undo after re-downloading a trashed file is allowed.** A file the user trashed and then set Normal again is downloaded anew at its path. If the thing at the path is Phantom's own new download (the gate's file note says Phantom made it), ⌘Z moves that new copy to the Trash (never erased), puts the old copy back, restores the priorities and runs a Check. Anything else at the path (the user's own file, or one Phantom can't vouch for) refuses the undo, and the old copy stays in the Trash for Finder's Put Back.

**Three rules of the gate, decided in gate PR 6's review:**

- **A piece made of zero bytes alone isn't proof.** A check takes a file for the torrent's when it finds enough of it, but a piece of zeros proves nothing of whose a file is: any file of zeros holds it (a disk image, a preallocated file). Such pieces count for nothing, so a file whose only matching pieces are zeros has none, and doesn't match (or, empty with no note, is the torrent's to download into, as any empty file). Phantom's storage sees every piece a check reads, so it tells them without reading anything again. The cost: a torrent whose own file is all zeros, added over it, doesn't match until Download over them.
- **Download over them is refused for a file another torrent in the list owns** (its note names it), naming that torrent ("Used by …"): moving it to the Trash would take a file another torrent seeds or downloads. Refused whole, naming the first, when only some are: a press that did part of what it says would need its own wording, and the person can move the other torrent first.
- **A Move or a Rename of a torrent known to have files not its own takes only Phantom's**, as a Delete does: the person's stay where they are, and at the new place they're missing (Missing files, which Resume checks and downloads). A Move that carried them along would relocate the person's files, which they never asked. A Rename leaves the person's file at the old name, and the torrent missing that file under the new name: so its undo is refused first as any Rename while files are missing ("Check first"), and after a Check, which finds the file isn't missing (never had nor noted, it's downloaded under the new name), while the person's file is at the old name, as any Rename into a name that's taken ("path taken"). A file replaced by hand and never checked is still unknown, and goes with the rest, as #374 decided.

**The bar is the pieces that were had, not their bytes** (#374, decided after #621). A check takes a file for the torrent's only if it finds every piece of it that was had, plus any more (or, where none was had, one). A file holding as many of the torrent's bytes, but not a piece that was had, isn't the one that was: taking it, the grant would write what was kept aside of that piece over the person's bytes. The cost: a damaged copy of the torrent's own file, missing a piece that was had, doesn't match, and the person chooses Download over them.

## Consequences

What users see in each removed case:

- ⌘Z on a Delete or Remove: Checking before it seeds (about 1–2 GB/s on an SSD, 100–200 MB/s on a USB disk, so 1–15 min for 100 GB). Nothing downloads again.
- ⌘Z on a Move to Trash: the same Check.
- A trashed file stops seeding at once.
- An undo that fails partway or is cut short by a crash: the torrent comes back Missing files for what didn't return.
- A Delete that fails: the torrent stays listed in Error ("Couldn't move 2 files to the Trash"); Delete again. (One cut short by a crash is finished at the next start, as ADR 0015 says; one that can't be, as its drive is away or has no Trash, is that Error.)
- A Move while files are missing: refused, "Check first".
- Another file put at a missing file's path while the torrent runs: Files don't match, as after a restart (it said Missing files). Cancel check of that check leaves it Unchecked, as any cancelled check.
- A file replaced by hand before a Move to Trash or a Move: it goes with the rest (as #374 decided), and once it's back or moved the torrent shows Files don't match.
- A destination that comes back unchanged: follows rule 10's compare (ADR 0015, #851): it is checked only if a file differs.

**Risks.** Data loss: none by design, but only once the gate denies by default (PR 6), so the removals that depend on it come after it. Some code that looks like convenience also enforces a safety rule: `trashed.rs` keeps trashed files read-only, which closing the file at trash time replaces, and the oracle has to prove that. Slow checks are the real cost, for big torrents on slow disks; if users complain, the fix is one generic rule (PR 7: a file whose note matches keeps its pieces) for undo, restart and a returning drive alike.

**What it saves.** Roughly 2,500–3,500 implementation and 5,000–7,000 test lines, the bug class behind 24 issues, most of the flakes (Trash watching, background let-gos and kept parts race the actor and librqbit), engine model and race test runtime, and the review cost of every gate PR. It also avoids #361's ~5,000 lines and PR 7. Allowing the undo over a re-download keeps a small part of today's code (row 26 of the analysis, ~450 lines).

The no-migration rule applies: `undo.json` entries, `parts/` logs and the records' `letting_go` state change shape freely, and older ones are dropped.

## Considered options

- **Freeze:** finish the gate, add no new recovery case, keep the existing ones. Cheapest now, but keeps the code that causes most of the bugs.
- **Only the Trash simplification:** removes the worst-behaved code (#436, #383, #386, #396, #302) in one or two PRs, but keeps the no-check undo and crash-finishing, and their crash points.
- **Refuse an undo over a re-download**, as for any file at the path. Simpler, but the gate's note already tells Phantom's own copy apart, and the new copy goes to the Trash, so allowing it loses nothing.

## Plan

1. This ADR, with ADR 0008 marked.
2. Move to Trash forgets the file at once: close, let go of its pieces, trash; its undo puts back, restores priorities and runs a Check; Phantom's own new copy at the path goes to the Trash first (told as today until gate PR 5's note takes over), anything else refuses. Deletes most of `trashed.rs`, the Trash watching and trashed files' parts, and trims the oracle and model in the same PR.
3. Gate PRs 5 and 6 (notes, default deny, Files don't match), with no trashed files left to integrate; the new-copy check moves onto the note.
4. The old decision points come out, as #374 set the bar, with #372's crash record, the in-run "is it back?" check, and the Move special cases (refused while files are missing), closing #404 and the #373 class.
5. Every undo ends in a Check, and nothing is finished after a crash but a Delete (ADR 0015): an undo cut short leaves what happened, shown as Missing files, and Absorbed goes (it did, with #1032).
6. #361 and PR 7 stay parked.
