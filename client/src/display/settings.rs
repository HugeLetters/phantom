//! Settings: their labels and values, their changes and undo, what was reset, the themes, the App icon and `gui.json`.

use super::*;

/// The note under a setting's label, from its key in the settings file; `None` when it has none.
pub fn setting_note(key: &str) -> Option<&'static str> {
    match key {
        "upnp" => Some("Asks the router to forward the listening port to Phantom"),
        "start_new_torrents" => Some("Added torrents will start downloading immediately"),
        "keep_awake" => Some("While downloading, fetching torrent info or checking torrents"),
        _ => None,
    }
}

/// What a person calls a setting, from its key in the settings file; a key without a label is
/// shown as it is.
pub fn setting_label(key: &str) -> &str {
    match key {
        "listen_port" => "Listening port",
        "upnp" => "UPnP",
        "default_destination" => "Default download folder",
        "start_new_torrents" => "Start new torrents",
        "keep_awake" => "Keep awake",
        "download_limit" => "Download limit",
        "upload_limit" => "Upload limit",
        "seed_ratio" => "Stop seeding at ratio",
        "seed_time" => "Stop seeding after",
        "app_icon" => "App icon",
        "app_icon_settings" => "App icon colors",
        "look_preset" => "Current theme",
        "saved_presets" => "Themes",
        "zoom" => "Zoom",
        key => key,
    }
}

/// A setting's short name, as an undo of it tells it ("Port is back to 6881") and Edit ▸ Undo names
/// it ([`undo_change`]); one without a short name, as it is.
pub fn setting_short(key: &str) -> &str {
    match key {
        "listen_port" => "Port",
        "default_destination" => "Default folder",
        "seed_ratio" => "Seeding ratio",
        "seed_time" => "Seeding time",
        key => setting_label(key),
    }
}

/// What an undo tells of a setting `short` ([`setting_short`]) it took back: "Port is back to
/// 6881"; a theme setting split by Appearance is named with it, "Light Tone is back to Dark".
pub(crate) fn back_to(short: &str, value: &str) -> String {
    format!("{short} is back to {value}")
}

/// An App icon change, as Edit ▸ Undo names it: "App icon: Dark Hour → Memento Mori".
pub fn app_icon_change(old: &str, new: &str) -> String {
    format!("{}: {}", setting_short("app_icon"), changed(old, new))
}

/// The value of the service setting `name` in `settings`, as an undo tells it: "6881", "automatic
/// (now 51413)" for a port the service picked, "on", "unlimited", the folder, "none".
pub fn setting_value(name: proto::SettingName, settings: &proto::Settings) -> String {
    use proto::SettingName;
    let on = |on: bool| if on { "on" } else { "off" }.to_owned();
    match name {
        SettingName::DefaultDestination => settings.default_destination.as_ref().map_or("none".into(), |f| f.display().to_string()),
        SettingName::ListenPort => match settings.listen_port {
            proto::ListenPort::Pinned(port) => port.to_string(),
            proto::ListenPort::Picked(port) => format!("automatic (now {port})"),
        },
        SettingName::Upnp => on(settings.upnp),
        SettingName::StartNewTorrents => on(settings.start_new_torrents),
        SettingName::KeepAwake => on(settings.keep_awake),
        SettingName::DownloadLimit => settings.speed_limits.download.map_or("unlimited".into(), speed_limit),
        SettingName::UploadLimit => settings.speed_limits.upload.map_or("unlimited".into(), speed_limit),
        SettingName::SeedRatio => settings.seeding.ratio.map_or("never".into(), ratio),
        SettingName::SeedTime => settings.seeding.time.map_or("never".into(), seed_time),
    }
}

/// What an undo of the service setting `name` tells: "Port is back to 6881".
pub fn setting_undone(name: proto::SettingName, settings: &proto::Settings) -> String {
    back_to(setting_short(name.key()), &setting_value(name, settings))
}

/// What the bar says of an undo of a change to the saved themes: the theme's name, which the
/// user chose, is the list's ([`theme_change`]).
pub fn theme_undone() -> &'static str {
    "Theme change undone"
}

/// A style setting of a saved theme, as the bar's line names it: no name the user chose,
/// "Accent color (Dark) of a saved theme".
pub fn of_a_saved_theme(short: &str) -> String {
    format!("{short} of a saved theme")
}

/// What an undo of a setting tells, short: "Download limit undone"; `short` is [`setting_short`]'s,
/// or a style setting's name ("Accent color (Dark)").
pub fn setting_undone_short(short: &str) -> String {
    format!("{short} undone")
}

