# Linux and Windows next to the Mac

What the Mac build has and the Linux build doesn't yet, what neither can do, and, last, the **Windows gaps**: Windows
has no build, only a type-check ([ADR 0005](adr/0005-macos-only-for-now.md)).

**Keeping it true:** a PR that changes what Linux does (adds, fixes or deliberately differs) updates
this file in the same PR. An item moves to *Carried over* only with the test or code that shows it
works there.

## Missing on Linux

| Feature | Where | Issue |
|---|---|---|
| The Settings window's band: it keeps the compositor's frame (winit's grey bar on GNOME); only the main window has Phantom's band | `main.rs`, `settings_app` (no `WindowFrame`) | none |
| About Phantom (the Mac's is AppKit's): the main menu leaves it out | `menu_bar::Elsewhere::MacOnly` | none |
| Desktops other than GNOME, from reading Rune and the compositors, not run on one ([research](research/linux-desktops-header.md)). **Wayfire** with `[workarounds] force_preferred_decoration_mode = true` (xdg-decoration answering `client_side`; its default config answers `server_side`, one bar, as seen on 0.10.0: the research's "Seen on Wayfire 0.10") gets winit's grey bar above the band: two bars, the buttons on the grey one: a known limit, not reported to Rune (the draft is in the research's "Seen on Wayfire 0.10"); `RUNE_LINUX_FRAME=1` works around it, and a Rune change would fix it | `gui/src/platform/band.rs`, `Linux`; Rune's `titlebar::linux::choose` | none |
| The ☰'s side when the window opens in full screen with the buttons at the left: Rune reports no insets there, so the ☰ is at the left (the default layout's buttons are at the right) until the window has been out of full screen | `Linux::buttons` | none |
| A `button-layout` that splits the window buttons across both sides (`close:minimize,maximize`): Rune draws one side's only, the one with close on it, else the one with more | `Still::gnome` copies Rune's `ButtonLayout::parse`; Rune's `linux.rs` | none; recheck with Rune's update (#599) |
| Keep-awake on GNOME: the service holds logind `idle` and `sleep` block locks (`systemd-inhibit --list`, checked 2026-11-29 on the laptop), but GNOME's `SessionManager.IsInhibited` (flags 4, 8) stays false and `GetInhibitors` is empty, so whether GNOME skips its idle suspend is unconfirmed. Settling it needs GNOME's own SessionManager (a direct zbus dependency); logind may refuse the `sleep` lock (seen over ssh: `InteractiveAuthorizationRequired`), and the service then holds `idle` alone (`awake::hold_first` tests) | `service/src/platform/linux.rs` `prevent_idle_sleep`, `service/src/awake.rs` `hold_first` | none |

## On neither

| Limit | Where | Issue |
|---|---|---|
| A drive mounted by hand, or by a tool that names its mount point nowhere (`sudo mount`, `mount_smbfs`, `sshfs`, `rclone`): on Linux anywhere but where desktops mount, on the Mac anywhere but `/Volumes`. If the destination is the mount point itself, the empty folder left once the drive is out is taken for it: a torrent with files there shows Missing files, Resume or an Add downloads onto the system's disk, and a file set Off may stop being offered. Nothing on the drive is changed. The system's list of mounts doesn't name a drive that's out, so asking it wouldn't help. Use a folder on the drive (`~/nas/films`) as the destination: it goes with the drive, so it's Destination unavailable. On Linux the empty mount point can be locked too (`sudo chattr +i /mnt/x`) | `platform::drive`; `macos.rs`, `mounts.rs` | [#1657](https://github.com/HugeLetters/phantom/issues/1657) |

## Carried over (checked)

| Feature | Shown by |
|---|---|
| Moving to the FreeDesktop trash, an undo putting back its own item | `service/src/engine/trash.rs`, `mod freedesktop` |
| Trash items returned or put back, `.trashinfo` kept in step | `platform::untrashed`, `platform::retrashed`; the same tests |
| Nothing goes to a trash on another drive: where the `trash` crate would copy an item into the home trash and delete it (its drive has no `.Trash/<uid>` or `.Trash-<uid>` it may write, and the top can't take a new one), Delete and Move to Trash keep it, as the Mac does on a drive with no Trash ("The drive has no Trash") | `service/src/platform/freedesktop.rs` (`goes`, `verdict`, `guarded`), its tests; `a_delete_the_trash_would_copy_across_drives_keeps_the_files_as_with_no_trash` |
| Keeping awake while downloading (the logic) | `service/src/awake.rs`, `held_exactly_while_on_and_downloading` |
| A drive that's out is *Destination unavailable*, by its name, though its mount point stays as an empty folder of another disk: one `fstab` or an enabled systemd mount unit names, or plugged in under `/run/media` or `/media/<user>`. Destinations on one drive share its silence and limits (#1158) | `platform::mounts` and its tests; `service/src/engine/tests/unmounted.rs` |
| A folder's disk and free space | `platform::disk` (`statvfs`); `service/src/engine/space.rs` tests, `platform::tests` |
| A rename that never replaces | `platform::rename_excl` (`renameat2`); `service/src/engine/tests/moving.rs` |
| One GUI at a time; a second launch brings the main window back (#521) | `gui/src/platform/instance.rs`, `a_gui_on_another_data_dir_is_another_instance`; `on_reopen` in `gui/src/main.rs` |
| The band: Phantom's own, with GNOME's window buttons where `button-layout` puts them, resize edges, the free room moving the window (Rune's `App::titlebar`), wherever the compositor leaves the frame to the client; elsewhere the system's frame stays above a band with no buttons and the ☰ at its start, and the ☰ keeps its side in full screen. Dragging and the buttons themselves are checked by hand on GNOME only | `gui/src/platform/band.rs` (`Linux`); `gui/src/tests/band.rs` (the window buttons' layouts, the fallback, full screen) |
| The menu bar's menus, as the band's main menu (☰), opened by a click, Alt or F10 (#175) | `gui/src/views/main_menu.rs`; `gui/src/tests/band.rs` |
| One window in the dock at launch: Settings' window is made when it first opens, not hidden (#584) | `windows::closed`, on the Mac too (#1491); `gui/tests/settings_window.rs`; the PR's `WAYLAND_DEBUG` trace |
| Settings opens at the size it was left at | `model::settings::size`; `gui/src/tests/settings/size.rs` |
| The app id, the launcher's name and the bundle id are one | `instance.rs`, `the_launcher_is_named_after_the_app_id`, `the_app_id_is_the_bundle_id` |
| Ctrl as the primary key; the palette on Ctrl+P (#516) | `gui/src/shortcuts.rs`, `hints_read_with_ctrl_on_linux`; `gui/src/tests/palette.rs`, `ctrl_p_opens_the_palette` |
| The App icon choice, added images and tints kept in `gui.json` (#544) | `gui/src/main.rs` `kept_app_icon`; `gui/src/tests/settings.rs` |
| The App icon you pick shows in the dock and the app grid, for the half the Appearance shows, without a re-login (#564): each picture is a new icon name in the menu entry's `Icon=`, the old files removed 15 s later. Checked on GNOME 50 (Ubuntu dock) in a headless shell on the laptop: the new name shows 3–6 s after the change, no cog | `gui/src/platform/dock_icon.rs`, `desktop_entry.rs`; their tests |
| The data folder under `XDG_DATA_HOME`; a headless run leaves it untouched | `proto::files::data_dir`; `gui/tests/headless_isolation.rs` |
| Restart after an update runs the binary again | `platform::relaunch_command`, `a_restart_waits_for_the_exit_then_opens_the_bundle_or_runs_the_binary_again` |
| The service, protocol and CLI | `cargo nextest run --workspace` runs on Linux ([#504](https://github.com/HugeLetters/phantom/pull/504), `scripts/heavy.sh`) |
| The GUI builds without warnings (#550) | macOS-only code is `cfg`-gated; the Linux build is the check |
| Magnet links and `.torrent` files: Phantom is offered for them in the file manager and "Open With" (the entry's `MimeType`, `Exec=… %u`), never made the default; `phantom-gui 'magnet:?…'` and `phantom-gui a.torrent` add them at launch and to a running Phantom | `gui/src/platform/launch_args.rs` (Rune drops a bare `magnet:?…` and a plain path, so the GUI re-executes with them as `magnet://?…` and `file://…`), `desktop_entry.rs`; tests there, `a_magnet_in_a_launchs_arguments_is_added_as_a_link_event_is`, `gui/tests/desktop_entry.rs` |
| A menu entry the app writes itself, and a tarball to share (#506) | `gui/src/platform/desktop_entry.rs`, `gui/tests/desktop_entry.rs`; `scripts/package-linux.sh` |
| Phantom among the apps for magnet links and .torrent files, with no default set by it | `gio mime x-scheme-handler/magnet` lists it with another client still the default when `mimeapps.list` names one. **Where it names none**, GLib takes the first registered app and the user's own `~/.local/share/applications` comes first, so Phantom is then the one that opens them | checked on the laptop, in a temporary `XDG_DATA_HOME` and `XDG_CONFIG_HOME` |
| Open (`xdg-open`) and Show in Files (FreeDesktop `ShowItems` through `gdbus`, `xdg-open` on the folder if that fails); a failure is the notice "Can't open Files" | `gui/src/platform/file_manager.rs`, `linux_shows_a_file_or_a_folder_through_the_file_manager_and_falls_back_to_its_folder`, `the_folder_is_opened_only_when_showing_the_item_failed`; `a_show_that_fails_later_is_told_with_its_path_and_the_reason` |
| Open of an unfinished video streams it to its default app, if that app declares `http` (#126): the Mac's behaviour, with Linux's own finding of the app and launching; everything else (which files, the link, the fall back to a plain Open) is shared | `gui/src/platform/player/freedesktop.rs` and its tests (fake `.desktop` files, `mimeapps.list` and globs in temp dirs; a script as the player, which records its argv, environment and handles); `gui/src/tests/streaming.rs` (shared). Read on the laptop (Ubuntu, niri) against its real mpv, VLC, Totem and Showtime files: mpv and VLC are players, Totem and Showtime aren't; no player started |
| On its battery, and the system's own power saving (#1439): UPower's `OnBattery` and the desktop's power profile, heard through `gdbus monitor` (without `gdbus` or the services, neither is known) | `gui/src/platform/power.rs`; the Mac's is IOKit's power source and Low Power Mode |
| Installing for the current user | `scripts/install-linux.sh` (the Mac's is `scripts/install-mac.sh`) |

## Different on purpose

| Mac | Linux | Where |
|---|---|---|
| ⌘ | Ctrl | `gui/src/shortcuts.rs` |
| Remove ⌫, Delete ⌘⌫ | Remove Delete, Delete Ctrl+Delete (Backspace stays text's) | `gui/src/shortcuts.rs`; [GUIDELINES](../gui/GUIDELINES.md#platforms) |
| Open streams a video that isn't whole to IINA, or an app that declares `http` in its Info.plist (VLC, mpv) (#126); the app finds the default app (NSWorkspace) and is given the link through AppKit | The same, by the FreeDesktop specs: the default app from `mimeapps.list`, `mimeinfo.cache` and the MIME globs (files only, no `xdg-mime`); a player if its `Exec` has `%u`/`%U` and it declares `http` (`x-scheme-handler/http` or `X-KDE-Protocols`); its `Exec` run by argv, never a shell, so the link is on its command line (readable in `/proc` by the machine's other users; the Mac's AppKit hand-over has no such place). A Flatpak export drops `X-KDE-Protocols`, so a Flatpak player that declares `http` only there (as VLC, mpv and Celluloid do upstream) is opened as a file | `gui/src/platform/player/freedesktop.rs`, `player.rs` (`Native`) |
| Reveal in Finder | Show in Files, found also by "reveal" | `client::display::app::reveal`, `REVEAL_KEYWORDS` in `gui/src/commands.rs` |
| The bundle is the menu entry, the icon and the open handlers; the system hands links and files over as events | The app writes its own `.desktop` and icon, which lists it for magnet links and .torrent files without making it their default; Rune delivers a launch's arguments, not events, so `launch_args` rewrites a magnet or path for it | #506, PR #546, `gui/src/platform/launch_args.rs` |
| The menu bar, at the top of the screen | The band's main menu (☰), the same menus as submenus; Settings… and Quit at its end | `gui/src/views/main_menu.rs` |
| Traffic lights at the band's left | GNOME's window buttons where its `button-layout` puts them, in its order; the ☰ at the other end | `gui/src/platform/band.rs` |
| Word of anything mounted or unmounted: a kernel queue's `EVFILT_FS` | Waiting on `/proc/self/mountinfo` | `platform::mounts` |
| A volume's name and free space from Finder | The mount's name and `statvfs`'s free space | `platform::disk` (`Disk`) |
| A file system that keeps nanoseconds stamps them as finely as it says | Linux stamps them from a coarse clock (1 to 10 ms), which is taken as exact on purpose (#1157): a file rewritten at the same size within that of its note keeps its time, and is taken for the noted one | `platform::tick` |
| Names compared Unicode-composed (NFC), `F_FULLFSYNC` | Names as they are, `fsync` | `platform::Names` and the GUI's `platform::names`, `platform::sync` |
| One process per bundle, by macOS | One per app id on the session bus, by Rune | `platform::instance::claim` |
| `~/Downloads` as the default download folder and the folder picker's start | The desktop's `XDG_DOWNLOAD_DIR` (environment, else `user-dirs.dirs`), `~/Downloads` if it names none | `proto::platform::downloads` |
| Data in `~/Library/Application Support/Phantom` | `$XDG_DATA_HOME/phantom` (`~/.local/share/phantom`) | `proto::files::data_dir` |
| Settings keeps its size and place (AppKit's frame autosave) | Settings keeps its size; GNOME places it, as Wayland lets no app place its windows | `platform::remember_frame`; `model::settings::size` |
| FAT and exFAT keep a file's number while they're mounted: the files in use tell a file by its drive, number and the time it was made, and so do the notes | Linux numbers FAT's and exFAT's files anew whenever it loads them from the drive (a closed file whose cached inode the kernel dropped comes back under another number). The files in use tell a file there by its size and modified time (`platform::Keys`), so reopening one is never taken for a swap. Since that can't tell a closed file from another of the same size and time, a running torrent's files stay open there, as before 3b, whatever the cap (`FileKey::tells_again`, the user on #1187's review, B2): a copy put at a file's path within FAT's 2 s tick is never written into. A pause, a Move, Rename, Place, Delete and Move to Trash still let go of every file, so the drive can be ejected; a file swapped while let go of is taken for the torrent's if its size and modified time match, as at a restart (rule 10). The notes still tell it by its number, by choice (#1157, item 4: "a Check heals it"): a seeding torrent whose file was renumbered while closed gets a Check, which finds its pieces and seeds on; a downloading one with no piece of a file yet sees Files don't match there, and Resume asks. It comes with memory pressure only: the size checks keep the files they stat in the kernel's cache. A file replaced by another of the same size and modified time (`cp -p`) is taken for it there | `engine/in_use.rs`, `platform/file_key.rs`, `engine/notes.rs` |
| An installed app's service starts as its own responsible process (`responsibility_spawnattrs_setdisclaim`), so Local Network privacy judges it by its fixed signing identifier and it keeps access after its GUI quits (#818); a service run from `target/` doesn't | A plain child in its own process group: Linux has no Local Network privacy | `client/src/platform/macos.rs` |
| A service told to quit (SIGTERM): `kill(pid)` once its executable is `phantom-service`; the peer is named by `LOCAL_PEERPID` | The same process held as a pidfd, so a pid reused meanwhile is never signalled; on a kernel with no pidfds (before 5.3) or a sandbox blocking them (ENOSYS), `kill(pid)` as on the Mac | `client/src/platform/linux.rs`, `macos.rs` |

## Windows gaps

Nothing runs on Windows for a person yet: the service, `phantom` and the app do in CI's tests. There's a **type-check**: with the
laptop up, `scripts/windows-check.sh` checks that the workspace compiles for
`x86_64-pc-windows-msvc` (through `heavy.sh`; [step 4 of the workflow](agent-workflow.md)), so code
outside the seam that only works on Unix or macOS shows up as a failure, and what's missing for
Windows is the list below.

CI's Windows job type-checks the same way and runs the tests of the platform-free crates (`proto`, `machine`,
`lifecycle`, `undo`, `settings_changes`, `cases`), for a PR that can affect them those of `service`, `client` and `cli`, and for one that touches
the app the app's: headless, and its real window over the real service (`gui/tests/windows_start.rs`). A failure there is a fault like any other.
Pictures of that window in each style are made when asked for: the workflow *Windows pictures*, run by hand.

**A new failure of that check means code outside the seam, or a new gap to list here.**
Fix the first (put it behind `platform` or add the `cfg`); list the second in this table.

**The check catches only what fails to compile.** Code that compiles but is wrong on Windows (a
path, an environment variable, a shell) is listed by hand, in the second table.

The service's **file operations are real** (#597, `service/src/platform/windows/`): which file is which, opening
never through a link, reads and writes at an offset, renames that never replace, flushing, drives, free space and the Recycle Bin.
CI's Windows job runs every service test, on NTFS, and the file operations' on small FAT32, exFAT and ReFS drives it
makes too (`scripts/windows-test-drives.ps1`). One that Windows can't pass is ignored there by itself, with why:
`grep -rn 'cfg_attr(windows' service`. Nothing of its `platform` is a stand-in any more.

### What Windows does otherwise with files

| What | Phantom | Shown by |
|---|---|---|
| Only NTFS numbers its files for good in 64 bits. FAT and exFAT give no number; ReFS (a Dev Drive too) gives 128 bits | A drive that isn't NTFS can't be chosen as a destination, and a torrent already on one is Destination unavailable: "Can't use E:\: exFAT drives aren't supported" (#1936). Every look at a file there fails too, as something the drive can't do | `a_drive_that_isnt_ntfs_is_no_destination_and_gets_nothing`, `a_drive_that_doesnt_number_its_files_for_good_is_refused` |
| **Every network drive is refused for now**, by a mapped letter or as `\\server\share`, another Windows PC's too: one condition, `refused_as_network` (`service/src/platform/windows/fs.rs`) | None can be chosen as a destination, and a torrent already on one is Destination unavailable: "Phantom can't use network drives on Windows yet". **Measured on Samba** (in WSL, by hand, with the engine's own tests): Windows tells a file's old time for up to 10 s after another program on the same computer wrote it, and a Move then erased an original just edited, even 12 s later with the file held open. Windows also tells one name of a file that has several, so Phantom would write into a hard link; and Samba answers only the older way to ask for a file's number (`GetFileInformationByHandle`), which the next file made may be given again. **Measured on a PC's share to itself:** times and names are right at once, which says nothing of two PCs. **To try with two Windows PCs before lifting it for them:** a file on the other's share written by a program here, and by one there: how late its time and size show, asked by path and of a handle held open; whether a file with two names there is told to have two; `an_original_edited_since_its_copy_goes_to_the_trash` and the rest of the engine's tests, with the temp folder on the share. Lifting it for them leaves Samba refused, as it doesn't answer `FileIdInfo` | `a_network_drive_is_refused_by_letter_and_by_name`, `a_network_drive_is_no_destination_and_says_why` |
| A folder with an open file anywhere in it can't be renamed or moved, by anyone | Accepted for now: a running torrent's folder can't be renamed in Explorer until it's paused or its files are let go of. A test takes a drive away by renaming a link to its folder (`platform::removable`) | `a_folder_with_an_open_file_in_it_cant_be_renamed` |
| A file open to write is refused to a program that lets no other write (many do; Windows itself, to run one) | None: a downloading file may not open in such a program. A file Phantom only reads can | `a_file_open_to_write_is_refused_to_a_program_that_lets_no_other_write` |
| A program may hold a file so that no other can rename or delete it (most players do) | A Move, Rename, Delete or an undo's put back waits up to 2 s for it, over all its files, then fails for that file as "used by another process". A Move that can copy instead doesn't wait. A torrent's folder with such a file, or any open one, goes whole or not at all; Windows says only "Access is denied" of it | `a_program_that_shares_less_is_the_one_refused`, `an_item_in_use_is_waited_for_and_then_kept_whole`, `many_items_in_use_are_waited_for_as_long_as_one` |
| The shell's own way into the Recycle Bin erases a file larger than the bin may hold, and says it was recycled, whatever flags forbid it | Phantom moves the item into the bin itself, by a rename, with the entry Explorer lists and restores it by (not documented by Microsoft) | `explorer_lists_and_restores_what_phantom_put_in_the_bin`, `an_item_goes_whole_and_comes_back_however_long_its_paths_or_read_only` |
| A stick or a network drive has no bin, and the person can turn a drive's off | Delete refuses, as on a Mac's drive with no Trash | `a_network_drive_has_no_bin`, `an_item_the_bin_has_no_room_for_is_kept` |
| A bin holds only so much, set per drive (by default a tenth of the first 40 GB and a twentieth of the rest). Windows clears a fuller one, older items first | Delete refuses an item there's no room for beside what's in the bin, and any if how much the bin may hold can't be told. A torrent of several items may so go in part, as when one is in use | `an_item_the_bin_has_no_room_for_is_kept`, `a_bins_limit_is_the_smallest_known` |
| A file deleted by a program that deletes the old way keeps its name till Phantom lets go of it, and nothing can be opened or made there | It's "Access is denied", not a missing file, until then | `a_file_deleted_the_old_way_holds_its_name_until_its_let_go_of` |
| NTFS gives a file made or put where another just was that one's creation time | Never relied on: the number alone tells files apart, and a later file is given it only once NTFS's 16-bit count of its slot's reuse comes round | `a_file_made_where_one_was_deleted_never_has_its_number`, `a_file_put_where_another_just_was_is_still_itself` |
| Times are stamped from a clock of 1 to 16 ms | Taken as exact, as Linux's is (#1157): a file rewritten at the same size within that of its note is taken for the noted one | `two_writes_within_a_step_of_the_clock_have_one_time` |
| A longer file takes all its room at once, and a write far into it waits for zeros before it | Files are marked sparse as they're lengthened, and stay so | `a_hole_takes_no_room` |
| Microsoft promises that a flush reaches the drive for files, not for a folder's entries | Each rename is written through, its folder is flushed, and so is each file a Move brings to another drive, before its original is erased | `a_new_name_outlives_a_power_cut`, on NTFS in a virtual drive; a real power cut isn't tested |

### What Windows does otherwise with the service

| What | Phantom | Shown by |
|---|---|---|
| No SIGTERM: a program is asked to quit through a window | The service has a hidden one. `WM_CLOSE` (what `taskkill` sends) and `WM_ENDSESSION` (logging off, shutting down) stop it as SIGTERM does; run in a terminal, so do Ctrl+C, Ctrl+Break and closing it | `the_process_is_asked_to_quit_through_its_window` |
| Windows waits about 5 s for a program with no window to be seen, then ends it | A stop that takes longer at logging off (a Delete of many files) is cut short, as by a crash; the next start puts it right | not tested |
| A file's own list of rights counts, not its folder's; an owner can always rewrite the list | At each start the data folder is taken from other users, and what's in it takes the folder's rights; a file given rights of its own keeps them. A folder that isn't this user's is refused: an elevated service also takes the administrators' and gives it to the user, with all it makes from then on, so a normal run later can use it | `a_private_folder_is_nobody_elses_nor_whats_in_it`, `another_users_folder_is_refused`, `what_an_elevated_service_makes_is_the_users` |
| Keeping awake is a power request, for the computer alone (the display may turn off) | `powercfg /requests` lists it as "Phantom is downloading". Not tried on a laptop on its battery, where Windows may put it to sleep all the same | `windows_lists_what_keeps_it_awake_while_held` |
| An `.exe` has no build id | The id of its debug info, which the linker writes into each | `the_service_has_its_linkers_id_and_its_id_is_that` |
| A named pipe is in no folder, and its name is anyone's to take | The service's is named after its data folder. Only this user may connect, and only from this computer. Service and client each refuse a pipe that isn't this user's. Another local user can take the name first, and the service then refuses to start | `only_this_user_may_use_the_pipe`, `a_pipe_another_program_made_isnt_served_on`, `a_pipe_that_isnt_this_users_is_refused` |
| A program holds the folder it was started in, and is given what its starter lets any program have | The service moves to the top of its data folder's drive, and gets its log and nothing else | `a_command_starts_the_service_and_leaves_it_running_on_its_own` |
| Windows says so when a letter is given to a drive or a share, or taken from it. Not of a share used by its own name (`\\nas\films`), a drive mounted in a folder, nor a server that goes | The poll finds those, within 2 s. Nor is a service told that wasn't started on the desktop (over ssh, say) | `a_drives_eject_and_return_are_told_of_by_the_systems_events`, `a_letter_given_and_taken_is_told_of` |
| A VPN is told by its adapter's type: Windows' own, WireGuard's and what's built on it, OpenVPN's newer driver | OpenVPN's older one (TAP) says it's Ethernet: with it on, Phantom may name the router as why peers can't connect, as with a tap on Linux | `the_interfaces_list_loopback_and_this_machines_address`; no VPN was tried |
| A window is reached only from its own session | A service of another build started over ssh can't be told to quit by the app, nor the other way round, if it doesn't stop when asked: the connection is Stuck, saying so. Nor does a normal client's message reach an elevated service | not tested |

### What Windows does otherwise with the app

| What | Phantom | Shown by |
|---|---|---|
| No menu bar | The band has the main menu (☰), at the left: the window buttons are at the right | `in_every_style_the_band_fits_whole_beside_windows_buttons` |
| The window buttons are Rune's drawing of Windows' own, 138 points wide at any zoom, and answer as they do (snap layouts, the window's menu on a right click of the band) | Settings' tabs, in the middle elsewhere, move left where the buttons would cover them | `settings_tabs_are_clear_of_windows_buttons`; the rest by the *Windows pictures* |
| A launch's links and files are only arguments, and Rune delivers just `scheme://…` | Phantom reads them itself, its own and a later launch's. A launch that begins with a link opens links alone: one with `" "` in it comes as several arguments, and could name a file on somebody's server | `gui/src/platform/opened_args.rs`; `gui/tests/windows_start.rs` |
| A second launch before the first has ended is handed to the first | A restart after an update waits for the one before to end | `after_restart`, not tested |
| A program of an item's name runs in its place: Open of the folder `Album` would start `Album.exe` beside it | The shell is given the item, not its path | `open_never_runs_a_program_named_as_the_item_is` |
| A program holds the folder it was started in | The app moves to the top of its program's drive | `gui/tests/windows_start.rs` |
| A path's case says nothing | `~` stands for the home folder in any case | `gui/src/views/paths.rs` |
| A player says it takes a URL in `App Paths`, if at all | VLC, mpv and those that say so play a video still downloading; any other opens the file | `a_files_default_app_is_a_player_if_its_known_or_says_it_takes_a_url` |
| A window's first pictures are drawn on the processor, as on Linux, and without a graphics card all of them | What a style draws with a shader (the Persona looks' scenery) is left out of them: with a shader in the first, Rune shows an empty window until the graphics chip is ready, and without a card that took 20 to 29 s (#1910). The scenery comes once the chip draws the window, so never without a card | `a_window_drawn_on_the_processor_has_no_shader`; `kit/src/shaders.rs` |
| Rune compiles a shader with Windows' own compiler, seconds for a scenery's, at every start | The release has the themes' shaders compiled. One that Rune doesn't find by its source is compiled at the start, as in every other build | `gui/src/style/shipped.rs`; `rune_finds_the_compiled_shaders_and_compiles_none`, which the release is built with; `a_window_is_the_same_with_the_compiled_shaders` |
| Phantom Thieves' field is set in Avenir Next, which only a Mac has | It's in Segoe UI, as it's in DejaVu Sans on Linux | `thieves/src/field.rs`; `no_text_is_in_phantoms_face_or_greys` |
| A running program's file can't be replaced | `phantom quit`, for an installer: the app quits, then the service, and it returns once nobody has the three programs' files, or names who does after 60 s (`--within`). Not in `phantom help`, and only here: `scripts/install-*.sh` do their own elsewhere. `phantom stop` is as on the others: it asks the service and doesn't wait | `cli/src/platform.rs`; `gui/tests/windows_quit.rs` |
| An app is installed by a setup program, which Windows lists for its removal | `scripts/package-windows.sh` makes one with Inno Setup, for the current user, with no administrator rights. Updating and removing close Phantom first with `phantom quit`; where that fails nothing is changed, and setup says why. Removing it from Windows' Settings asks once, with a box, not ticked, that also removes the list of torrents, the settings and the log: by the names Phantom gives its files, so nothing else in its data folder goes, and no link there is followed. A new file there is to be added to `Ours` in `windows/setup.iss`. Downloaded files always stay, and silently everything does | `windows/setup.iss`; `scripts/windows-setup-test.ps1`, which the release workflow runs |
| The person alone chooses the app for a link or a file | Setup adds Phantom to the choices for magnet links and .torrent files, and its last page can open Windows' Settings there. With no other client, Phantom opens both. Beside one that Windows' Settings list (qBittorrent, Transmission), Windows asks at the next magnet link. Beside one registered the old way alone, it would give magnet links to Phantom without asking, so setup doesn't offer Phantom for them then. On Linux the app adds itself | `MayOfferMagnets` in `windows/setup.iss`; `scripts/windows-setup-test.ps1`, next to a client of each kind |
| The Visual C++ runtime is a download of its own | It's linked into each program (`.cargo/config.toml`) | `no_program_needs_the_c_runtime_installed` |
| A program's icon, name and version are in its file | Each of the three has them (`windows/program.rs`) | `each_program_has_its_icon_name_and_version` |
| The Trash is the Recycle Bin, Finder is Explorer, Activity Monitor is Task Manager | Said so, from one place | `client/src/platform/words.rs` |

### Fails to compile (found by the check)

| Gap | Where | Stand-in on Windows |
|---|---|---|
| The service, `phantom` and the app run for nobody yet, though they're whole: what's left before they do is on [#597](https://github.com/HugeLetters/phantom/issues/597) | `proto::platform::unfinished` | `phantom`, `phantom-service` and the app refuse a person ("unsupported on Windows", `proto::platform::unfinished`); `PHANTOM_UNFINISHED_WINDOWS` set, as CI has it, lets Phantom's own tests past |
| Dependencies with C parts that need a Windows C toolchain: `aws-lc-sys`, `libsql-ffi`, `blake3`, `stacker`/`psm`. The check compiles no C: `scripts/windows-check.sh` stubs the C compiler and archiver for the target, which is fine because a check never links. The crates' Rust is still checked, under the cfgs a successful C build would set | `scripts/windows-check.sh` | a real Windows build needs MSVC; none is attempted |

### Compiles, but is wrong on Windows (found by reading)

| Gap | Where |
|---|---|
| The App icon chosen in Settings isn't shown: windows and the taskbar keep the program's own | `gui/src/platform/dock_icon.rs` (Linux's); Rune has `set_app_icon` |
| Whether it runs on its battery, or saves power, isn't known, so a style that draws less then doesn't | `gui/src/platform/power.rs` |
| A program without a console prints nothing: what a build that people install says as it refuses a launch is lost | `windows_subsystem`, `gui/src/main.rs` |
