# Persona 5 themes: the design (#11)

The design for Phantom's two Persona 5 themes:
- **Persona 5: Phantom Thieves**, red, black and white, after the game's menus;
- **Persona 5: Jose's shop**, blue and yellow, after the shop in the game.

| | |
|---|---|
| [SPEC.md](SPEC.md) | every element of both themes: colors, fonts, states, motion timings |
| [reference/](reference/) | stills of both, and the clips of rows coming and going |
| [`thieves/`](../../thieves/src/lib.rs), [`gui/src/style/jose/`](../../gui/src/style/jose/mod.rs) | the code of each |
| [ADR 0009](../../docs/adr/0009-persona-themes-drawn-in-code.md) | the themes are drawn in code, with a generated texture for the nebulae |
| [ADR 0010](../../docs/adr/0010-component-state-as-eased-amounts.md) | component state is drawn from eased amounts, never per state |
| [ITERATING.md](ITERATING.md) | what made the design rounds fast or slow, for the next theme |

![Phantom Thieves](reference/phantom-thieves.png)
![Phantom Thieves' parts](reference/phantom-thieves-parts.png)
![Jose's shop](reference/jose-shop.png)
![Jose's shop's parts](reference/jose-shop-parts.png)

## Game references, local only

The game footage, screenshots and pattern crops behind these designs are copyrighted, and must
never be published: not in this repo, an issue, or the PR. They live in their own git repo,
`~/projects/personal/phantom/design-reference`. It has no remote, and its `pre-push` hook refuses
every push. It has a folder per game; `persona5/NOTES.md` says what each file shows and which element of ours it informed.

The repo sits outside every worktree, so removing a worktree can't delete it.
