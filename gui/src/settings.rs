//! The GUI's own settings, `gui.json` in the data dir: what [`GuiSettings`] names. Settings are
//! the defaults plus whatever the file overrides ([`proto::tolerant`]), and the Active Look
//! Theme and each saved one are read as their styles declare their settings ([`Theme::read`],
//! [`saved::read`]): at startup
//! [`repair`] keeps a copy of a bad file as `gui.invalid.json` and writes the valid values back,
//! so the stores that read it afterwards (Rune's `Prefs`) see a good file and no valid value is
//! lost.

pub mod file;

use std::io;
use std::path::Path;

use proto::{files, tolerant};
use serde::{Deserialize, Serialize};

use crate::model::layout::{Column, ColumnOrder, ColumnWidths, PaneHeight, PaneTab, WindowPrefs};
use crate::model::recent::RecentFolders;
use crate::model::settings::size::{Size, WindowSize};
use crate::model::zoom::{Zoom, Zooms};
use crate::platform::app_icon::{Icons, Written};
use crate::style::icon::IconSettings;
use crate::style::saved::{self, Saved};
use crate::style::theme::{Looks, Stored, Theme};

/// Every key of `gui.json`: [`crate::platform::app_icon::SETTING`],
/// [`crate::platform::app_icon::WRITTEN`], [`crate::style::icon::SETTING`], [`crate::style::theme::SETTING`],
/// [`crate::style::saved::SETTING`], and the main window's [`crate::model::layout::COLUMN_ORDER`],
/// [`crate::model::layout::HIDDEN_COLUMNS`], [`crate::model::layout::COLUMN_WIDTHS`],
/// [`crate::model::layout::PANE_HEIGHT`] and
/// [`crate::model::layout::PANE_TAB`], and Settings' [`crate::model::settings::size::SETTING`], and every window's [`crate::model::zoom::SETTING`].
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default)]
pub struct GuiSettings {
    pub app_icon: Option<Icons>,
    pub app_icon_written: Option<Written>,
    /// The icons' own settings ([`crate::style::icon::SETTING`]).
    pub app_icon_settings: IconSettings,
    /// Stored as `"look_preset"`: keys keep their names, so no setup resets.
    #[serde(rename = "look_preset")]
    pub theme: Stored,
    /// Each as [`saved::read`] reads it: one that's off is repaired or dropped alone.
    #[serde(rename = "saved_presets")]
    pub saved_themes: Vec<serde_json::Value>,
    /// The list's columns in the person's order (#33).
    pub column_order: ColumnOrder,
    /// The list's columns the person hid (#33).
    pub hidden_columns: Vec<Column>,
    /// The widths the person dragged the list's columns to (#352).
    pub column_widths: ColumnWidths,
    /// The height the details pane's divider was let go at (#33).
    pub pane_height: Option<PaneHeight>,
    /// The details pane's tab last shown (#33).
    pub details_tab: PaneTab,
    /// The folders Move to ▸ offers ([`crate::model::recent::SETTING`]).
    pub recent_folders: Vec<proto::AbsolutePath>,
    /// The size Settings' window was left at, off macOS ([`crate::model::settings::size`]).
    pub settings_window_size: Option<Size>,
    /// The zoom of every window ([`crate::model::zoom`], #1018), none at 100% never set.
    pub zoom: Option<Zoom>,
}

/// What `gui.json` keeps, as the stores that read and keep each value: the one path the app and
/// its tests both open it through. Each value is read as its own type reads it (an invalid one is
/// its default; [`repair`] has already reset it and told) and keeps its own changes in the file.
pub struct Stores {
    pub looks: Looks,
    pub saved: Saved,
    pub recent: RecentFolders,
    pub prefs: WindowPrefs,
    pub settings_size: WindowSize,
    pub zoom: Zooms,
}

