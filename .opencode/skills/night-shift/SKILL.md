---
name: night-shift
description: Keep Phantom moving while the user is away ("night shift", "I'm away", "work while I sleep"), and have a morning review ready on the desk.
---

# Night shift (Phantom)

The user is away for hours and can't answer. Work through Phantom's issues, land technical work,
build approved UX work up to review, and have it all waiting on the desk for the morning. Don't wait
for answers: every open question goes to the desk with a recommendation.

## Start

1. **Read the quota:** the 5-hour and 7-day windows left on the subscription, by whatever means
   the machine offers that spends no tokens.
2. **Read the rules:** `AGENTS.md` and `docs/agent-workflow.md` (step 3c for bug fixes, step 4 for
   tests and merging).
3. **Build the queue,** in this order:
   1. bugs that touch the user's files
   2. approved decisions not built yet (desk entries the user answered, issues with a "Decided:" line)
   3. open issues and review findings
   4. paused work (WIP branches)

   Leave out anything a pending desk decision could throw away.
4. **Give the Mac a second build slot:** create `coordination/night-shift` in the main checkout
   (git-ignored; first line an optional note). `scripts/heavy.sh` then runs 2 Mac runs at once, else 1.
5. **Post one desk entry, "Night shift: the plan":** the queue, and what waits for the user.

## Work the queue

| Kind of work | What happens |
|---|---|
| **Technical:** refactors, tests, tooling, docs, CI, flakes, fixes nobody would see | build it and **merge** it through `scripts/land.sh <pr>` once CI is green |
| **A bug touching the user's files** | fix it at once; the PR waits **for the morning**, with what a person sees before and after |
| **UX, behaviour or wording** the user already approved | build it to **ready for review** (PR open, CI green, before/after stills from the headless GUI, open questions listed), and don't merge |
| **A new design question** found on the way | write it up on the desk with options and a recommendation; don't build |

**Phantom's rules still hold:**
- **A bug fix names the rule it restores** (step 3c). A fix that adds state, flags, branches or model
  rules waits for the user. Two or more sibling cases get a class write-up, not fixes.
- **A seam change** (public types, crate boundaries, protocol, stored data, shared rules) is a sketch
  on the desk, never code.
- **CI failures** are triaged by causes, not cases: a Long runs failure matching a cause in #773 gets
  one line there, a known flake one line on its issue. Nothing about these reaches the desk.
- **Merges** go only through `scripts/land.sh`, never `gh pr merge`.
- **Anything that runs a Phantom binary** sets a temp `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR` on
  every command.
- **Work is saved as commits** on its branch, never `git stash`. Check `git diff origin/master...HEAD`
  before pushing.
- **Heavy builds** go to the laptop through `scripts/heavy.sh` when it answers.

**Always for the user:**
- new dependencies, or installs on either machine
- data-format changes (the record, `undo.json`, `gui.json`, settings)
- anything public or hard to undo: posts, upstream PRs, deleting branches or data that isn't yours
- anything that pops a prompt on the user's screen (sudo, `sfltool`, the keychain). If one is
  already waiting, cancel it.

**Quota:** read it again whenever an agent reports back. Start no new agent below 25% of the 5-hour
window or below 10% of the week; then stop starting work and write the morning summary. There's no
nightly budget: work done tonight or tomorrow costs the same, and other sessions share the quota.
Run one or two agents at a time.

**Agents:** brief each with the full context and the rules above. They report to you, never to the
desk. Start a fresh agent when one grows large.

## Morning

The night ends when the queue is done, the quota reaches its floor, the rest waits on the user, or it's daytime and the user starts answering on the desk. First delete
`coordination/night-shift`, once no run holds the second slot (`/tmp/phantom-heavy.2`: `lsof` shows no
holder). Post one desk entry, **"Morning summary"**:
1. **to review,** most important first: PRs with stills, design write-ups, decisions
2. **merged:** PR numbers, one line each
3. **paused,** and why
4. **new findings** that aren't urgent
5. **for the user to check by hand**
6. **quota** used overnight, and what's left

Each item to review also gets its own desk entry, so the user can answer one at a time. Every PR or
issue named on the desk is a link to GitHub.
