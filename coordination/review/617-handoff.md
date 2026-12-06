# #617 handoff (PR #948, branch 617-formal-checks)

Done, CI all green (Lint, Linux, macOS, Windows, Long runs):
- Stateright model of the connection machine: client/src/connection/explore.rs (0.2 s, 7,013 states; catches pre-#598).
- Verus proofs of the gate: formal/gate/{extract.py,proofs.rs,verify.sh}, 27 lemmas, 2 s on the laptop.
- Mutation audit: formal/mutate.py + formal/mutants.py. Link: 13/14 caught. Gate: 17/17 (unit tables 15/17).
- Write-up: docs/research/formal-checks.md. PR is still a draft and not merged: the user reviews it (new dev-dep stateright, Verus tooling).

Left:
- `gh pr ready 948` once the user has looked; then the user approves the merge (new dependency).
- Optional, not started: cargo-mutants over gate/machines; a Verus CI job (doc recommends review-time only for now).

Resume: worktree ../formal-checks. Verus is at ~/tools/verus on hp-laptop (toolchain 1.100.0).
Re-run: `formal/gate/verify.sh`; `python3 formal/mutate.py link|gate [NAME...]` (logs in $TMPDIR/mutants).
No laptop runs are in flight.
