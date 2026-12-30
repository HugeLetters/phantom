# GUI recipes

The places a change touches, in order. Each step names a file and a symbol; what that code does
is in its own doc comment. Words follow [GLOSSARY.md](GLOSSARY.md).

## A new command

One `Decl` in `gui/src/commands.rs` feeds the row menu, the file menu, the palette, the menu bar,
the empty list, the tooltips and the keys. Add nothing to those: no list of commands in a view,
no key match in `shortcuts.rs`, no `when` rule in a view.

1. **Declare it** in `gui/src/commands.rs`: a variant of the `listed_enum!` of its kind
   (`OnTorrents`, `OnFiles`, `InApp`, `OnSheet`) and its arm in that kind's `decl`. Keys go in a
   const beside `OPEN_KEYS`; a surface shows them by `Command::hint`, never by hand. `run` calls a function in `model`, never view code. Its `scope` says where
   it belongs and, with `triggered_by_name()`, that the palette lists it only once a trigger word is typed. A kind that
   acts on torrents or files also takes its arm in `action` (a new `proto::Action` is
   [proto/RECIPES.md](../proto/RECIPES.md)) and in `group`; one worded for a selection, its arm in `wording`.
2. **Its icon**, if it has one: a variant of `Icon` in `kit/src/icon.rs` with its row in that
   file's `every!`, drawn in `gui/src/style/phantom/icons.rs`.
3. **Its words** in `client::display` (`client/src/display/`), so the CLI shares them.
4. **The menu bar** places commands by hand: `torrent()` in `gui/src/menu_bar.rs` for an
   `OnTorrents`, or an `app(InApp::…, &ctx)` item in the menu that holds it.
5. **The screen that offers it** registers it with `Mounted::offer`, in `gui/src/views/table.rs`
   or `gui/src/views/details.rs` (what each registers is there). A command no view registers is
   offered nowhere.

Tests, in `gui/src/commands.rs` unless said:

- `a_torrent_command_is_offered_by_its_rule_for_every_selection`: its arm in `want`.
- `gui/src/tests/palette_places.rs`: its name in each place's row, at once or once typed.
- `no_two_commands_in_one_scope_share_an_id_or_a_key`,
  `an_ellipsis_ends_only_a_command_that_asks_first` (add a command that asks first to its list)
  and `every_listed_command_has_keywords` cover it once declared.
- `gui/src/tests/menu_keys.rs` covers its key: shown wherever it's listed, exactly where it does it.
- What `run` does: a test through `model` against the fake, in `gui/src/tests/`, and a step in
  `gui/src/tests/generated.rs` when it changes state.
- `gui/src/tests/surfaces.txt`: rewrite with `PHANTOM_WRITE_SURFACES=1` and read the diff; it
  must show only the places this command appears.

Examples: [`635d24f2`](https://github.com/HugeLetters/phantom/commit/635d24f2) (#485) made every
command a `Decl` and added `OnSheet`; [`35baf765`](https://github.com/HugeLetters/phantom/commit/35baf765)
(#358) added the file commands, Rename… and Move to Folder…. [`2a4a4892`](https://github.com/HugeLetters/phantom/commit/2a4a4892)
(#398) placed the commands in the menu bar.

## A new GUI-only setting

A value the app keeps in `gui.json`, not the service's (a service setting is
[service/RECIPES.md](../service/RECIPES.md)). Add no second file and no read of the file outside
`gui/src/settings/file.rs`.

1. **Its store** in the module that owns the value: a `SETTING` key const and a type with
   `kept_in(path)`, reading and keeping through `settings::file` (`read_at`, `keep_logged_at`).
   The smallest is `RecentFolders` in `gui/src/model/recent.rs`.
2. **The file's shape** in `gui/src/settings.rs`: a field of `GuiSettings`, the store in `Stores`
   and in both arms of `Stores::open`; in `INTERNAL` when it is Phantom's own record and not
   something a person sets. A value whose type needs more than its serde decode to repair goes
   through `decode`.
3. **The app opens it**: `Stores::open` is called once, in `gui/src/main.rs`; the store is a field
   of `Phantom` (`gui/src/model.rs`).
4. **Shown in Settings**, if a person sets it: its name in `APPEARANCE` (`gui/src/model/settings.rs`),
   its words in `setting_label` and `setting_short` (`client/src/display/settings.rs`), its row in
   `gui/src/views/settings.rs`. If ⌘Z takes it back, a kind in `AppSetting`
   (`gui/src/changes/machine.rs`) and its row in that machine's tables.

Tests, in `gui/src/settings.rs`: its generator in `settings()`, its key in
`the_fields_are_the_keys_the_stores_use`, a bad value in
`settings_round_trip_and_a_bad_field_is_reset_with_the_others_kept` (or its own test beside
`an_invalid_list_of_recent_folders_is_reset_silently` when it is `INTERNAL`), and its store in
`the_stores_read_each_value_as_its_type_and_keep_their_changes`. Its own behaviour is tested in
its module, through the app against the fake.

Examples: [`c1f5d2e6`](https://github.com/HugeLetters/phantom/commit/c1f5d2e6) (#347) added
`recent_folders`; [`a6c0b374`](https://github.com/HugeLetters/phantom/commit/a6c0b374) (#535)
made each value read, repair and write itself; [`5d7769d1`](https://github.com/HugeLetters/phantom/commit/5d7769d1)
(#544) kept the App icon's choice on every platform.
