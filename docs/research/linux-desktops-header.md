# The Linux header on desktops other than GNOME

Phantom's band in the header works on every desktop because it never asks which one it is: Rune decides the frame from
the Wayland protocol (`band.rs`, `Linux`). Read from Rune and the compositors' sources on 29 November 2026, and seen on
GNOME and Wayfire 0.10; the other desktops weren't run.

| | The frame | The band |
|---|---|---|
| GNOME, Weston, niri by default: the compositor offers no `zxdg_decoration_manager_v1` | Rune's own | has the window buttons, where the portal's GNOME `button-layout` puts them |
| KDE, sway, Hyprland, and everything on X11 (Xfce, Cinnamon, MATE, i3) | the system's, above the band | no buttons, the ☰ at its start |
| A compositor that offers it and then answers `client_side` | winit's grey bar, above the band: two bars | as above. A known limit, below |

So a tiling desktop shows no buttons without being told apart.

## Turned down

- **Going by the desktop's name** (`XDG_CURRENT_DESKTOP`): it doesn't say who draws the frame, and the protocol does.
- **Our own frame on X11:** it needs hints and shadows of its own, and GNOME has no X11 session any more.
- **Reading KDE's button order:** KDE draws its own buttons.

## Try it without another desktop

- `RUNE_LINUX_FRAME=0 phantom-gui`: the system's frame kept, which is also the case with two bars.
- `env -u WAYLAND_DISPLAY phantom-gui`: X11, decorated by GNOME's own window manager. In `Xephyr`, with none at all.

## Seen on Wayfire 0.10

Two bars appear only with `[workarounds] force_preferred_decoration_mode = true`; its default config shows one. Not
reported to Rune. If anyone hits it, this is the report:

> **Wayland: `App::titlebar` keeps winit's frame when the compositor offers xdg-decoration but configures `client_side`, so two bars show**
>
> Rune decides whether to draw its own frame from whether the compositor advertises `zxdg_decoration_manager_v1`, not from
> the mode it configures. The protocol lets a compositor advertise it and still answer `client_side`.
>
> **Expected:** go by `last_configure.decoration_mode`. On `server_side` keep the compositor's frame; on `client_side` drop
> winit's frame and draw Rune's own.
>
> **Steps:** run an app with `App::titlebar` under Wayfire with the setting above. sctk-adwaita's title bar is above the app's.
> In `WAYLAND_DEBUG=1`: `set_mode(2)`, then `zxdg_toplevel_decoration_v1.configure(1)`, then buffers on winit's 5 subsurfaces.
> `RUNE_LINUX_FRAME=1` works around it. Rune `2f15e4a`, winit 0.30.13, Wayfire 0.10.0.
