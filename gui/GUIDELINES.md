# GUI guidelines

How the app must look and read. What its words mean is in [GLOSSARY.md](GLOSSARY.md). A rule names
what enforces it; where the code differs from a ruling, the line says so. When the user corrects the
GUI's wording or behaviour, the PR that applies it adds the rule here.

## Wording

- **What happens, not why.** The window says what happens, never why Phantom is designed that way.
  A dialog asks its question in its title and names what each choice does in that choice's
  tooltip. A notice does the same: a Remove says no word of its files.
- **"…" asks first.** It ends a command's label only when the command needs more input before
  acting (Edit…, Save as…, Add…, Move to…), never one that acts at once (Apply, Delete). Enforced:
  `an_ellipsis_ends_only_a_command_that_asks_first` in `gui/src/commands.rs`.
- **A notice's text has no trailing period, and every line has its subject** (the user, #87): "Its
  files are in the Trash", "Their priority is now Off", "Something changed since", "Undo the newer
  change first", not "Set to Off" or "Changed since". Enforced: `client/src/display/tests.rs`.
- **A count of failed items that "of" would double reads as a count:** "Couldn't move the files of 2
  torrents to the Trash", never "…of 2 of 3" (`display::commands_failed`).
- **US spelling:** "color", "gray", "behavior".
- **Case:** sentence case in our menus and buttons, except the names the glossary gives a command
  ("Move to Trash", "Zoom In…", "Copy Magnet Link"); an Undo's title keeps those names too ("Undo
  Move of Files of Album").
- **Undo titles keep "Change …":** a setting's is "Undo Port Change" (`display::undo::undo_change`); a
  theme's names the act ("Undo Apply Evening", `display::undo::undo_named`). Titles are built in
  `menu_title` (`gui/src/changes/mod.rs`).
- **Words come from `client::display`**, one place for every line the GUI and the CLI share.
- **A connection state that won't change by itself says so plainly and offers the one action that
  moves it; never a progress word ("Restarting…") with no end.** A service that won't go ends in
  "An old app version is still running", and one that says nothing in "The Phantom service isn't answering", each with
  Restart service. Enforced:
  `a_wrong_connection_offers_its_button_in_the_list` in `gui/src/tests/notices.rs` (the words
  and their button) and `a_service_that_wont_go_is_told_to_quit_then_stuck` in
  `client/src/connection/tests.rs` (the connection gets there, and stops).

## Layout