/// What the bar says of a change of a setting the service failed to make; the reason is the list's.
pub fn setting_not_changed() -> &'static str {
    "Couldn't change the setting"
}

/// What the bar says when the file picker failed; the reason is the list's.
pub fn cant_ask_for_file() -> &'static str {
    "Can't open the file dialog"
}

/// What the bar says when `gui.json` couldn't be read; the reason is the list's.
pub fn cant_read_gui_json() -> &'static str {
    "Can't read the window settings"
}

/// What the list behind [`cant_read_gui_json`] says: the file, why it couldn't be read, and what
/// Phantom did about it.
pub fn gui_json_listing(file: &std::path::Path, reason: &str) -> Listing {
    Listing { groups: vec![vec![Line::Path(file.display().to_string()), Line::Muted(sentence(reason).into())]] }
        .then(vec![Line::Muted("The window settings are back to their defaults".into())])
}

/// What the bar says when the service kept the torrents' database aside, unreadable; the list has
/// where ([`records_set_aside_why`]).
pub fn records_set_aside() -> &'static str {
    "Couldn't read the torrent list"
}

/// What the list behind [`records_set_aside`] says: that Phantom started without torrents, and
/// where the damaged database was saved.
pub fn records_set_aside_why(kept: &std::path::Path) -> String {
    format!("Phantom started with an empty list. The damaged file was saved as {}", kept.display())
}

/// What the bar says when the service couldn't read a torrent's saved record; the list has which
/// ([`records_unreadable_listing`]).
pub fn records_unreadable() -> &'static str {
    "Couldn't read a torrent"
}

/// What the list behind [`records_unreadable`] says: the torrent by its name, "a torrent" when its
/// name can't be read either, that it's no longer in the list, and that its files weren't touched.
pub fn records_unreadable_listing(name: Option<&str>) -> Listing {
    Listing { groups: vec![vec![Line::Muted(records_unreadable_why(name).into())]] }
}

/// [`records_unreadable_listing`]'s words.
pub fn records_unreadable_why(name: Option<&str>) -> String {
    let which = name.map_or_else(|| "a torrent".to_owned(), |name| format!("\"{name}\""));
    format!("Couldn't read {which}, so it's no longer in the list. Its files weren't touched.")
}

/// What the list behind [`records_set_aside`] says as data: that Phantom started with an empty list,
/// and where the damaged database was saved, on a line of its own.
pub fn records_set_aside_listing(kept: &std::path::Path) -> Listing {
    Listing {
        groups: vec![vec![
            Line::Muted("Phantom started with an empty list".into()),
            Line::Muted("The damaged file was saved as:".into()),
            Line::Path(kept.display().to_string()),
        ]],
    }
}

/// What reading a settings file did when some values were invalid: "2 settings were reset to their
/// defaults: UPnP, Listening port". `None` when none were.
pub fn settings_reset(names: &[String]) -> Option<String> {
    let labels = names.iter().map(|name| setting_label(name)).collect::<Vec<_>>().join(", ");
    match names.len() {
        0 => None,
        1 => Some(format!("1 setting was reset to its default: {labels}")),
        count => Some(format!("{count} settings were reset to their defaults: {labels}")),
    }
}

/// What a settings-reset notice calls a style setting reset in one Appearance's look, by its
/// label ("Tone in Light"), or, without one, that look's style ("Style in Dark").
pub fn style_reset(setting: Option<&str>, appearance: &str) -> String {
    format!("{} in {appearance}", setting.unwrap_or("Style"))
}

/// What a settings-reset notice calls something reset in the saved theme `theme`: `what`
/// of it ("Tone in Dark of Calm"), or, without, the theme, dropped ("Theme Calm").
pub fn saved_reset(theme: &str, what: Option<&str>) -> String {
    match what {
        Some(what) => format!("{what} of {theme}"),
        None => format!("Theme {theme}"),
    }
}

/// [`saved_reset`] for the status bar's line, which holds no name the user chose: "Tone in Dark of a
/// saved theme", "A saved theme".
pub fn saved_reset_line(what: Option<&str>) -> String {
    match what {
        Some(what) => format!("{what} of a saved theme"),
        None => "A saved theme".into(),
    }
}