impl Stores {
    /// The stores of the `gui.json` at `path`. Headless, only the current theme is read (so a
    /// still can show a setting); nothing is kept anywhere, and the rest are as a fresh install's.
    pub fn open(path: &Path, headless: bool) -> Stores {
        if headless {
            return Stores {
                looks: Looks::read_in(path),
                saved: Saved::default(),
                recent: RecentFolders::default(),
                prefs: WindowPrefs::default(),
                settings_size: WindowSize::default(),
                zoom: Zooms::read_in(path),
            };
        }
        Stores {
            looks: Looks::kept_in(path),
            saved: Saved::kept_in(path),
            recent: RecentFolders::kept_in(path),
            prefs: WindowPrefs::kept_in(path),
            settings_size: WindowSize::kept_in(path),
            zoom: Zooms::kept_in(path),
        }
    }
}

/// Phantom's own records (the icon it wrote, the folders last moved to, the size Settings was left
/// at), not something a person sets: reset silently.
const INTERNAL: [&str; 3] = ["app_icon_written", "recent_folders", "settings_window_size"];

/// Reads `path` and, if some of it was invalid, keeps a copy and writes the repaired file. Returns
/// the names reset; the file not being there is none.
pub fn repair(path: &Path) -> io::Result<Vec<String>> {
    Ok(repair_file(path)?.reset)
}

/// [`files::repair`] with [`decode`], for the one repair every read of `gui.json` goes through.
fn repair_file(path: &Path) -> io::Result<tolerant::Decoded<GuiSettings>> {
    files::repair(path, |bytes| {
        let (value, reset) = decode(bytes);
        tolerant::Decoded { value, reset }
    })
}

