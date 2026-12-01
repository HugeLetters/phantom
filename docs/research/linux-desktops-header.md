# The Linux header on desktops other than GNOME

Does PR #601's header (Phantom's own band holding the window buttons, the toolbar and a ☰ menu)
work only on GNOME? Research done 2026-11-29 against Rune at the pinned `2f15e4a`. `R` below means
`~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/2f15e4a/crates/rune/src`. Everything here comes from
reading code and the compositors' own sources and docs. None of it was run on a desktop yet: the
last section lists what can be run, and what can't.

## The short answer

No. The header doesn't look at the desktop. **Rune decides the frame from the Wayland protocol, once
per process:** it draws its own frame only on Wayland, and only when the compositor doesn't
advertise `zxdg_decoration_manager_v1`. Everywhere else the system's frame stays, the insets are
zero, and #601's band shows no buttons, with the ☰ at its left end. That is already the policy
proposed at the end. Two things are wrong: the adapter is named `Gnome`, and one class of
compositor (Wayfire with `force_preferred_decoration_mode = true`, not its default) ends up with two bars.

## How it decides (Rune)

- **The choice:** `titlebar::linux::choose` (`R/window/titlebar/linux.rs:148-169`) returns false
  unless the display is Wayland. `RUNE_LINUX_FRAME=0/1` forces it off or on, **on Wayland only**,
  because the X11 check runs first. Otherwise it returns true exactly when the registry has no
  `zxdg_decoration_manager_v1`. A true result opens the window `with_decorations(false)`
  (`R/window/host/create.rs:95`). The result is cached for the whole process (`CHOSEN`).
- **Without its own frame**, the window keeps winit's decorations. On Wayland winit asks the
  compositor for server-side decorations whenever decorations are on
  (`vendor/winit/src/platform_impl/linux/wayland/window/state.rs:1094-1099`). If the compositor
  answers `client_side`, winit draws sctk-adwaita's grey bar (`state.rs:318-345`). On X11 the
  window manager draws the frame. In every one of these cases `ChromeInsets` is 0 and no caption
  buttons are drawn (`R/window/chrome.rs:136-176`).