/// A change of the saved themes, or an Apply of one, as Edit ▸ Undo and its undo name it:
/// "Apply Evening", "Apply Evening's Dark", "Save Evening", "Replace Evening", "Delete Evening".
pub fn theme_change(verb: &str, theme: &str, half: Option<&str>) -> String {
    match half {
        Some(half) => format!("{verb} {theme}'s {half}"),
        None => format!("{verb} {theme}"),
    }
}

/// What the bar says when the palette applied a saved theme (or a half of one): its name is
/// the person's, so it's the list's.
pub fn theme_applied() -> &'static str {
    "Theme applied"
}

/// A setting `short` of the saved theme `theme`, as an undo of it names it: "Accent color
/// (Dark) of Evening".
pub fn of_theme(short: &str, theme: &str) -> String {
    format!("{short} of {theme}")
}

/// What a chip of a saved theme's half says it does: "Apply Evening's Light to the current theme".
pub fn apply_half(theme: &str, half: &str) -> String {
    format!("Apply {theme}'s {half} to the current theme")
}

/// Why a chip of a saved theme's half that's in use does nothing: "Evening's Light is the
/// current theme's Light already".
pub fn half_in_use(theme: &str, half: &str) -> String {
    format!("{theme}'s {half} is the current theme's {half} already")
}

/// What the ◐ chip of a saved theme says it does: "Apply Evening (Light and Dark) to the
/// current theme".
pub fn apply_both(theme: &str) -> String {
    format!("Apply {theme} (Light and Dark) to the current theme")
}

/// What a saved theme's Delete says once it's pressed, to ask for the second press.
pub const DELETE_ASKS: &str = "Sure?";

/// What that Delete tells a screen reader meanwhile: "Press again to delete Evening".
pub fn delete_again(theme: &str) -> String {
    format!("Press again to delete {theme}")
}

/// Why the ◐ chip of a saved theme that's in use does nothing: "Evening is the current theme
/// already".
pub fn both_in_use(theme: &str) -> String {
    format!("{theme} is the current theme already")
}

/// What a chip of the current theme's half says it does: "Edit the current theme's Light".
pub fn edit_active_half(half: &str) -> String {
    format!("Edit the current theme's {half}")
}

/// What an App icon's ☀, ☾ or ◐ chip does: "Use Dark Hour in Dark".
pub fn use_icon(name: &str, halves: &str) -> String {
    format!("Use {name} in {halves}")
}

/// What the ◐ chip of an icon of a designed pair does: uses the pair, the light one first.
pub fn use_icon_pair(light: &str, dark: &str) -> String {
    format!("Use the pair: ☀ {light} · ☾ {dark}")
}

/// What Follow style's ◐ chip does.
pub fn follow_theme_help() -> &'static str {
    "Follow theme in Light and Dark"
}

/// Why a theme can't be saved under what's typed: there's no name.
pub fn theme_name_blank() -> &'static str {
    "A theme needs a name"
}

/// What Save as… asks for a name a saved theme has: "Replace Evening?".
pub fn replace_theme(name: &str) -> String {
    format!("Replace {name}?")
}

/// What a settings-reset notice's list says: the settings reset, under a muted "Reset to the
/// default:", then where the file as it was is kept.
pub fn settings_reset_listing(names: &[String], copy: &str) -> Listing {
    let mut group = vec![Line::Muted("Reset to the default:".into())];
    group.extend(names.iter().map(|n| Line::Name(n.into())));
    Listing { groups: vec![group] }.then(vec![Line::Muted(format!("Kept as {copy}").into())])
}

/// The status bar's line of a settings-reset notice: the settings are named in its list (#87).
pub fn settings_reset_line() -> &'static str {
    "Invalid settings were reset"
}

/// Why typed text can't be a setting's value.
pub fn value_problem(problem: ValueProblem) -> &'static str {
    match problem {
        ValueProblem::NotAPort => "A port is a whole number, like 51413",
        ValueProblem::PortOutOfRange => "A port is a number from 1 to 65535",
        ValueProblem::NotOnOrOff => "Either on or off",
        ValueProblem::NotASpeed => "A speed is a number and a unit, like 500 KiB/s or 2 MiB/s",
        ValueProblem::Limit(LimitProblem::TooLow) => "The lowest limit is 16 KiB/s",
        ValueProblem::Limit(LimitProblem::TooHigh) => "The highest limit is just under 4 GiB/s",
        ValueProblem::NotARatio => "A ratio is a number, like 2 or 1.5",
        ValueProblem::Ratio(LimitProblem::TooLow) => "The lowest ratio is 0.01",
        ValueProblem::Ratio(LimitProblem::TooHigh) => "The highest ratio is 1000",
        ValueProblem::NotATime => "A time is a number of hours, or with a unit, like 24, 90 min or 2 d",
        ValueProblem::Time(LimitProblem::TooLow) => "The shortest time is a minute",
        ValueProblem::Time(LimitProblem::TooHigh) => "The longest time is ten years",
    }
}