/// `bytes` as settings, and the names of those reset: each key as [`tolerant::decode`] reads it,
/// the themes, active and saved, as their styles do.
fn decode(bytes: &[u8]) -> (GuiSettings, Vec<String>) {
    let mut decoded = tolerant::decode::<GuiSettings>(bytes, &INTERNAL);
    let (theme, reset) = Theme::read(&decoded.value.theme);
    decoded.value.theme = theme.stored();
    decoded.reset.extend(reset);
    let (themes, reset) = saved::read(&decoded.value.saved_themes);
    decoded.value.saved_themes = saved::stored(&themes).into_iter().map(|s| serde_json::to_value(s).expect("JSON")).collect();
    decoded.reset.extend(reset);
    (decoded.value, decoded.reset)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::*;
    use crate::model::layout::{COLUMN_ORDER, COLUMN_WIDTHS, HIDDEN_COLUMNS, Kept, PANE_HEIGHT, PANE_TAB};
    use crate::model::recent::SETTING as RECENT;
    use crate::model::settings::size::SETTING as SETTINGS_SIZE;
    use crate::model::zoom::SETTING as ZOOM;
    use crate::platform::app_icon::{SETTING, WRITTEN};
    use crate::style::icon::SETTING as TINTS;
    use crate::style::saved::SETTING as SAVED;
    use crate::style::saved::tests::saved;
    use crate::style::tests::theme;
    use crate::style::theme::SETTING as THEME;

    fn icons() -> impl Strategy<Value = Option<Icons>> {
        prop_oneof![
            Just(None),
            "[a-z-]{1,8}".prop_map(|icon| Some(Icons::One { icon })),
            ("[a-z-]{1,8}", "[a-z-]{1,8}").prop_map(|(dark, light)| Some(Icons::Pair { dark, light })),
        ]
    }

    /// Phantom's Tile in each half, as kept: Original isn't.
    fn tints() -> impl Strategy<Value = IconSettings> {
        use crate::style::icon::{IconHalves, Tint, stored};
        let tint = prop_oneof![Just(Tint::Original), Just(Tint::Follow), crate::style::setting::harness::rgb().prop_map(Tint::Color)];
        (tint.clone(), tint).prop_map(|(light, dark)| {
            let halves = IconHalves { light: [("tile".into(), light)].into(), dark: [("tile".into(), dark)].into() };
            stored(&[("phantom".to_owned(), halves)].into())
        })
    }

    fn written() -> impl Strategy<Value = Option<Written>> {
        proptest::option::of(("[a-z-]{1,8}", any::<u64>()).prop_map(|(id, fingerprint)| Written { id, fingerprint }))
    }

    fn widths() -> impl Strategy<Value = ColumnWidths> {
        let resizable: Vec<Column> = Column::ALL.into_iter().filter(|c| *c != Column::Status).collect();
        proptest::collection::btree_map(proptest::sample::select(resizable), (40u16..900).prop_map(f32::from), 0..4)
            .prop_map(|widths| ColumnWidths::try_from(widths).unwrap())
    }

    #[allow(clippy::type_complexity)]
    fn layout() -> impl Strategy<Value = (ColumnOrder, Vec<Column>, ColumnWidths, Option<PaneHeight>, PaneTab)> {
        let order = Just(Column::ALL.to_vec()).prop_shuffle().prop_map(|o| ColumnOrder::try_from(o).unwrap());
        let hidden = proptest::sample::subsequence(Column::ALL.to_vec(), 0..Column::ALL.len());
        let tab = proptest::sample::select(PaneTab::ALL.to_vec());
        (order, hidden, widths(), proptest::option::of((60u16..1200).prop_map(|h| PaneHeight::try_from(f32::from(h)).unwrap())), tab)
    }

    fn settings() -> impl Strategy<Value = GuiSettings> {
        let recent = proptest::collection::vec("/[a-z]{1,6}(/[a-z]{1,6})?", 0..=5)
            .prop_map(|paths| paths.into_iter().map(proto::platform::test_path).collect::<Vec<_>>());
        let zoom =
            proptest::option::of(proptest::sample::select(crate::model::zoom::STEPS.to_vec()).prop_map(|p| Zoom::try_from(p).unwrap()));
        let size = proptest::option::of((1u16..4000, 1u16..4000).prop_map(|(w, h)| Size::try_from([f32::from(w), f32::from(h)]).unwrap()));
        (icons(), written(), tints(), theme(), saved(), layout(), recent, size, zoom).prop_map(
            |(
                app_icon,
                app_icon_written,
                app_icon_settings,
                theme,
                themes,
                (order, hidden, widths, height, tab),
                recent_folders,
                settings_window_size,
                zoom,
            )| {
                GuiSettings {
                    app_icon,
                    app_icon_written,
                    app_icon_settings,
                    theme: theme.stored(),
                    saved_themes: saved::stored(&themes).into_iter().map(|s| serde_json::to_value(s).unwrap()).collect(),
                    column_order: order,
                    hidden_columns: hidden,
                    column_widths: widths,
                    pane_height: height,
                    details_tab: tab,
                    recent_folders,
                    settings_window_size,
                    zoom,
                }
            },
        )
    }

    proptest! {
        #[test]
        fn the_fields_are_the_keys_the_stores_use(settings in settings()) {
            let value = serde_json::to_value(settings).unwrap();
            let keys: std::collections::BTreeSet<_> = value.as_object().unwrap().keys().cloned().collect();
            let expected = [SETTING, WRITTEN, TINTS, THEME, SAVED, COLUMN_ORDER, HIDDEN_COLUMNS, COLUMN_WIDTHS, PANE_HEIGHT, PANE_TAB, RECENT, SETTINGS_SIZE, ZOOM].map(String::from).into_iter().collect();
            prop_assert_eq!(keys, expected);
        }

        /// The folders last moved to are Phantom's record, not a setting: one that isn't a list of
        /// absolute paths is forgotten, silently.
        #[test]
        fn an_invalid_list_of_recent_folders_is_reset_silently(settings in settings(), bad in prop_oneof![Just(json!("Films")), Just(json!(["relative/path"])), Just(json!(7))]) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("gui.json");
            let mut file = serde_json::to_value(&settings).unwrap();
            file[RECENT] = bad;
            std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
            prop_assert!(repair(&path).unwrap().is_empty());
            prop_assert_eq!(decode(&std::fs::read(&path).unwrap()).0, GuiSettings { recent_folders: Vec::new(), ..settings });
        }

        /// The size Settings was left at is Phantom's record: one that's no size is forgotten,
        /// silently, and the window opens at its default.
        #[test]
        fn an_invalid_settings_window_size_is_reset_silently(settings in settings(), bad in prop_oneof![Just(json!([0.0, 400.0])), Just(json!("big")), Just(json!([600.0]))]) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("gui.json");
            let mut file = serde_json::to_value(&settings).unwrap();
            file[SETTINGS_SIZE] = bad;
            std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
            prop_assert!(repair(&path).unwrap().is_empty());
            prop_assert!(!files::invalid_copy(&path).exists());
            prop_assert_eq!(decode(&std::fs::read(&path).unwrap()).0, GuiSettings { settings_window_size: None, ..settings });
        }

        #[test]
        fn an_invalid_record_of_the_icon_written_is_reset_silently(settings in settings()) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("gui.json");
            let mut file = serde_json::to_value(&settings).unwrap();
            file[WRITTEN] = json!("nonsense");
            std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
            prop_assert!(repair(&path).unwrap().is_empty());
            prop_assert!(!files::invalid_copy(&path).exists());
            prop_assert_eq!(decode(&std::fs::read(&path).unwrap()).0, GuiSettings { app_icon_written: None, ..settings });
        }

        /// Good settings read back as they are and are left alone; a bad field is reset, named and
        /// written back with the others kept, and the file as it was kept as a copy.
        #[test]
        fn settings_round_trip_and_a_bad_field_is_reset_with_the_others_kept(settings in settings(), which in 0..19usize) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("gui.json");
            let good = serde_json::to_vec(&settings).unwrap();
            std::fs::write(&path, &good).unwrap();
            prop_assert!(repair(&path).unwrap().is_empty());
            prop_assert!(!files::invalid_copy(&path).exists());
            prop_assert_eq!(&std::fs::read(&path).unwrap(), &good, "left alone");

            let mut file: Value = serde_json::from_slice(&good).unwrap();
            let mut expected = settings.clone();
            let name = match which {
                0 => {
                    file[SETTING] = json!({"icon": 7});
                    expected.app_icon = None;
                    SETTING.to_owned()
                }
                1 => {
                    file[THEME] = json!("dark");
                    expected.theme = Stored::default();
                    THEME.to_owned()
                }
                // A style setting its style doesn't have, and a style there isn't.
                2 => {
                    file[THEME]["light"]["settings"]["nonsense"] = json!(1);
                    format!("{THEME}.light.nonsense")
                }
                3 => {
                    file[THEME]["dark"]["theme"] = json!("gone");
                    expected.theme.dark = Stored::default().dark;
                    format!("{THEME}.dark")
                }
                // The saved themes: not a list; a saved one's style there isn't, or setting of
                // the wrong kind.
                4 => {
                    file[SAVED] = json!({"Calm": 1});
                    expected.saved_themes = Vec::new();
                    SAVED.to_owned()
                }
                5 => {
                    file[SAVED] = json!([{"name": "Calm", "light": {"theme": "gone"}, "dark": Stored::default().dark}]);
                    let fresh = Stored::default();
                    expected.saved_themes = vec![json!({"name": "Calm", "light": fresh.light, "dark": fresh.dark})];
                    format!("{SAVED}.\"Calm\".light")
                }
                // A column there isn't; a height that isn't a number.
                7 => {
                    file[HIDDEN_COLUMNS] = json!(["nonsense"]);
                    expected.hidden_columns = Vec::new();
                    HIDDEN_COLUMNS.to_owned()
                }
                8 => {
                    file[PANE_HEIGHT] = json!("tall");
                    expected.pane_height = None;
                    PANE_HEIGHT.to_owned()
                }
                // An order that leaves columns out; a tab there isn't.
                9 => {
                    file[COLUMN_ORDER] = json!(["name", "eta"]);
                    expected.column_order = ColumnOrder::default();
                    COLUMN_ORDER.to_owned()
                }
                10 => {
                    file[PANE_TAB] = json!("peers");
                    expected.details_tab = PaneTab::default();
                    PANE_TAB.to_owned()
                }
                // A height that's no height: zero or less.
                11 => {
                    file[PANE_HEIGHT] = json!(-400.0);
                    expected.pane_height = None;
                    PANE_HEIGHT.to_owned()
                }
                // Widths that aren't: a negative one, one for no column, one for Status.
                12 => {
                    file[COLUMN_WIDTHS] = json!({"name": -4.0});
                    expected.column_widths = ColumnWidths::default();
                    COLUMN_WIDTHS.to_owned()
                }
                13 => {
                    file[COLUMN_WIDTHS] = json!({"nonsense": 90.0});
                    expected.column_widths = ColumnWidths::default();
                    COLUMN_WIDTHS.to_owned()
                }
                // An icon's setting that's no tint; a half that's no half.
                14 => {
                    file[TINTS] = json!({"phantom": {"dark": {"tile": "blue"}}});
                    expected.app_icon_settings = IconSettings::new();
                    TINTS.to_owned()
                }
                15 => {
                    file[TINTS] = json!({"phantom": {"sideways": {"tile": "follow"}}});
                    expected.app_icon_settings = IconSettings::new();
                    TINTS.to_owned()
                }
                // A tint an older build wrote, a bare `[r, g, b]`: no migration, so it's reset.
                16 => {
                    file[TINTS] = json!({"phantom": {"dark": {"tile": [0, 150, 0]}}});
                    expected.app_icon_settings = IconSettings::new();
                    TINTS.to_owned()
                }
                // A zoom that's no step, or no number: reset, and told (a person set it).
                17 => {
                    file[ZOOM] = json!(133);
                    expected.zoom = None;
                    ZOOM.to_owned()
                }
                18 => {
                    file[ZOOM] = json!("big");
                    expected.zoom = None;
                    ZOOM.to_owned()
                }
                _ => {
                    let mut dark = Stored::default().dark;
                    dark.settings.insert("tone".into(), json!(7));
                    file[SAVED] = json!([{"name": "Calm", "light": Stored::default().light, "dark": dark}]);
                    let fresh = Stored::default();
                    expected.saved_themes = vec![json!({"name": "Calm", "light": fresh.light, "dark": fresh.dark})];
                    format!("{SAVED}.\"Calm\".dark.tone")
                }
            };
            let bad = serde_json::to_vec(&file).unwrap();
            std::fs::write(&path, &bad).unwrap();
            prop_assert_eq!(repair(&path).unwrap(), vec![name]);
            prop_assert_eq!(std::fs::read(files::invalid_copy(&path)).unwrap(), bad);
            let repaired: GuiSettings = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            prop_assert_eq!(&repaired, &expected);
            prop_assert!(decode(&std::fs::read(&path).unwrap()).1.is_empty(), "the repaired file reads clean");
        }
    }

    /// The one path the app and its tests open `gui.json` through (`main` calls [`Stores::open`] with
    /// the data dir's file): each store reads its value as its own type does, so what [`repair`]
    /// resets (a pane height not above zero, which the tests once read raw) is its default here too,
    /// and each change is kept in the file, beside the others.
    #[test]
    fn the_stores_read_each_value_as_its_type_and_keep_their_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        let file = json!({
            (HIDDEN_COLUMNS): ["size"],
            (PANE_HEIGHT): 0.0,
            (PANE_TAB): "info",
            (RECENT): [proto::platform::test_path("/Volumes/Films")],
            (SAVED): [],
        });
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

        let mut stores = Stores::open(&path, false);
        assert_eq!(stores.prefs.kept.hidden, [Column::Size].into(), "a valid value is read");
        assert_eq!(stores.prefs.tab(), PaneTab::Info);
        assert_eq!(stores.prefs.kept.pane_height, None, "a height of 0 is no height, as `repair` resets it");
        assert_eq!(stores.recent.list(), [proto::platform::test_path("/Volumes/Films")]);

        stores.prefs.set_pane_height(240.0);
        stores.recent.record(proto::platform::test_path("/Volumes/Music"));
        assert_eq!(Kept::read_at(&path).pane_height, Some(240.0), "a change is kept");
        let reopened = Stores::open(&path, false);
        assert_eq!(reopened.prefs.kept, Kept::read_at(&path), "what's kept is what the next start reads");
        assert_eq!(reopened.recent.list().len(), 2);
        assert_eq!(reopened.looks.theme(), &Theme::fresh(), "no Theme kept is a fresh install's");
        let kept: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(kept[HIDDEN_COLUMNS], json!(["size"]), "the other keys stay");

        let mut headless = Stores::open(&path, true);
        headless.prefs.set_pane_height(500.0);
        assert_eq!(Kept::read_at(&path).pane_height, Some(240.0), "headless keeps nothing");
    }
}
