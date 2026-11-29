# Linux next to the Mac

What the Mac build has and the Linux build doesn't yet. [ADR 0005](adr/0005-macos-only-for-now.md)
is out of date; this is where the state is.

**Keeping it true:** a PR that changes what Linux does (adds, fixes or deliberately differs) updates
this file in the same PR. An item moves to *Carried over* only with the test or code that shows it
works there.

## Missing on Linux

| Feature | Where | Issue |
|---|---|---|
| Magnet links and `.torrent` files from the file manager: the hooks are wired, but the launcher declares no `x-scheme-handler/magnet` or `application/x-bittorrent` | `platform::open_url`, `platform::open_files`; the `.desktop` in `scripts/install-linux.sh` | none |
| Open and Show in Files: `SystemFinder` runs macOS's `open`, so on Linux the command fails | `platform::SystemFinder::show` | none |
| The menu bar: Rune's native menu is macOS-only, so Undo, Settings…, Quit and the App icon picker have no place in the window | `platform::menu_bar::sync` (does nothing off macOS) | #175 (parked) |
| The App icon you pick shows in the dock; the choice itself is kept | `platform::app_icon`; `main::app_icon` has no `show` off macOS | #564 |
| A menu entry the app writes itself, and a tarball to share | `scripts/package-linux.sh` (not on master) | #506, PR #546 |
| Keep-awake on GNOME: the service holds logind `idle` and `sleep` block locks (`systemd-inhibit --list`, checked 2026-11-29 on the laptop), but GNOME's `SessionManager.IsInhibited` (flags 4, 8) stays false and `GetInhibitors` is empty, so whether GNOME skips its idle suspend is unconfirmed. Settling it needs GNOME's own SessionManager (a direct zbus dependency); logind may refuse the `sleep` lock (seen over ssh: `InteractiveAuthorizationRequired`), and the code then holds `idle` alone (`prevent_with` tests) | `service/src/platform/linux.rs` `prevent_idle_sleep` | none |

## Carried over (checked)

| Feature | Shown by |
|---|---|
| Moving to the FreeDesktop trash, an undo putting back its own item | `service/src/engine/trash.rs`, `mod freedesktop` |
| Trash items returned or put back, `.trashinfo` kept in step | `platform::untrashed`, `platform::retrashed`; the same tests |
| Keeping awake while downloading (the logic) | `service/src/awake.rs`, `held_exactly_while_on_and_downloading` |
| A folder's disk and free space | `platform::disk` (`statvfs`); `service/src/engine/space.rs` tests |
| A rename that never replaces | `platform::rename_excl` (`renameat2`); `service/src/engine/tests/moving.rs` |
| One GUI at a time; a second launch brings the main window back (#521) | `gui/src/platform/instance.rs`, `a_gui_on_another_data_dir_is_another_instance`; `on_reopen` in `gui/src/main.rs` |
| One window in the dock at launch: Settings' window is made when it first opens, not hidden (#584) | `main`'s `windowless()` off macOS; `gui/tests/settings_window.rs`; the PR's `WAYLAND_DEBUG` trace |
| Settings opens at the size it was left at | `model::settings::size`; `gui/src/tests/settings/size.rs` |
| The app id, the launcher's name and the bundle id are one | `instance.rs`, `the_launcher_is_named_after_the_app_id`, `the_app_id_is_the_bundle_id` |
| Ctrl as the primary key; the palette on Ctrl+P (#516) | `gui/src/shortcuts.rs`, `hints_read_with_ctrl_on_linux`; `gui/src/tests/palette.rs`, `ctrl_p_opens_the_palette` |
| The App icon choice, added images and tints kept in `gui.json` (#544) | `gui/src/main.rs` `kept_app_icon`; `gui/src/tests/settings.rs` |
| The data folder under `XDG_DATA_HOME`; a headless run leaves it untouched | `proto::data_dir`; `gui/tests/headless_isolation.rs` |
| Restart after an update runs the binary again | `platform::relaunch_command`, `a_restart_waits_for_the_exit_then_opens_the_bundle_or_runs_the_binary_again` |
| The service, protocol and CLI | `cargo nextest run --workspace` runs on Linux ([#504](https://github.com/HugeLetters/phantom/pull/504), `scripts/heavy.sh`) |
| The GUI builds without warnings (#550) | macOS-only code is `cfg`-gated; the Linux build is the check |
| Installing for the current user | `scripts/install-linux.sh` (the Mac's is `scripts/install-mac.sh`) |

## Different on purpose

| Mac | Linux | Where |
|---|---|---|
| ⌘ | Ctrl | `gui/src/shortcuts.rs` |
| Remove ⌫, Delete ⌘⌫ | Remove Delete, Delete Ctrl+Delete (Backspace stays text's) | `gui/src/shortcuts.rs`; [GUIDELINES](../gui/GUIDELINES.md#platforms) |
| Reveal in Finder | Show in Files, found also by "reveal" | `client::display::reveal`, `REVEAL_KEYWORDS` in `gui/src/commands.rs` |
| The bundle is the menu entry, the icon and the open handlers | The app writes its own `.desktop` and icon | #506, PR #546 |
| Commands in the menu bar | Commands in the palette and shortcuts | `gui/src/commands.rs` (`when`), #175 |
| A volume's name and free space from Finder | The mount's name and `statvfs`'s free space | `platform::finder` |
| Names compared Unicode-composed (NFC), `F_FULLFSYNC` | Names as they are, `fsync` | `platform::normalized`, `platform::full_fsync` |
| One process per bundle, by macOS | One per app id on the session bus, by Rune | `platform::instance::claim` |
| Data in `~/Library/Application Support/Phantom` | `$XDG_DATA_HOME/phantom` (`~/.local/share/phantom`) | `proto::data_dir` |
| Settings keeps its size and place (AppKit's frame autosave) | Settings keeps its size; GNOME places it, as Wayland lets no app place its windows | `platform::remember_frame`; `model::settings::size` |