/// Where the listening port came from, after the port: "picked automatically", "set by you", or
/// that a pinned one is taken: "set by you, but another app has it: listening on 51234 for now".
pub fn listen_port(port: ListenPort, listening_on: NonZeroU16) -> String {
    match port {
        ListenPort::Picked(_) => "picked automatically".into(),
        ListenPort::Pinned(pinned) if pinned == listening_on => "set by you".into(),
        ListenPort::Pinned(_) => format!("set by you, but another app has it: listening on {listening_on} for now"),
    }
}

/// A pinned port that another app has, in a few words for a row's note, the whole sentence
/// ([`listen_port`]) on hover: "Port in use: listening on 51234". `None` while it isn't taken.
pub fn listen_port_in_use(port: ListenPort, listening_on: NonZeroU16) -> Option<String> {
    match port {
        ListenPort::Pinned(pinned) if pinned != listening_on => Some(format!("Port in use: listening on {listening_on}")),
        ListenPort::Pinned(_) | ListenPort::Picked(_) => None,
    }
}

/// A ratio, exactly, with one decimal at least: "2.0", "1.25".
pub fn ratio(ratio: Ratio) -> String {
    let h = ratio.hundredths();
    match h % 100 {
        0 => format!("{}.0", h / 100),
        c if c % 10 == 0 => format!("{}.{}", h / 100, c / 10),
        c => format!("{}.{c:02}", h / 100),
    }
}

/// A seeding time, exactly, in the largest unit that holds it whole: "24 h", "90 min".
pub fn seed_time(time: SeedTime) -> String {
    let m = time.minutes();
    if m.is_multiple_of(60) { format!("{} h", m / 60) } else { format!("{m} min") }
}

/// What the ratio limit does, under its field.
pub fn seed_ratio_rule() -> &'static str {
    "Stops a finished torrent at this ratio. Empty: never."
}

/// What the time limit does, under its field.
pub fn seed_time_rule() -> &'static str {
    "Stops a finished torrent after seeding this long. Empty: never."
}

/// A limit exactly, in the largest unit that holds it whole: "2 MiB/s", "500 KiB/s", "20000 B/s".
/// What a limit's field shows, and reads back.
pub fn speed_limit(limit: SpeedLimit) -> String {
    let bytes = u64::from(limit);
    let (size, unit) = [(1 << 30, "GiB"), (1 << 20, "MiB"), (1 << 10, "KiB"), (1, "B")]
        .into_iter()
        .find(|(size, _)| bytes % size == 0)
        .expect("1 divides every number");
    format!("{} {unit}/s", bytes / size)
}

/// What a speed limit does, under its field.
pub fn speed_limit_rule() -> &'static str {
    "For all torrents together. Empty: unlimited."
}

/// Settings' tabs: "General", "Network", "Appearance".
pub fn settings_tabs() -> [&'static str; 3] {
    ["General", "Network", "Appearance"]
}

/// The folder picker for the default destination.
pub fn default_folder_title() -> &'static str {
    "Choose the default download folder"
}

/// The file dialog of "+ Add image…".
pub fn add_icon_image_title() -> &'static str {
    "Add an image as an App icon"
}

/// The file dialog of "+ Add image…" couldn't be shown.
pub fn cant_ask_for_image(error: impl std::fmt::Display) -> String {
    format!("can't ask for a file: {error}")
}

/// Why a color field's text isn't a color.
pub fn not_a_color() -> &'static str {
    "A color is # and six hex digits, like #3366ff"
}

/// The App icon that follows the style: its tile's name.
pub fn follow_theme() -> &'static str {
    "Follow theme"
}

/// A pair of icons, each shortened: "Sun · Moon".
pub fn icon_pair(light: &str, dark: &str) -> String {
    format!("{light} · {dark}")
}

/// A style setting `label` set on one `half` only, as an undo tells it: "Tone (Light)".
pub fn style_named(label: &str, half: &str) -> String {
    format!("{label} ({half})")
}

/// The theme the person uses now, as the palette heads its settings.
pub fn current_theme() -> &'static str {
    "Current theme"
}

/// The theme's style, as an undo names its change: "Style".
pub fn style() -> &'static str {
    "Style"
}
