# Service recipes

The places a change touches, in order. Each step names a file and a symbol; what that code does
is in its own doc comment. Words follow [GLOSSARY.md](GLOSSARY.md).

## A new service setting

A setting kept in `settings.json`, changed by `SetSetting`, undone by `UndoSetting`. A value the
app alone keeps is [gui/RECIPES.md](../gui/RECIPES.md). The matches over `Setting` and
`SettingName` have no `_` arm, so the compiler lists the places that still need an arm.

1. **The protocol**, `proto/src/settings.rs`: a variant of `SettingName` with its row in
   `SettingName::ALL` and `SettingName::key`; a variant of `Setting` with its arm in
   `Setting::name`; a field of `Settings` for what clients read. A value with a range is a type
   with a checked `new`, refused with a `Refusal` variant (`SpeedLimit`, `Ratio`).
2. **The rules**, `settings_changes/src/lib.rs`: a field of `Settings` with its `Default`, and
   `service/src/settings.rs`: the field of `File` and in both `From` impls; its arm in `set`, in `Command::set` and in `restored`. If the engine
   or the OS must be told, a `Do` variant, its place in `next` and its arm in `carried_out`.
3. **What clients read**, `settings_changes/src/lib.rs` `Settings::for_clients` (the field of
   `proto::Settings`), and **the service**, `service/src/settings/actor.rs` `apply` (the arm for a new `Do`; the engine method it calls is
   in `service/src/engine/mod.rs`).
4. **The words**, `client/src/display/settings.rs`: `setting_label`, `setting_short` (when the label is
   too long for "… is back to …"), `setting_value`, and `refusal` (`display/torrents.rs`) for a new `Refusal`. Text a
   person types is read in `client/src/setting.rs`.
5. **The CLI**, `cli/src/main.rs`: a variant of `SettingName` and its `Set` and `Unset` arms; its
   words in the `SettingsChange` help.
6. **The GUI**, `gui/src/model/settings.rs`: one `ServiceSetting::new(…)` row in `SERVICE` (and its
   length), with its tab, control and keywords. The screen, the palette and the sheet read that
   row: add no list of settings anywhere, and nothing to the fake (`gui/src/service/memory.rs`),
   which runs `settings_changes`. A control `Control` has no kind for is a new variant there,
   with its view in `gui/src/views/settings.rs`.

Tests:

- `settings_changes/src/tests.rs`: its `set(…)` samples and a row in `decide_rows`; a row in
  `next_follows_the_table` for a new `Do`.
- `service/src/settings.rs`: its field in `settings()`, and a test that a file without it loads
  its default, as `a_file_without_keep_awake_has_it_off` does.
- `service/tests/settings.rs` and `service/tests/settings_undo.rs`: through `client` against the
  real service; a step in the generated sequence, and in `service/src/engine/tests.rs` when the
  engine applies it.
- `client/src/display/label_tests.rs`: its key in `KEYS` of the notice test; `cli/src/main.rs`: a test of
  its `Set` and `Unset`.
- `gui/src/model/settings/tests.rs`: `every_service_setting_is_declared_once` covers the row;
  `gui/src/tests/settings.rs` (a `Step`), `gui/src/service/memory/settings_tests.rs` (`setting()`)
  and `gui/src/tests/palette_settings.rs` take the setting through the app.

Examples: [`945ab0de`](https://github.com/HugeLetters/phantom/commit/945ab0de) (#139, speed
limits, applied at once) and [`f591d2c2`](https://github.com/HugeLetters/phantom/commit/f591d2c2)
(#145, seeding limits) went through every step above but the last, which was then a row in each
of the screen, the palette and the sheet; [`fe346357`](https://github.com/HugeLetters/phantom/commit/fe346357)
(#565) made that one `SERVICE` row.