- **The button layout:** read only from the XDG Settings portal, key
  `org.gnome.desktop.wm.preferences` `button-layout`, and only when `WAYLAND_DISPLAY` is set
  (`R/platform/portal_appearance.rs:592-597`, with change signals at `:670`). There is no direct
  GSettings fallback. Without an answer, the layout is minimize, maximize, close at the right
  (`ButtonLayout::default`, `linux.rs:33-37`). `parse` puts all the buttons on the side that has
  close (`linux.rs:44-68`). The buttons are always Rune's round, GNOME-style ones.
  - xdg-desktop-portal-gtk serves that namespace from GSettings (its `schemas[]` lists
    `org.gnome.desktop.wm.preferences`,
    [settings.c](https://github.com/flatpak/xdg-desktop-portal-gtk/blob/main/src/settings.c)).
    Where it's installed, the schema's default `appmenu:close` (close alone) applies unless the
    user changed it.
  - xdg-desktop-portal-kde serves `org.freedesktop.appearance` and `org.kde.kdeglobals.*`, not
    GNOME's key
    ([settings.cpp](https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/blob/master/src/settings.cpp)).
    KDE keeps its button order in KWin's own config.
- **Drag, double-click, right-click:** these work on the band's free room with any frame. The press
  path has no frame check (`R/runtime/input/pointer.rs:428-436`). A drag starts after 8 pt of motion
  (`titlebar.rs:97-108`), through winit's `drag_window` (`xdg_toplevel.move` on Wayland,
  `_NET_WM_MOVERESIZE` on X11). A double-click toggles maximize (`chrome.rs:204-219`), and a window
  manager that doesn't maximize ignores it. The right-click menu is `xdg_toplevel.show_window_menu`
  on Wayland. On X11 it's `_GTK_SHOW_WINDOW_MENU`, sent only when the window manager lists it in
  `_NET_SUPPORTED` (Mutter, KWin, Xfwm and others; `R/platform/x11/window_menu.rs`,
  `chrome.rs:236-283`). If the window manager doesn't list it, a right-click does nothing.
- **Resize edges** are Rune's only in its own frame, and only on sides the compositor hasn't tiled
  (`Caption::own_frame`, `R/window/titlebar.rs:309-327`).

## Phantom's #601 seam

`gui/src/platform/header.rs` (branch `0-linux-header-menu`):

- `os()` picks the adapter **by OS** (`cfg`): anything that isn't macOS or Windows gets `Gnome`. It
  never reads `XDG_CURRENT_DESKTOP`.
- `Gnome::install` always calls `App::titlebar`, and Rune decides as described above.
  `Gnome::buttons` reads `chrome_insets()`: leading > 0 means the buttons are on the left, else on
  the right with the trailing width. With the native frame that gives `Right, 0`, and the band
  (`views/toolbar.rs:144-164`) then puts the ☰ at the left, with nothing set aside for buttons.
  `menu()` is always true.
- So `Gnome` actually means "Linux, frame chosen by Rune". The name and part of its doc are
  misleading; the behaviour is general.

## Desktop by desktop

`zxdg_decoration_manager_v1` support is from
[Wayland Explorer's compositor table](https://wayland.app/protocols/xdg-decoration-unstable-v1#compositor-support).

| Setup | What #601 does | Right? |
|---|---|---|
| **GNOME Wayland** (Mutter: no xdg-decoration) | Rune's own frame. The buttons follow `button-layout` through the portal, ☰ at the other end, resize edges, drag, double-click and window menu | Yes. This is the tested case |
| **GNOME on Xorg** | The session is gone: GNOME 50 removed the X11 session and Mutter's X11 backend ([gnome-session 50.alpha NEWS](https://download.gnome.org/sources/gnome-session/50/gnome-session-50.alpha.news), [removal FAQ](https://blogs.gnome.org/alatiera/2025/06/23/x11-session-removal-faq/)). The laptop (Ubuntu 26.04, GNOME 50.1) has only `ubuntu.desktop` under `wayland-sessions`. On older GNOME, or under Xwayland, Mutter's title bar sits above the band, which has no buttons and the ☰ at the left | Acceptable (two bars, nothing missing). Not worth work |
| **KDE Plasma Wayland** (KWin has xdg-decoration) | KWin's title bar, in KDE's button order, above the band. No Phantom buttons, ☰ at the left. KDE's order never has to be read | Yes |
| **KDE X11**, **Xfce, Cinnamon, MATE** (X11: xfwm4, Muffin, Marco) | The window manager's frame and buttons, in its own order, above the band. ☰ at the left. The window menu on right-click where the window manager lists `_GTK_SHOW_WINDOW_MENU` | Yes |
| **sway** (xdg-decoration) | Server-side. sway honours a request for client-side only on floating windows ([xdg_decoration.c](https://github.com/swaywm/sway/blob/master/sway/xdg_decoration.c)), and winit asks for server-side. So sway's own border or title, a band with no buttons, ☰ at the left | Yes |
| **Hyprland** (xdg-decoration) | Always answers `server_side` and draws no title bar ([XDGDecoration.cpp](https://github.com/hyprwm/Hyprland/blob/main/src/protocols/XDGDecoration.cpp)). Band with no buttons, ☰ at the left | Yes |
| **i3** (X11) | i3's own title or border. Band with no buttons, ☰ at the left. Double-click and the window menu do nothing (i3 doesn't maximize or advertise the menu). Drag only matters for floating windows | Yes |
| **No xdg-decoration: Weston, Muffin on Wayland, niri without `prefer-no-csd`** | Rune's own frame and buttons. The layout comes from portal-gtk if it's installed, else minimize, maximize, close at the right. niri hides the global when it wants client-side decorations ([niri xdg_shell.rs](https://github.com/YaLTeR/niri/blob/main/src/handlers/xdg_shell.rs), [prefer-no-csd](https://github.com/YaLTeR/niri/wiki/Configuration:-Miscellaneous#prefer-no-csd)). That's where GTK apps also draw their own buttons, so ours belong there too | Yes. The buttons are GNOME-styled everywhere |
| **Has xdg-decoration but answers `client_side`: Wayfire with `[workarounds] force_preferred_decoration_mode = true`** (its default config honours the client's request, so Rune gets `server_side` and there is one bar: seen on Wayfire 0.10.0, evidence in `coordination/rune-decoration-mode-issue.md`, a local note); any compositor may override per spec ("the compositor can decide not to use the client's mode") | Rune saw the global and kept winit's frame, so **sctk-adwaita's grey bar sits above Phantom's band**: two bars, the buttons on the grey one | **Breaks (cosmetic).** It works, but it's the look #601 set out to avoid |

On the tiling question: a band with buttons appears only where the compositor wants the client to
draw its own frame. On sway, Hyprland and i3 the band shows no buttons. So "no buttons on tiling
WMs" already holds, without detecting a tiling WM.

## Recommended policy (small, and mostly in place)

1. **Use our own frame wherever the compositor leaves decorations to the client.** Otherwise, keep
   the system's frame and put the band below it, with no buttons and the ☰ at the toolbar's start.
   That's what #601 already does through `chrome_insets`, so keep it. **Never branch on
   `XDG_CURRENT_DESKTOP`.** Desktop names don't tell you the decoration mode (Wayfire, niri, KWin
   window rules), and the protocol does.
2. **Rename `Gnome` to `Linux`** (or `OwnOrSystemFrame`), and correct its doc: Rune's frame where
   the compositor draws none, otherwise the system's frame and no buttons. Add a band test for the
   `Right, 0` case (☰ at the left, no room kept for buttons) so the fallback has a guard.
   `Still::gnome` keeps its name, since it models GNOME's layouts.
3. **One Rune issue, for the forced-Wayfire case (not Wayfire's default):** decide from the decoration mode the compositor actually
   configures (`last_configure.decoration_mode`), not from whether the global exists. On a
   `client_side` answer, drop winit's frame and draw Rune's. Until that lands,
   `RUNE_LINUX_FRAME=1` is the workaround. Low priority.
4. **Not worth doing:** a self-drawn frame on X11 (needs `_MOTIF_WM_HINTS`, `_GTK_FRAME_EXTENTS`
   and shadows, and GNOME no longer has X11 at all), reading KWin's button order (KDE draws its own
   buttons), and hiding buttons on tiling compositors (the protocol already keeps them away).
5. A quirk to check by hand: in full screen Rune reports both insets as 0, so a left-side layout's ☰
   moves from the right to the left. That's cosmetic. A fix would need Rune to report the layout's
   side while the buttons are hidden.

## Testing on the laptop (Ubuntu 26.04, GNOME 50.1 Wayland)

**Without packages:**

- GNOME Wayland, the own frame: the PR's manual checklist.
- **The compositor's frame kept:** `RUNE_LINUX_FRAME=0 phantom-gui`. sctk-adwaita's bar sits above a
  band with no buttons and the ☰ at the left. This reproduces the forced-Wayfire case exactly, and the
  fallback layout in general.
- **X11 with a real window manager:** `env -u WAYLAND_DISPLAY phantom-gui` runs it under Xwayland,
  where Mutter decorates it as an X11 window manager. That stands in for KDE X11, Xfce, Cinnamon and
  MATE: the system's frame, drag through `_NET_WM_MOVERESIZE`, and the window menu through
  `_GTK_SHOW_WINDOW_MENU`.
- **X11 with no window manager:** `Xephyr :2` (installed), then `DISPLAY=:2 env -u WAYLAND_DISPLAY
  phantom-gui`. No frame at all, which is the worst case for an undecorated tiling setup: close
  through ☰ ▸ Quit or Ctrl+Q. `Xvfb`/`xvfb-run` are installed too, for headless runs.
- There's no GNOME on Xorg session to log in to: GNOME 50 removed it.

**Each of these needs a package, so the user's OK.** All can run nested in a window inside the
GNOME session:

| Package (Ubuntu 26.04 candidate) | Shows |
|---|---|
| `sway` 1.11 | xdg-decoration, server-side, tiling: band without buttons |
| `weston` 14 | no xdg-decoration: Rune's frame off GNOME, default layout without portal-gtk |
| `wayfire` 0.10 | its default: one bar (`server_side`). With `force_preferred_decoration_mode = true`, `client_side`: the two-bar case |
| `labwc` 0.9 | floating wlroots with server-side frames (like Openbox) |
| `hyprland` 0.53 | always server-side, no title bar |
| `i3` 4.25, `xfwm4` 4.20, `openbox` 3.6 (in Xephyr) | tiling and floating X11 window managers |
| `kwin-wayland` 6.6 | KDE's frame and button order (a large install) |
| `mutter-dev-bin` 50.1 | a nested GNOME (`--devkit`) for tests that leave the real session alone |

niri isn't packaged for 26.04.