- **Every theme holds up from 50% to 200% zoom** (#87). No theme limits the zoom: its text, decorations
  and spacing scale without looking broken at 50% or crowding at 200% in a window's minimum size. Check
  each theme's stills at 50%, 100% and 200%.
- **A dynamic value takes one line, cut in the middle, with the whole value on hover** (#87). A path,
  and any text that can be long (a torrent, folder, theme or icon name), is one line: cut with "…" in
  its middle when it doesn't fit, its whole text in a tooltip while it's cut. A path is cut by
  segments (next rule) and drawn by `paths::path`; any other text keeps both ends (`Ui::text` with `Cut::Middle`).
  **One exception** (the user, 2026-12-26, [#1012](https://github.com/HugeLetters/phantom/issues/1012)): a torrent's
  name in the torrent list is cut at its end, in every theme, still whole on hover while it's cut.
  It wraps only where wrapping clearly reads better (a sentence, a note). A fixed word (a column title,
  a button) is never cut: its place is made wide enough. No column, as laid out or
  dragged, is narrower than its title, its sort mark and its padding, all inside it (`Ui::titled`;
  `no_column_is_dragged_narrower_than_its_header` in `gui/src/tests/thieves_lists.rs`). A placeholder is a hint, not a name, so it's
  cut with "…" and needs no tooltip: the band's link field stays in the window's middle at every width, and its placeholder gives way (`gui/src/tests/band.rs`, `the_band_fits_whole_wherever_the_window_buttons_are`). Enforced: `moving.rs` (a clash's path), `kit/src/text.rs` (the cut). A notice's list cuts a path or a link, and the status bar a long name in a title, with the same functions (`shorten_path`, `shorten_middle`).
- **A tooltip that only repeats a text shows only while the text is cut** (the user, 2026-12-27): nothing on hover
  while all of it is on screen, all of it on hover while it's cut with "…" or clipped. One that says more shows always:
  the path behind a name, a folder's whole path where the line has `~` or a drive glyph, a reason, what a button does,
  a shortcut. No caller decides which: a text's tooltip is `Text::tip` (`whole_on_hover` for the text itself), and that
  of an element holding one is `text::tip` (a dropdown, an App icon's row), which ask Rune whether it cut the text as
  laid out. Enforced in both looks and every scene: `no_tooltip_of_the_main_window_repeats_a_text_that_is_whole` and
  `no_tooltip_of_settings_repeats_a_text_that_is_whole` in `gui/src/tests/tooltips.rs`.
- **A size or a speed goes to the next unit from 1000** (the user, 2026-12-27, #1479): 1023.9 MiB is shown as
  "1.0 GiB", so no number is wider than "999.9". One decimal, but whole in bytes. The GUI, the status bar and the
  CLI share the formatter (`client::display::bytes`). A speed limit and a drive's largest file are exact values,
  and keep their own words. **The hover says it more exactly** in the list's Size, Down and Up columns and Files'
  Size: whole, one unit smaller, a comma every three digits ("1,023 MiB"); none for bytes or "–". It says more
  than the text, so it always shows (`display::bytes_finer`; `gui/src/tests/window.rs`,
  `the_widest_size_and_speed_are_finer_on_hover`).
- **A dropdown's list or a menu is as wide as its longest name** (with the tick and padding), whatever
  its button's width (the user). A name is cut only where the window itself hasn't the room: in the
  middle, the whole name on hover (`kit/src/menu.rs`; rune-kit's `Select` list is 160 pt whatever it
  holds, so Phantom's dropdowns are its menus). Enforced:
  `a_dropdowns_list_cuts_no_name_while_the_window_has_room` and
  `a_name_too_long_for_the_window_is_cut_in_the_middle_and_whole_on_hover` in
  `gui/src/tests/settings/keys.rs`.
- **A path is shortened with one "…", from the middle out** (the user, 2026-12-22 and 2026-12-23, #1351).
  Segments are kept in pairs from the outside in (first and last, then second and second to last, …), as many
  whole pairs as fit. The next pair is cut from the inside, the left one keeping its start and the right one its
  end, and everything between them goes (`~/Movies/Arc…nus Features/Behind the Scenes`). The right one has
  priority: the left one keeps 3 letters, the right one takes what it needs, and the left one what's left over
  (`Archive of…Extras and Bonus Features`). A middle segment alone is cut in its own middle, equally. A cut name
  shows at least 3 letters, or its pair is left out (`~/Movies/…/Behind the Scenes`); with no room for that of the
  first, it's "…" and the end of the name. `~`, a leading `/` and `C:\` belong to the first segment: never `~…`. A
  volume's name is a segment. One function, `shorten_path`, everywhere (`kit/src/text.rs`, its tests). The folder
  browser's path bar has its own rule (`views/folders.rs`), because its parts are buttons.- **A dialog's buttons are placed by role, the same everywhere.** The dialog's own action (its verb:
  Replace, Open, Move…) is rightmost, where the eye ends; Cancel is just left of it, and the two are
  never split apart. Which of them is the default (the focus ring, the bright button, Return) is the
  safe choice, and it may be Cancel though it isn't rightmost: Replace's is Cancel, because Replace
  sends the person's files to the Trash. Actions that don't answer the dialog (New Folder…, Show in
  list, Use existing: they act inside it or are side choices) sit apart at the far left, even a single
  one, and are never the default. A dialog doesn't place its own buttons: it hands its
  `DialogButtons` (`kit/src/dialog.rs`) to `ui.dialog`, and a sheet's footer is the same block. In a clash
  dialog the default is Rename…, which only opens a name field: nothing goes to the Trash unless the
  person picks Replace or Use existing. Resume's is Cancel. Enforced: `one_dialog_never_splits_its_buttons` in `gui/src/tests/resuming.rs`,
  `the_choices_are_one_row_at_the_bottom_with_rename_rightmost`, `return_presses_the_focused_button_not_use_existing` in `gui/src/tests/moving.rs`.
- **A notice's title is Phantom's own words and the torrent's name** (#87): `Couldn't move “Sintel (4K)”`. Phantom's own words in it stay short (at most 40 characters without the name); paths, the drive and the reason go in the list under the title. It fits whole in the status bar at the 640 pt minimum width: the totals give way first (`views/status_bar.rs`), then a long name is cut in the middle with "…" (its start and its end kept) and the whole title is on the hover. The popover shows the title whole, wrapped. Enforced: `a_notices_title_has_the_torrents_name_cut_in_the_middle_to_fit_the_bar` in `gui/src/tests/notices.rs`. Any other name, path or error from outside is in the list.
- **A notice's severity is its mark's, not its words'** (#87): the popover's title and the bar's words are in the text's own color; the icon (ⓘ, ⚠, ⛔) carries the severity, in the bar as a small mark before the words (none for a ✓ receipt), and the pill is tinted by the worst. The connection's words stay as they are, with their colored dot (`gui/src/tests/notices.rs`).
- **Button size:** Small for the status bar, notices and popovers; Regular for dialogs and sheets. Mini and Large are not used.
- **A path inside a sentence reads as a path line does, with a hover of its own** (the user, 2026-12-20 and
  2026-12-21, #1330, #1345): the home folder is `~`, and a path longer than the line is cut as any
  path is (`~/Downloads/…/a.mkv`); the whole of it is on that path's own hover, only
  while it's cut. The words wrap around it; the path never breaks over lines, and the punctuation after it stays
  with it. On one line (the status bar, the default folder's warning) the paths and the torrent's name give way,
  never Phantom's words. A `client::display` sentence that names a path is a `Sentence`: pieces, not a string. Draw it with
  `sentence` (wrapping) or `sentence_line` (`views/sentences.rs`); the CLI prints it whole, and screen readers
  read it whole. Nothing inside a tooltip can be hovered, so there (`sentences::helped`, `sentences::note`) a path is only cut, to a
  tooltip's width. Enforced: `gui/src/tests/sentences.rs`, `the_path_in_the_warning_is_cut_with_its_own_hover` (`tests/settings.rs`),
  `a_sentence_has_its_paths_as_pieces_and_whole_is_the_clis_words` (`client/src/display/tests.rs`).
- **A path is drawn by `path` (`views/paths.rs`), everywhere** (the user, 2026-12-16): small, muted, regular weight,
  one line, cut in pairs of segments (`shorten_path`), the whole path on hover. The block writes
  where the path is (the user, 2026-12-18): the home folder as `~`
  on every platform (`~\Downloads` on Windows), and a volume of the person's (macOS `/Volumes/<Name>`,
  Linux `/media/<me>/<Name>` and `/run/media/<me>/<Name>`; another user's mount is shown as it is) as
  its name after a drive glyph, the whole path on hover; drive letters stay as they are. A Windows
  path is cut at its `\` as at a `/` (`views/paths.rs` and `kit/src/text.rs` tests,
  `a_default_folder_on_a_volume_shows_its_name_after_a_drive_glyph`). A
  folder icon marks it only where the path is a value a person can change (Settings' default
  folder), not in lists or notices. Where its place sets its own size it keeps it, and only the cut
  and the hover are `path`'s (`paths::path_of`): the Files list's File column, in the list's font
  and ink, cut to the column, the whole path on disk on hover; the Replace dialog's paths, below the
  torrent's folder, the whole path on hover (`tests/files.rs`:
  `a_long_path_in_the_files_list_is_cut_and_is_whole_on_hover`, `tests/resuming.rs`:
  `a_long_path_in_the_dialog_is_cut_once`). In Settings the path is under the label, not beside the
  buttons; with no folder set the row says just "None"; while the folder can't be reached the
  warning (icon, why) takes the path's place and the path is on hover, so the row never grows
  (`tests/settings.rs`: `a_long_default_folder_is_cut_in_the_middle_with_the_whole_path_on_hover`,
  `the_default_folder_row_keeps_its_height_when_its_drive_goes`, `with_no_default_folder_the_row_says_none`).
- **A Settings note that would wrap is worded short, the whole sentence on hover** (taken port:
  "Port in use: listening on 54321"); only where even that doesn't fit does it wrap, to two lines at
  most. One width, 120, for every text field of General and Network
  (`a_taken_port_is_noted_in_a_few_words_with_the_whole_sentence_on_hover`,
  `every_text_field_of_general_and_network_is_120_wide`).
- **A warning in a Settings note has the ⚠ sign before its text**, as the default folder's has (#1736;
  `a_taken_port_is_noted_in_a_few_words_with_the_whole_sentence_on_hover`).
- **A torrent's reason in the details pane has the error sign before it**, and the path beside it gives up
  the room (#1736; `the_header_has_two_lines_with_a_right_side`).
- **Settings rows** put their controls after the label; where they don't fit, the row is compact,
  then stacked. A segmented control never cuts: too long even stacked, it becomes a dropdown, which
  never stacks (`tests/settings/fit.rs`).
- **A scrolling list hints with an edge fade; a sheet's body with a hairline** (the user, 2026-12-17): a
  list's top edge fades while there's more above, its bottom while there's more below, nothing when all
  of it shows: one block, `Ui::scroll_ends` (`kit/src/scroll_fade.rs`), used by the folder browser, a clash dialog's unfolded list and the notices' list. A sheet's body (too strong a fade there) shows a hairline
  right under it, exactly the card's width, only while it can scroll. Enforced: `a_sheet_has_its_hairline_only_while_its_body_scrolls`,
  `a_sheets_hairline_spans_the_card_with_no_gap`. A look may cut both hard instead (`Backdrop::cuts_scroll`, the user,
  2026-12-28): each edge then has the look's own line while there's more past it, and there's no hairline, in a sheet or under
  the notices' head. Enforced: `a_list_cut_hard_has_a_line_only_where_there_is_more`,
  `a_sheet_cut_hard_has_the_looks_line_for_a_hairline`.
- **A clash is asked about one file at a time** (the user, 2026-12-22, #1332): the clash dialog (Move,
  Rename, Move to Folder…, a file's Rename…) and Resume's Replace name one file and show its path, the
  answers along the bottom, "Apply to the remaining N" over them; the title counts the files of every
  torrent asked about ("· 3 of 18"). Nothing happens on disk before the last answer. "Show all N", at the
  end of the box's line, unfolds a list that is only to read (`Ui::file_lines`): every file, the one asked about
  marked, the answers so far. Enforced: `each_file_is_asked_about_in_turn_and_the_answers_are_sent_together`,
  `the_count_runs_over_every_torrents_files_and_cancel_skips_the_whole_torrent`,
  `show_all_unfolds_every_file_with_its_answer_and_follows_the_one_asked_about` in `gui/src/tests/moving.rs`,
  `each_of_the_persons_files_is_asked_about_and_those_kept_are_sent_by_index` in `gui/src/tests/resuming.rs`.
- **A sheet's headings sit on bands** of the window's color across the card, in the one-style layout
  and in the two columns alike: they show which rows are headings and not settings. Enforced:
  `headings_sit_on_a_band_in_both_layouts`.
- **A theme's row is one line at every width** (the user, 2026-12-29, #1729): its buttons and half
  pictures keep their columns and size, and the name gives way, cut in its middle. Enforced:
  `a_theme_rows_name_is_cut_never_wrapped_and_on_hover_only_while_it_is`, `the_themes_line_up_in_columns`.
- **What a press in a list takes away is a plain button that asks once more** (the user, 2026-12-30, #1782), as a saved
  theme's Delete: the first press turns it into the destructive button with a short word ("Sure?") in the same room, and the
  second, never a double-click's, does it. A press elsewhere, the focus leaving it or Escape puts it back; no timer does.
  A screen reader reads what the next press does, and to what ("Press again to delete Evening"). So the only red
  button on the screen is one that's asking, or a dialog's answer (Replace). Enforced: `gui/src/tests/settings/asks.rs`.
- **Save as…'s buttons stand where the theme rows' do**: Cancel under Edit…, Save or Replace under
  Delete and Save as…, at one right edge; every Edit… is as wide. Enforced: `every_edit_button_is_as_wide`, `save_as_buttons_line_up_with_the_rows_above`.
- **The App icon row's buttons stand there too**: Edit… and Choose… take the theme rows' two
  columns, as far apart, and an icon without settings has Choose… alone in its column. Enforced:
  `the_app_icons_buttons_stand_under_the_current_themes`.
- **Hotkeys and a submenu's arrow tip end at one line by a menu's right edge**, as far in as the
  labels start from the left: no row keeps room for another's arrow (the user). Enforced: `hotkeys_and_a_submenus_arrow_end_at_the_right_edge` in
  `gui/src/tests/menus.rs`.
- **A menu has a gutter only for what it shows.** The column left of a menu's labels, for an icon
  or a ✓, is drawn only where one of that menu's items shows an icon or can be checked; each
  submenu decides for itself. The main menu's top level (File, Edit, Torrent, View, Window,
  Settings…, Quit) and Edit ▸, Window ▸ and the row menu's Move to ▸ have none; View ▸ Columns and
  Sort By keep their ✓ column with nothing ticked. This holds in every menu Phantom draws (the main
  menu, the row, file and columns menus, pull-downs); the macOS menu bar shows no icons
  (`gutter` in `kit/src/menu.rs`). Enforced:
  `a_main_menu_has_a_gutter_only_where_an_item_shows_an_icon_or_a_check` and
  `the_main_menus_columns_keep_their_check_column` in `gui/src/tests/band.rs`,
  `move_to_has_no_gutter` in `gui/src/tests/moving.rs`.
- **Copy ▸ holds the copies, and shows its icon once**: the row menu's and the file menu's Copy item has
  the copy icon; the items in its submenu have none, so it has no gutter (the same rule as Move to ▸'s
  folders). Enforced: `copy_has_no_gutter` in `gui/src/tests/copying.rs`.
- **A command shows its icon wherever a menu of Phantom's lists it**, the one its declaration names
  (`commands.rs`): ☰ ▸ Torrent shows the row menu's; File ▸ Add File… and View ▸ Command
  Palette… show theirs. Items that are macOS's (Edit's, Window's) and those with no command
  (Settings…, Close Window) have none. Enforced: `the_main_menus_torrent_menu_shows_the_row_menus_icons` in
  `gui/src/tests/band.rs`.
- **A tooltip is neutral**, the same in Light and Dark, never the error color (`kit/src/popover.rs`). The one
  exception is the small error icon before the text of a note about text that isn't allowed (Add's link,
  a name in Rename, Move/Place, New Folder, a file's Rename…, Save as…'s theme name, a Settings value under its label): one
  block, `Ui::refusal` (`refusal_line` without its surface), for all of them;
  the text keeps its color, the field no error outline. Settings' other refusals are the same line: a
  color in the theme editor, a file that isn't an image in the App icon's sheet, and settings that
  can't be read, on a card of their own. Enforced: the `…-note-icon` checks in
  `gui/src/tests.rs`, `tests/renaming.rs`, `tests/placing.rs` and `tests/settings.rs`, and there
  `…_has_the_error_icon` and `…_have_the_error_icon`.
- **A refusal never hides a control for longer than it takes to go to it**: it stays under its field until the text
  changes, but one over controls that work (Save as…'s, over the first theme's chips) also goes once the pointer comes onto it
  or the focus leaves the field. A press goes through it at any time. Enforced:
  `in_every_style_the_names_refusal_gives_way_to_the_chips_under_it` in `gui/src/tests/settings.rs`.
- **A setting row's notes sit tight under its label**, and its control is centred beside the two
  together (`Ui::setting_row`); a row with no note is one line. A note doesn't hang a line below the row.
  Enforced: `a_refused_value_is_noted_under_its_label_with_the_error_icon_and_the_control_centred` in
  `gui/src/tests/settings.rs`.
- **A field that opens in place of text moves nothing**: the text stays at the same x and y, the header
  keeps its height, nothing else in the pane shifts, and closing it puts everything back; its box grows
  outward round the text. The style's frame around the box (its `field_margin`) fits inside the header,
  short of the size and over the path's line: a style whose frame takes room has a roomier header, the
  name shown or edited. Enforced: `opening_the_field_moves_nothing` in `gui/src/tests/renaming.rs`.
- **A Rename or a Move running moves nothing either**: what the pane shows stays while it runs, so its
  height holds in every frame (Moving and Waiting to move keep the seeding limit
  Done had). Enforced:
  `a_rename_or_a_move_keeps_the_panes_height_in_every_frame` in `gui/src/tests/window.rs`.

- **Move to Folder… is a folder browser, not a tree** (#87). It shows one folder of the torrent at a time,
  opening in the torrent's own; a path bar names where you are, a click on a row goes in, a click on a part
  of the path goes back. Return is always Move, the default button; → or ⌘↓ go into the picked folder, ←
  or ⌘↑ go up, ↑ ↓ pick (⌫ isn't used: it isn't Finder's). The path is cut only when it doesn't fit the
  dialog: first the folders in the middle give way to one "…", the first folder's name is cut in its middle
  last (`path_parts`, `views/folders.rs`). A scrolling list in a dialog fades the edge with more beyond it
  (`Ui::scroll_ends`) and keeps a field's focus ring inside its viewport (`RING_ROOM`). Enforced:
  `gui/src/tests/folders.rs`.

## Gestures

- **The same gesture does the same thing in every list.** A double-click or Return opens: a torrent
  in the torrent list, a file in the Files list. Where nothing can be opened, a file that isn't on
  disk does nothing in the Files list, while a torrent's location that's gone says so (#312). A field
  keeps its own Return. Enforced: `a_double_click_on_a_file_opens_it`,
  `return_in_the_files_list_opens_the_selected_file`,
  `return_in_a_field_does_not_open_the_selected_file` and
  `a_file_not_on_disk_is_not_opened_by_a_double_click_or_return` in `gui/src/tests/files.rs`, and
  the generated test's `FileOpen` step.
- **Open is the one way to watch a video that isn't whole: there's no Play** (#126). It streams it to
  the system's default app for the file, with no setting and no picker; where that can't be done (an app
  that is not IINA and declares no `http` scheme (on Linux: no `%u`/`%U` in its `Exec` either), a file that's Off, a torrent being checked, the service not answering with a
  URL) Open does what it does for any file, and says nothing of it. It never resumes the torrent.
  Enforced: `gui/src/tests/streaming.rs`.
- **An action applies to every selected item.** Open, Reveal, Return, Copy magnet link, Pause,
  Resume, Remove, Delete and the priorities each do their work for the whole selection, skipping
  what it can't be done to (Open and Reveal skip an item that isn't on disk), and are offered when
  it can be done to any of them. The rule is the command's declaration (`commands.rs`), which the
  row menu, the palette, the menu bar and the keys all ask. The few that need one, Rename, are
  offered only with exactly one selected. A priority shows the cursor's value as current, but sets
  all.
- **A file's Priority has four words, and a click on its cell only turns it on or off** (#10):
  the file menu has one item, Priority ▸, whose submenu offers High, Normal, Low and Off, and the
  palette offers the four ("Priority: High" and so on; no keys). The submenu is
  `kit/src/menu.rs`'s, as the main menu's (☰) are: it opens when the pointer rests on the item, on a click, or with → or Return,
  closes back to the item with ← or Escape, takes a slanting move into it, and opens to the left or
  moves up where there's no room. It checks the one every selected file has (none for a mix), and the
  column shows the word, muted only for Off, sorting High, Normal, Low, Off. A click sends Off
  from High, Normal or Low, and Normal from Off; it never steps through High and Low. The cell
  looks the same hovered; only the cursor over it is the pointing hand.
  Enforced: `the_file_menu_offers_what_its_selection_allows`,
  `a_pick_in_the_file_menu_sets_every_selected_file_and_a_mix_has_no_check`,
  `priority_is_one_item_that_opens_its_submenu_on_hover`, `a_diagonal_move_into_the_priority_submenu_keeps_it_open`,
  `the_priority_submenu_opens_with_right_or_return_and_closes_back_with_left_or_escape`,
  `the_priority_submenu_stays_inside_the_smallest_window`, `priority_is_greyed_with_its_tip_while_the_torrent_comes_back`,
  `a_click_on_a_files_priority_turns_high_normal_and_low_off_and_off_normal` and
  `the_files_sort_by_priority_high_normal_low_off` in `gui/src/tests/files.rs`, and
  `the_palette_lists_the_selected_files_commands_as_the_file_menu_words_them`.
- **A double-click opens only the row clicked:** its first click selects that row alone, as a single
  click does, so the earlier selection isn't opened. Return, ⌘O and the menus act on everything
  selected.
- **Reveal hands the system every path in one call; Open opens one by one**, and asks first above 10
  items: "Open 12 torrents?" or "Open 300 files?", with Cancel and Open (the default), by every
  route, in a modal dialog like the clash dialog. Reveal never asks. A failure of several is one
  notice.

  Enforced: `open_and_reveal_act_on_every_selected_torrent`,
  `open_and_reveal_skip_a_selected_torrent_that_is_not_on_disk`,
  `return_with_several_torrents_selected_opens_all_and_says_what_failed_in_one_notice`,
  `a_double_click_with_several_torrents_selected_opens_only_the_row_clicked`,
  `ten_torrents_open_without_asking` and `eleven_torrents_ask_before_opening_and_cancel_opens_nothing`
  in `gui/src/tests.rs`; `return_with_several_files_selected_opens_each` and
  `several_files_selected_open_those_on_disk_and_skip_the_rest` in `gui/src/tests/files.rs`;
  `copy_magnet_link_is_offered_and_run_for_several_selected` in `gui/src/tests/menu_bar.rs`;
  `the_palette_asks_before_opening_eleven_torrents` in `gui/src/tests/palette.rs`; and the generated
  test's `ListReturn` and `FileOpen` steps.

- **Tab reaches every control, and each stop shows it**, with macOS's Keyboard navigation off too:
  in the main window ☰, the link field, Add (while it's on), Add file…, the torrent list, the details
  pane's tabs and Files list (or Copy), the status bar's notice, in the order they're read. A list is
  one stop, its rows moved by arrows. A list marks its cursor's row only while it has the focus;
  reached by the keyboard with no cursor, it marks its first row, selecting nothing; an empty list
  isn't a stop. Every window has Rune's `tab_visits_controls` (`every_window` in
  `gui/src/main.rs`), so a new control is a stop without asking. Enforced: `gui/src/tests/tab.rs`
  and `gui/src/tests/settings/tab.rs`.
- **A control takes the pointer where it is at rest and where it's drawn now** (ADR 0016): a style
  whose control changes shape on hover or press (Phantom Thieves' slab swells, tilts and shrinks)
  keeps the area that takes the pointer to the union of the two, so a shape change never moves the
  area out from under a pointer that was in it. Otherwise the control flickers: it loses the hover,
  shrinks back under the pointer, takes the hover again. The wiring stays on the idle shape, and
  `Wiring::reach` lets the drawn shape take the pointer too. A press held on it keeps it pressed and
  lands as the control's, wherever the shape went. A keyboard press (Space, or Return on the
  default button) shows the press as the pointer's does. Enforced, for every style and every style
  begun: `in_every_style_a_pointer_at_a_controls_edge_keeps_its_hover_and_press_steady`, and
  `phantom_thieves_add_takes_the_pointer_where_its_hover_swelled_it` and
  `what_reaches_past_the_part_takes_the_pointer_while_its_there`, in `gui/src/tests/wired.rs`.
- **A field's text never moves for its look** (ADR 0016): a field's text sits as far in from
  either end as its style says (`Spacing::field_text`: Phantom 8 points, Phantom Thieves 12) and in
  the middle of its height, and a screen that opens a field over a text (Rename) lays it out with the
  same length, so opening it, focusing it or refusing what's in it moves nothing. A style frames the
  editing and may set the text's font and colors; refused shows in the style's own way, never as a
  red outline, and the screen's note (the error icon before the text) says why. A shake as it's
  refused is a style's motion, over in a moment, and none while the window reduces motion. A field
  that's off (Add's, with no service) takes nothing and draws the style's off look. Enforced, for
  every style and every style begun: `in_every_style_a_refused_link_shows_its_note_and_moves_nothing`,
  `in_every_style_a_focused_field_draws_its_frame_otherwise` and
  `in_every_style_the_link_field_with_no_service_is_off`, in `gui/src/tests/fields.rs`, and
  `opening_the_field_moves_nothing` in `gui/src/tests/renaming.rs`.

## Platforms

Off macOS the app says what that platform says (`shortcuts.rs`, `client/src/platform/words.rs`):

| macOS | Linux | Windows |
|-------|-------|---------|
| ⌘ | Ctrl | Ctrl |
| Remove: ⌫ | Remove: Delete | as Linux |
| Delete: ⌘⌫ | Delete: Ctrl+Delete (Backspace is only text's) | as Linux |
| Reveal in Finder | Show in Files | Show in Explorer |
| the Trash, Move to Trash | the same | the Recycle Bin, Move to Recycle Bin |

- **The window buttons (the traffic lights) are centred vertically in their window's title band, 7 pt from the left edge, in the OS's order, in every theme; a theme restyles them, never moves them.** The top is (band − 14) / 2: 20 pt to their middle in the main window (40 pt band), 24 pt in Settings (48 pt). The band scales with the zoom and the lights don't, so they stay centred at every zoom (`ui::titlebar`, `gui/src/tests/lights.rs`). The band's ends swap with their side, the main menu (☰) at the
  other end (the field, Add and Add file… keep their order), nothing cut at the 640 pt minimum but the link field's placeholder, which ends in "…" (`gui/src/tests/band.rs`,
  `the_band_fits_whole_wherever_the_window_buttons_are`).
- **Off the Mac the menu bar is the main menu (☰)**: the same items, keys and greying, from one
  declaration (`menu_bar.rs`; `the_main_menu_shows_the_menu_bars_items_greyed_as_it_greys_them`),
  and the same windows in Window ▸ (Phantom, and Settings while it's open; `the_main_menus_window_list_is_the_macs`).
  What's the Mac's alone (About, Hide, Help's search) is left out.
- **The menu bar greys what can't be done, so its menus keep their shape; two commands are left
  out instead**: Cancel Check and Cancel Move appear in the menu bar, the main
  menu (☰) and the row menu only while they apply (a check under way, a move under way), because greyed they'd be noise in every torrent's menu. A separator left
  with nothing on one side goes with them. The rule is one flag in the command's declaration
  (`hide_when_off`, `commands.rs`), so the surfaces can't differ; behind a dialog they stay listed,
  greyed, as everything else. Enforced: `gui/src/tests/menu_hide.rs`.
- **A greyed command says why in its tip, where the service's answer is why**: the menu bar's
  and the main menu's items, the row and file menus' (greyed while an undo puts the torrent back),
  and the row's toggle. The words are `client::display`'s, the ones the CLI uses ("Already paused",
  "Drive MyDisk isn't connected", "Coming back from an Undo"). Where something else stops it
  (nothing selected, a dialog up, the command's own rule) there's no tip; the toggle falls back to
  the status word (`commands::Offer::why`).
- **A command shows its key wherever it's listed, but only where the key would do it**: of Resume and Pause,
  whose one key is Space, the one Space does to the selection; in the menu bar no key that the file
  list or a text field has while it's focused. None on what acts on a torrent that isn't the selection:
  another torrent's commands in the palette, a row's Resume or Pause button. The key and the rule are in the command's
  declaration (`Command::keys_in`, `commands.rs`). Enforced:
  `a_command_shows_its_key_exactly_where_the_key_does_it` in `gui/src/tests/menu_keys.rs` (#1786).
- **A key an open menu shows runs its item**, as AppKit's menus do: on the menu's selection, closing
  the menu (the row, file and main menus; the main menu's submenus too, as the menu bar's keys work
  while one of its menus is open). Space is also what presses a lit item, so it runs its own only while
  none is lit. Other shortcuts wait until the menu is closed; the palette and
  the clash dialog take none (`shortcuts::in_menu`, `gui/src/tests/menu_keys.rs`, #612).
- **The status bar's popovers (the notices', and "Peers can't connect"'s) are modal for the list's keys**: while one's open a torrent's or a file's
  shortcut and Space do nothing, and Escape closes it first; the app's keys (⌘Z, ⌘P) still run.
  One rule decides which overlay holds which keys (`overlay::blocks_keys`,
  `gui/src/tests/notices.rs`, #789).
- **A Move's question beats what the person opened to look at; questions queue.** A clash answer
  that comes while the palette, a menu or the notices popover is open closes it and shows its
  dialog. A question never interrupts another: a second Move's dialog waits behind the first's, and
  the clash dialog waits behind Open's "Open 12 torrents?". The person opening something over a
  dialog only hides it, its answers kept, until that closes (`overlay::closes`; enforced:
  `opening_one_closes_the_others` in `overlay.rs`,
  `a_dialog_whose_answer_comes_while_the_palette_is_open_closes_the_palette_and_shows_its_dialog`,
  `…_while_a_menu_is_open_closes_the_menu_and_shows_its_dialog`,
  `a_second_move_waits_for_the_first_ones_dialogs` and
  `a_menu_opened_over_the_dialog_hides_it_and_the_dialog_comes_back_with_its_answers` in
  `gui/src/tests/moving.rs`, #788).

## Sheets and windows

- **One sheet over Settings at a time**; opening one ends the open one (`open_over`, #567). Nothing in
  the palette, from either window, replaces an open sheet (#1685): what would isn't listed while one's
  open. Enforced: `nothing_picked_replaces_a_sheet` in `gui/src/tests/palette_places.rs`.
- **The theme sheet** (a theme's editor) and **Customize** (the App icon's):
  **only Done keeps** their changes (the editor's as one undo step). Every other way they end
  discards, as Cancel does, leaving no step for ⌘Z: Cancel, Esc, ⌘W, closing Settings, ⌘Q
  (`gui.json` keeps the theme from before; the next launch shows it) and going elsewhere (another sheet
  opening). Restore Defaults is a footer button
  (`tests/settings/restore.rs`).
  A sheet ends in full at once, and nothing of it happens later (`changes/session.rs`): a sheet
  that opens in its place starts from the theme put back, and what's done in it is kept; a ⌘Z
  that hadn't taken its step as the sheet ended takes none (Done keeps what the sheet showed).
  `tests/settings/ends.rs` generates the two windows' frames apart, Settings acting with no
  frame between. Pinned also by
  `tests/settings/saves.rs` (each end, and each way of going elsewhere, broken on its own to see it
  fail) and by the generated model in `tests/settings.rs`, whose steps reach ⌘W, a tab and App
  icon… from the palette; the palette's Edit… (Appearance ▸ Current theme) only an example test in
  `saves.rs` reaches.
- **The App icon's row is named as the current theme's**: **Edit…** changes the settings (the theme's, the
  icon's), **Choose…** picks the icon (the user, 2026-12-12). Enforced: the row's keys `app-icon-edit` and
  `app-icon-choose` in `tests/settings/customize.rs` and `tests/settings.rs`.
- **Customize's rows join and split as the editor's do**: with the same icon in both halves a row
  starts joined where its colors agree, split where they differ, with the editor's Join or Split
  (Join copies Light's color into Dark); with another icon in each half every row is split and has
  none, and each column sets its own half's icon, its cell empty where that icon has no such setting; only Done keeps a Join. Enforced:
  `a_row_offers_join_or_split_only_with_the_same_icon_in_both_halves`,
  `a_joined_row_sets_both_tints`, `split_then_done_keeps_separate_values`, `each_column_edits_its_own_halfs_icon`,
  `join_copies_lights_color_into_dark` and `escape_discards_a_join` in `tests/settings/customize.rs`.
- **The Dock shows the App icon's tints as kept**: they reach it on Customize's Done and at
  launch; the sheet's live picks, Cancel and Escape never do. On macOS the drawing is the Dock's
  alone: Finder's bundle icon stays the icon's own picture. Enforced:
  `the_dock_shows_the_tints_kept_by_done` in `tests/settings/customize.rs` (what both docks are
  given), `the_dock_shows_a_drawing_where_the_tints_draw_one` and
  `a_drawing_becomes_a_1024_px_png` in `gui/tests/appkit.rs` (macOS).
- **⌘W closes the front-most thing**: a sheet over Settings first (discarding, except the App
  icon's), then, pressed again, Settings (`a_second_cmd_w_closes_settings_after_the_look_sheet`).
- **The App icon's sheet** keeps its picks when closed by Esc or ⌘W, as one undo step
  (`changes/session.rs`). It ends at once, as the other two do: a ⌘Z that hadn't taken its step
  as it ended takes none, and the step it folds into is listed in the order the sheet ended
  (`a_late_icon_undo_does_not_end_a_look_sheet_opened_after_the_icon_sheet`,
  `the_icon_sheets_step_is_older_than_a_look_sheets_done_that_came_after`,
  `a_late_icon_undo_does_not_land_in_the_next_icon_sheet` in `tests/settings.rs`).
- **The App icon's sheet works from the keyboard** (the user): the arrows move from tile to tile
  in every direction, on from Pairs into Icons, picking nothing and scrolling the tile into view;
  Return or Space picks; opened from the keyboard, it starts on the icon in use. Return is Done's
  where no tile shows the keyboard's focus. A tile shows the style's own focus mark, never a second
  ring. Enforced: `gui/src/tests/settings/keys.rs`.
- **The App icon's sheet is a list of rows, two columns where two fit** (the user, 2026-12-17):
  a pair or an icon is a row with its picture at the start, the name beside it on one line (cut in the
  middle only where it doesn't fit, the full name on hover) and, for an icon, ◐ ☀ ☾ under the name.
  The picture is as tall as the row's content (name line, gap, chips) and the row is that plus a small
  padding, so no row looks taller than its icon. Rows share the sheet's width in equal columns of at
  least 220 pt: two at the sheet's widest, one at the Settings minimum. Chip outlines (2 pt, 1 pt
  out) stay 4 pt apart and clear of the name above. Enforced in `tests/settings.rs`:
  `the_icon_list_is_two_columns_where_two_fit`, `an_icon_is_as_tall_as_its_rows_content`,
  `no_name_in_the_icon_sheet_is_shortened_at_960_by_600`, `a_chips_outline_keeps_clear_of_the_name`.
- **Every row of that list is a quiet tile** (the user, 2026-12-17): filled with the grid's old cell
  colour (`tile_fill`), so a chip the colour of the sheet doesn't vanish on it; the chips draw the current
  theme's Light and Dark pages and texts (`a_row_not_in_use_has_the_tile_fill`,
  `the_app_icons_chips_follow_the_current_theme`).
- **What's in use is the accent over that fill**: a row with anything in use (a pair with both halves, an icon with
  ◐, ☀ or ☾) is covered with the accent at 16 % (24 % under the pointer), and the chip says which half;
  no ring round a picture (`what_is_in_use_is_filled_down_the_list`).
- **An icon's row in that sheet is a button**: a click anywhere on it but its ☀ and ☾ chips (and an
  added image's ×) picks the icon for both halves, as ◐ does, and a chip picks only its half. Its
  accessible name is what ◐ does ("Use Dark Hour in Light and Dark"), and it hovers as a pair's row
  does (`a_click_on_an_icons_tile_picks_both_halves_and_a_chip_only_its_half`).
- **A picture that re-renders keeps showing its last finished render** until the new one is
  ready, never an empty tile; a color dragged renders the first change and the last, not each
  one between (`Drawn` in `model/settings.rs`, App icon's Tile).

## Palette

- **Every command is declared once**, in `gui/src/commands.rs`; the menu bar, the menus, the palette,
  tooltips and keys read that declaration.
- **Recent comes first** when nothing is typed, and holds 3 entries (`RECENT` in `model/palette.rs`).
- **A choice is one row that opens a second step, not a row each** (Move to a folder, Sort by, the
  settings' choices; the user, 2026-12-15): the palette finds and does things fast, and has no row per
  value. *The one exception, by the user's decision (#87, 2026-12-16): the copies.* Copy ▸ in the row and
  file menus is a submenu, but the palette lists each as its own command ("Copy name", "Copy info hash",
  "Copy file path"), only where it applies: a person who types "copy" wants the thing at once, and
  there's no value to pick after it. Enforced: `the_palette_lists_each_copy_only_where_it_applies` in
  `gui/src/tests/copying.rs`.
- **What's listed as ⌘P opens** (the user, 2026-12-29, #1685): what acts on what's selected or current,
  or on the app. One of a set (a tab, a page, a priority, a saved theme), an on or off setting and a
  button of the page or sheet in front have trigger words, and are listed once one is typed; a
  control inside an editor has no row. Enforced: `gui/src/tests/palette_places.rs`.
- **Another torrent's commands need a word of its name** (the user, 2026-12-29): with nothing typed the palette
  has none of them, however many torrents there are, so that browsing what can be done stays possible. The
  rule is trigger words any entry may have (`Entry::triggers`), not one about torrents. No key is shown there, as
  it would act on the selection. Past 50 rows no other torrent is listed, and the list says how many it holds.
  Enforced: `gui/src/tests/palette_triggers.rs`.
- **The list is ten lines' height, a heading being one** (`VISIBLE_LINES` in `kit/src/palette.rs`): a heading is
  exactly as tall as a row, so the height doesn't depend on what's listed and nothing is cut as it opens; the rest
  scrolls. A window too low for ten has the whole lines that fit, and fewer than ten lines make a shorter panel.
  Enforced: `the_palette_list_ends_at_a_whole_row_with_no_scroll_bar`.
