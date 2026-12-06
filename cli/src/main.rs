//! `phantom`: the command line client. Parses arguments, makes requests through `client` and
//! prints the answers.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use client::setting::{self, ValueProblem};
use client::{Client, Failure, display};
use proto::{
    AddSource, Clash, Details, Direction, FileName, Priority, Refusal, SeedingLimit, Setting, Settings, TorrentCommand, TorrentId,
    TorrentInfo, TorrentRefusal,
};

#[derive(Parser)]
#[command(name = "phantom", about = "Command-line client for the Phantom service")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List torrents
    #[command(alias = "ls")]
    List,
    /// Refresh the torrent list every second until Ctrl+C
    Watch,
    /// Add a magnet link, .torrent URL, or local .torrent file
    Add {
        source: String,
        #[arg(long)]
        paused: bool,
        /// The folder its files go into (a torrent of several files gets its own folder there);
        /// the default destination if left out
        #[arg(long, value_name = "FOLDER")]
        destination: Option<PathBuf>,
    },
    Pause {
        id: TorrentId,
    },
    /// Start a torrent; one that's missing files checks them first and downloads them again. One whose
    /// files don't match asks first: --replace says yes
    Resume {
        id: TorrentId,
        /// Replace the files that aren't the torrent's: yours go to the Trash, and it downloads its own
        #[arg(long)]
        replace: bool,
    },
    /// Check a torrent's files on disk, keeping what's valid and downloading the rest
    Check {
        id: TorrentId,
    },
    /// Stop a check that's running; the torrent is Unchecked until it's checked again
    CancelCheck {
        id: TorrentId,
    },
    /// Take Moves that wait their turn out of the queue: those torrents stay where they are
    CancelMove {
        #[arg(required = true)]
        ids: Vec<TorrentId>,
    },
    /// Take torrents off the list, keeping their files (a torrent fetching info stops); one undo
    /// step for all of them
    #[command(alias = "rm")]
    Remove {
        #[arg(required = true)]
        ids: Vec<TorrentId>,
    },
    /// Remove torrents and move their files to the Trash; one undo step for all of them
    Delete {
        #[arg(required = true)]
        ids: Vec<TorrentId>,
    },
    /// Move torrents' files into FOLDER, their destination from then on: renamed on the same drive,
    /// copied to another (then the originals go); each keeps what it had, without a full check.
    /// Several go one after another, in the order given, each in FOLDER as it would be on its own;
    /// one that can't doesn't hold up the rest. Answered once each is moved, or back where it was
    Move {
        #[arg(required = true, num_args = 1.., value_name = "ID")]
        ids: Vec<TorrentId>,
        folder: PathBuf,
        /// What to do with files of a torrent's already in FOLDER, for every torrent: use-existing
        /// keeps them (the torrent is checked there; its own copies go to the Trash), replace moves
        /// them to the Trash and puts the torrent's in their place. It applies to the files there
        /// as the command is given, and only those: one put there before that torrent's turn (by
        /// an earlier Move of the list, say) leaves it unmoved, and says so. Without it, a Move
        /// that meets one says which, and moves that torrent nothing
        #[arg(long, value_enum)]
        clash: Option<ClashArg>,
        /// The name the torrent takes in FOLDER, its folder's (a torrent of several files) or its
        /// file's, for one torrent: something at FOLDER/NAME as its turn comes refuses it
        #[arg(long)]
        name: Option<String>,
    },
    /// Give a torrent a new name on disk, where it is: a torrent of one file its file's, a torrent
    /// of several its folder's (the files in it keep theirs); it keeps what it had. A folder at the
    /// new name is merged into, and the torrent's own files there are used as they are; anything
    /// else at its files' paths there refuses it, as a Move's clash does, unless --clash says what to
    /// do with it. `phantom undo` renames it back
    Rename {
        id: TorrentId,
        name: String,
        /// What to do with files at the torrent's paths under the new name, as move's --clash: they
        /// are asked for first, and the answer holds for those only
        #[arg(long, value_enum)]
        clash: Option<ClashArg>,
    },
    /// Undo the last Remove, Delete, Move to Trash or Rename (up to 20): the torrents come back as
    /// they were, Delete's files out of the Trash, where they were, and a Rename's old name
    Undo,
    /// List a torrent's files with their progress, size and priority
    Files {
        id: TorrentId,
    },
    /// Print a torrent's magnet link: its info hash, name and trackers
    Magnet {
        id: TorrentId,
    },
    /// Set the priority of a torrent's files, by the indices `files` lists (Off isn't downloaded)
    Priority {
        id: TorrentId,
        priority: PriorityArg,
        #[arg(required = true)]
        files: Vec<usize>,
    },
    /// Show the settings, or change one, or undo the last change
    Settings {
        #[command(subcommand)]
        change: Option<SettingsChange>,
    },
    /// Keep the service running until Ctrl+C
    Keepalive,
    /// Stop the service, even if other clients are connected
    Stop,
}

#[derive(Subcommand)]
enum SettingsChange {
    /// default-destination FOLDER, listening-port PORT (1-65535, kept even when another app takes
    /// it), upnp on|off, keep-awake on|off (the Mac doesn't sleep while a torrent downloads, fetches info or checks), or
    /// download-limit and upload-limit SPEED (for all torrents together: 500K, 2MiB, 1.5 MB/s; a
    /// number alone is KiB/s; from 16 KiB/s), seed-ratio RATIO (2, 1.5) or seed-time TIME (hours,
    /// or 90min, 2d): a finished torrent stops seeding at whichever comes first. A new port or UPnP
    /// restarts the torrents, which come back as they were; a limit applies at once
    Set { name: SettingName, value: String },
    /// Back to the default: no default destination (every add needs --destination), a port the
    /// service picks (keeping the current one until another app takes it), UPnP on, keep-awake off,
    /// no speed limits, seeding never stops by itself
    Unset { name: SettingName },
    /// Undo the last change to a setting (up to 20, made by any client since the service started):
    /// it goes back to what it was
    Undo,
}

#[derive(Clone, Copy, ValueEnum)]
enum SettingName {
    DefaultDestination,
    ListeningPort,
    Upnp,
    KeepAwake,
    DownloadLimit,
    UploadLimit,
    SeedRatio,
    SeedTime,
}

#[derive(Clone, Copy, ValueEnum)]
enum ClashArg {
    UseExisting,
    Replace,
}

impl ClashArg {
    fn choice(self) -> Clash {
        match self {
            ClashArg::UseExisting => Clash::UseExisting,
            ClashArg::Replace => Clash::Replace,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum PriorityArg {
    Normal,
    Off,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if let Command::Stop = cli.command {
        match Client::connect() {
            Ok(mut client) => client.shutdown()?,
            Err(_) => println!("service is not running"),
        }
        return Ok(());
    }

    let mut client = Client::connect_or_spawn(&client::sibling_service_exe()?)?;
    match cli.command {
        // The first snapshot, then the connection closes.
        Command::List => print_listing(&client.subscribe(Vec::new())?.receive()?.torrents),
        Command::Watch => {
            let mut snapshots = client.subscribe(Vec::new())?;
            loop {
                let snapshot = snapshots.receive()?;
                // Clear screen and move the cursor home.
                print!("\x1b[2J\x1b[H");
                print_listing(&snapshot.torrents);
            }
        }
        Command::Add { source, paused, destination } => {
            let destination = destination.as_deref().map(client::absolute).transpose()?;
            // A file on disk, or else a link, checked here as the GUI's field does.
            let is_file = Path::new(&source).is_file();
            let source_arg = &source;
            let source = if is_file {
                AddSource::TorrentFile(std::fs::read(source_arg).with_context(|| format!("reading {source_arg}"))?)
            } else {
                client::add_source(source_arg).map_err(|problem| anyhow::anyhow!("{}", display::not_added(source_arg, problem)))?
            };
            let added = client.add(source, paused, destination).map_err(|failure| match failure {
                // Whatever the name looks like, the file came first: say so.
                Failure::Error(error) if is_file => error.context(format!("{source_arg} is a file here, read as a .torrent file")),
                Failure::Failed(error) if is_file => {
                    anyhow::anyhow!(display::service_error(&error)).context(format!("{source_arg} is a file here, read as a .torrent file"))
                }
                failure => with_fix(failure),
            })?;
            // The id is the CLI's own: what the other commands take.
            println!("{} (id {})", display::added(&added), added.id);
        }
        Command::Pause { id } => client.command(id, TorrentCommand::Pause)?,
        Command::Resume { id, replace } => client.command(id, resume(replace)).map_err(resume_fix)?,
        Command::Check { id } => client.command(id, TorrentCommand::Check)?,
        Command::CancelCheck { id } => client.command(id, TorrentCommand::CancelCheck)?,
        Command::Remove { ids } => commands(&mut client, &ids, TorrentCommand::Remove)?,
        Command::Delete { ids } => commands(&mut client, &ids, TorrentCommand::Delete)?,
        Command::CancelMove { ids } => commands(&mut client, &ids, TorrentCommand::CancelMove)?,
        Command::Move { ids, folder, clash, name } => {
            let name = new_name(&ids, name)?;
            let to = client::absolute(&folder)?;
            moves(&mut client, &ids, to, clash.map(ClashArg::choice), name)?;
        }
        Command::Rename { id, name, clash } => renames(&mut client, id, rename(name)?, clash.map(ClashArg::choice))?,
        // Of a selection, each torrent that didn't come back says why, and then how many: a partial
        // failure, as a Remove's is.
        Command::Undo => {
            let undone = client.undo()?;
            println!("{}", display::undone(&undone.undo));
            for item in &undone.stayed {
                eprintln!("{}", display::undo::stayed(item));
            }
            for not in &undone.refused {
                match display::not_back(not) {
                    (short, why) if why.is_empty() => eprintln!("{short}"),
                    (short, why) => eprintln!("{short}: {why}"),
                }
            }
            if !undone.refused.is_empty() {
                let total = undone.undo.torrents.len() + undone.refused.len();
                anyhow::bail!("{}", display::partly_undone(undone.refused.len(), total));
            }
        }
        Command::Magnet { id } => println!("{}", magnet_of(&client.snapshot(Vec::new())?, id)?),
        Command::Files { id } => print_files(&client.details(id)?),
        Command::Priority { id, priority, files } => {
            let priority = match priority {
                PriorityArg::Normal => Priority::Normal,
                PriorityArg::Off => Priority::Off,
            };
            client.command(id, TorrentCommand::SetPriority { files, priority })?;
        }
        Command::Settings { change: None } => print_settings(&client.settings()?),
        Command::Settings { change: Some(SettingsChange::Undo) } => {
            println!("{}", undone_line(&client.undo_setting()?));
        }
        Command::Settings { change: Some(change) } => {
            let problem = |p| anyhow::anyhow!("{}", display::value_problem(p));
            let setting = match change {
                SettingsChange::Set { name: SettingName::DefaultDestination, value } => {
                    Setting::DefaultDestination(Some(client::absolute(Path::new(&value))?))
                }
                SettingsChange::Set { name: SettingName::ListeningPort, value } => {
                    Setting::ListenPort(Some(setting::port(&value).map_err(problem)?))
                }
                SettingsChange::Set { name: SettingName::Upnp, value } => Setting::Upnp(Some(on_off(&value).map_err(problem)?)),
                SettingsChange::Unset { name: SettingName::DefaultDestination } => Setting::DefaultDestination(None),
                SettingsChange::Unset { name: SettingName::ListeningPort } => Setting::ListenPort(None),
                SettingsChange::Set { name: SettingName::KeepAwake, value } => Setting::KeepAwake(Some(on_off(&value).map_err(problem)?)),
                SettingsChange::Unset { name: SettingName::Upnp } => Setting::Upnp(None),
                SettingsChange::Unset { name: SettingName::KeepAwake } => Setting::KeepAwake(None),
                SettingsChange::Set { name: SettingName::DownloadLimit, value } => limit(Direction::Download, Some(&value))?,
                SettingsChange::Set { name: SettingName::UploadLimit, value } => limit(Direction::Upload, Some(&value))?,
                SettingsChange::Unset { name: SettingName::DownloadLimit } => limit(Direction::Download, None)?,
                SettingsChange::Unset { name: SettingName::UploadLimit } => limit(Direction::Upload, None)?,
                SettingsChange::Set { name: SettingName::SeedRatio, value } => {
                    let ratio = setting::ratio(&value).map_err(problem)?;
                    Setting::StopSeeding { at: SeedingLimit::Ratio, value: Some(ratio.hundredths()) }
                }
                SettingsChange::Set { name: SettingName::SeedTime, value } => {
                    let time = setting::seed_time(&value).map_err(problem)?;
                    Setting::StopSeeding { at: SeedingLimit::Time, value: Some(time.minutes()) }
                }
                SettingsChange::Unset { name: SettingName::SeedRatio } => Setting::StopSeeding { at: SeedingLimit::Ratio, value: None },
                SettingsChange::Unset { name: SettingName::SeedTime } => Setting::StopSeeding { at: SeedingLimit::Time, value: None },
                SettingsChange::Undo => unreachable!("undone above"),
            };
            print_settings(&client.set_setting(setting)?);
        }
        Command::Keepalive => {
            println!("keeping service {} alive, Ctrl+C to release", client.service_version);
            client.wait_closed()?;
            println!("service stopped");
        }
        Command::Stop => unreachable!(),
    }
    Ok(())
}

/// `command` for each of `ids` (each once), in one request (a Remove or a Delete of several is one
/// undo step): one that failed fails as itself; of several, each says why, and then how many failed.
fn commands(client: &mut Client, ids: &[TorrentId], command: TorrentCommand) -> Result<()> {
    let action = command.action();
    let mut seen = std::collections::BTreeSet::new();
    let ids: Vec<TorrentId> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let mut failed = client.commands(&ids, command)?;
    match failed.len() {
        0 => Ok(()),
        1 if ids.len() == 1 => Err(failed.remove(0).1.into()),
        n => {
            for (_, failure) in &failed {
                eprintln!("{failure}");
            }
            anyhow::bail!("{}", display::commands_failed(action, n, ids.len()))
        }
    }
}

/// The name `--name` gives the one torrent of `ids` in its new folder, or why it can't.
fn new_name(ids: &[TorrentId], name: Option<String>) -> Result<Option<FileName>> {
    let Some(name) = name else { return Ok(None) };
    if ids.len() != 1 {
        anyhow::bail!("--name gives one torrent a new name: pass one ID");
    }
    let name = FileName::new(name).map_err(|p| anyhow::anyhow!("{}", display::name_problem(p)))?;
    Ok(Some(name))
}

/// A Rename to `name`, or why it isn't a name a file can have.
fn rename(name: String) -> Result<TorrentCommand> {
    let name = proto::FileName::new(name).map_err(|p| anyhow::anyhow!("{}", display::name_problem(p)))?;
    Ok(TorrentCommand::Rename { name, clash: None })
}

/// `rename` of torrent `id`, a Rename: with `choice`, a clash it's refused with is answered for
/// what was found then, and only that (#270), and it's sent again; without, the refusal says how.
fn renames(client: &mut Client, id: TorrentId, rename: TorrentCommand, choice: Option<Clash>) -> Result<()> {
    let refused = match client.command(id, rename.clone()) {
        Ok(()) => return Ok(()),
        Err(refused) => refused,
    };
    let (TorrentCommand::Rename { name, .. }, Failure::Refused(Refusal::Torrent { why: TorrentRefusal::Clash { files }, .. })) =
        (rename, &refused)
    else {
        return Err(refused.into());
    };
    let Some(choice) = choice else {
        anyhow::bail!("{refused}: pass --clash use-existing to keep them, or --clash replace to put its own over them")
    };
    let clash = Some(proto::Answered { choice, found: files.clone() });
    Ok(client.command(id, TorrentCommand::Rename { name, clash })?)
}

/// A Move for each of `ids` (each once, in the order given) into `to`: as [`commands`] tells, but
/// a clash says how to answer it. `choice` answers what each finds there now, and only that (#270):
/// asked first, as a dialog asks.
fn moves(client: &mut Client, ids: &[TorrentId], to: proto::AbsolutePath, choice: Option<Clash>, name: Option<FileName>) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    let ids: Vec<TorrentId> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let said = |failure: &Failure| match failure {
        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::Clash { .. }, .. }) => {
            format!("{failure}: pass --clash use-existing to keep them, or --clash replace to put its own over them")
        }
        failure => failure.to_string(),
    };
    let found = match choice {
        Some(_) => client.clashes(&ids, to.clone())?,
        None => Vec::new(),
    };
    let answered = |id: TorrentId| {
        let found = found.iter().find(|c| c.id == id)?;
        Some(proto::Answered { choice: choice?, found: found.files.clone() })
    };
    let moves = ids.iter().map(|&id| proto::MoveOf { id, clash: answered(id), name: name.clone() }).collect();
    let mut failed = client.moves(to, moves)?;
    match failed.len() {
        0 => Ok(()),
        1 if ids.len() == 1 => anyhow::bail!("{}", said(&failed.remove(0).1)),
        n => {
            for (_, failure) in &failed {
                eprintln!("{}", said(failure));
            }
            anyhow::bail!("{}", display::commands_failed(proto::Action::Move, n, ids.len()))
        }
    }
}

/// Resume, or Replace where `replace` answers its question (rule 4) yes.
fn resume(replace: bool) -> TorrentCommand {
    if replace { TorrentCommand::Replace } else { TorrentCommand::Resume }
}

/// A Resume that asked first says how to answer.
fn resume_fix(failure: Failure) -> anyhow::Error {
    match failure {
        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::AsksFirst, .. }) => {
            anyhow::anyhow!("{failure}: pass --replace to say yes")
        }
        failure => failure.into(),
    }
}

/// The CLI's own fix for a refusal, after the shared words.
fn with_fix(failure: Failure) -> anyhow::Error {
    match failure {
        Failure::Refused(Refusal::NoDestination) => {
            anyhow::anyhow!("{failure}: pass --destination or set one with `phantom settings set default-destination <dir>`")
        }
        failure => failure.into(),
    }
}

/// A limit as typed (`None`: unlimited), or why the text isn't one.
fn limit(direction: Direction, text: Option<&str>) -> Result<Setting> {
    let limit = text.map(setting::speed).transpose().map_err(|p| anyhow::anyhow!("{}", display::value_problem(p)))?;
    Ok(Setting::SpeedLimit { direction, bytes_per_sec: limit.map(u64::from) })
}

/// The default destination's lines: where, and under it why it can't be reached, if it can't.
fn destination_lines(settings: &Settings) -> Vec<String> {
    let destination = match &settings.default_destination {
        Some(folder) => folder.display().to_string(),
        None => "none (every add needs --destination)".into(),
    };
    let mut lines = vec![format!("default-destination  {destination}")];
    lines.extend(
        settings.default_destination_unavailable.iter().map(|reason| format!("                     {}", display::unavailable(reason))),
    );
    lines
}

/// What `phantom settings undo` prints: the setting it took back and what it went back to.
fn undone_line(undone: &proto::SettingUndone) -> String {
    display::setting_undone(undone.change.name, &undone.settings)
}

fn print_settings(settings: &Settings) {
    for line in destination_lines(settings) {
        println!("{line}");
    }
    let port = settings.listen_port.port();
    println!("listening-port       {port} ({})", display::listen_port(settings.listen_port, settings.listening_on));
    println!("upnp                 {}", if settings.upnp { "on" } else { "off" });
    println!("keep-awake           {}", if settings.keep_awake { "on" } else { "off" });
    for (name, direction) in [("download-limit", Direction::Download), ("upload-limit", Direction::Upload)] {
        let limit = settings.speed_limits.get(direction).map_or("unlimited".into(), display::speed_limit);
        println!("{name:<21}{limit}");
    }
    println!("seed-ratio           {}", settings.seeding.ratio.map_or("never".into(), display::ratio));
    println!("seed-time            {}", settings.seeding.time.map_or("never".into(), display::seed_time));
    if let Some(notice) = display::settings_reset(&settings.reset) {
        let kept = proto::files::invalid_copy(Path::new("settings.json"));
        eprintln!("note: {notice} (the file is kept as {})", kept.display());
    }
    if let Some(kept) = &settings.records_set_aside {
        eprintln!("warning: {}", display::records_set_aside_why(kept));
    }
}

fn print_listing(torrents: &[TorrentInfo]) {
    if torrents.is_empty() {
        println!("no torrents");
        return;
    }
    // As wide as the longest status listed.
    let status = torrents.iter().map(|t| display::status(&t.status).len()).max().unwrap_or(0).max(13);
    println!(
        "{:>3}  {:<status$} {:>6}  {:>10}  {:>10}  {:>10}  {:>5}  {:>8}  NAME",
        "ID", "STATUS", "DONE", "SIZE", "DOWN", "UP", "PEERS", "ETA"
    );
    for t in torrents {
        // Unknown until the torrent's info arrives; no number while it's halted.
        let (done, size) = match &t.content {
            Some(c) => (percent(c.progress()), display::bytes(c.size_bytes)),
            None => ("-".into(), "-".into()),
        };
        println!(
            "{:>3}  {:<status$} {:>6}  {:>10}  {:>8}/s  {:>8}/s  {:>5}  {:>8}  {}",
            t.id,
            display::status(&t.status).to_lowercase(),
            done,
            size,
            display::bytes(t.download_bytes_per_sec),
            display::bytes(t.upload_bytes_per_sec),
            t.live_peers,
            t.eta().map(display::duration).unwrap_or_else(|| "-".into()),
            t.display_name(),
        );
        // Why, under the row: e.g. "Drive MyDisk isn't connected", or the error; or how far a move is.
        if let Some(reason) = display::status_reason(t.display_name(), &t.status).or_else(|| display::move_progress(&t.status)) {
            println!("     {reason}");
        }
    }
}

/// A fraction as a percentage, or "—" for a halted torrent's, which has no number.
fn percent(fraction: Option<f32>) -> String {
    fraction.map_or_else(|| "—".into(), |f| format!("{:.1}%", f * 100.0))
}

fn print_files(details: &Details) {
    for line in file_lines(details) {
        println!("{line}");
    }
}

/// `phantom files`' lines: the torrent's place, a header, and a row per file, with why a file is held
/// back by a piece it shares after its path.
fn file_lines(details: &Details) -> Vec<String> {
    let mut lines =
        vec![details.location.display().to_string(), format!("{:>5}  {:>7}  {:>10}  {:<8}  PATH", "INDEX", "DONE", "SIZE", "PRIORITY")];
    lines.extend(details.files.iter().map(|f| {
        let done = if f.missing { "missing".into() } else { percent(f.progress()) };
        let note = display::app::shares_piece_note(f, &details.files).map(|n| format!("  ({n})")).unwrap_or_default();
        format!(
            "{:>5}  {:>7}  {:>10}  {:<8}  {}{note}",
            f.index,
            done,
            display::bytes(f.size_bytes),
            display::priority(f.priority).to_lowercase(),
            f.path.display(),
        )
    }));
    lines
}

#[cfg(test)]
mod settings_tests {
    use proto::{AbsolutePath, ListenPort, Settings, Unavailable};

    use super::destination_lines;

    fn settings(folder: Option<&str>, unavailable: Option<Unavailable>) -> Settings {
        let port = std::num::NonZeroU16::new(51413).unwrap();
        Settings {
            default_destination: folder.map(|f| AbsolutePath::new(f).unwrap()),
            default_destination_unavailable: unavailable,
            listen_port: ListenPort::Picked(port),
            listening_on: port,
            upnp: true,
            keep_awake: false,
            speed_limits: Default::default(),
            seeding: Default::default(),
            reset: Vec::new(),
            records_set_aside: None,
        }
    }

    /// `phantom settings undo` asks for the undo of the newest settings change, and says what it
    /// went back to. The service's own test (`settings_undo.rs`) undoes through the same request.
    #[test]
    fn settings_undo_takes_back_the_last_change_and_says_what_it_went_back_to() {
        use clap::Parser;

        use super::{Cli, Command, SettingsChange, undone_line};
        let cli = Cli::try_parse_from(["phantom", "settings", "undo"]).unwrap();
        assert!(matches!(cli.command, Command::Settings { change: Some(SettingsChange::Undo) }));
        let undone = |name, settings| proto::SettingUndone { change: proto::SettingChange { seq: 1, name, by: None }, settings };
        let port = undone(proto::SettingName::ListenPort, settings(None, None));
        assert_eq!(undone_line(&port), "Port is back to automatic (now 51413)", "a port the service picked");
        let pinned = Settings { listen_port: ListenPort::Pinned(std::num::NonZeroU16::new(6881).unwrap()), ..settings(None, None) };
        assert_eq!(undone_line(&undone(proto::SettingName::ListenPort, pinned)), "Port is back to 6881");
        let folder = undone(proto::SettingName::DefaultDestination, settings(Some("/srv/t"), None));
        assert_eq!(undone_line(&folder), "Default folder is back to /srv/t");
        assert_eq!(undone_line(&undone(proto::SettingName::Upnp, settings(None, None))), "UPnP is back to on");
    }

    /// `phantom rename ID NAME` sends a Rename to NAME, said as typed; a name a file can't have is
    /// refused before anything is sent, saying why.
    #[test]
    fn rename_sends_the_name_or_says_why_it_isnt_one() {
        use clap::Parser;

        use super::{Cli, Command, rename};
        let cli = Cli::try_parse_from(["phantom", "rename", "3", "Album (2024)"]).unwrap();
        let Command::Rename { id, name, .. } = cli.command else { panic!("a rename") };
        assert_eq!(id, 3);
        assert_eq!(
            rename(name).unwrap(),
            proto::TorrentCommand::Rename { name: proto::FileName::new("Album (2024)").unwrap(), clash: None }
        );
        assert_eq!(rename("a/b".into()).unwrap_err().to_string(), "A name can't contain “/”");
        assert_eq!(rename("".into()).unwrap_err().to_string(), "A name can't be empty");
    }

    /// `phantom resume ID` sends Resume; `--replace` sends Replace, which answers the question a Resume
    /// at Files don't match is refused with, in its words.
    #[test]
    fn resume_asks_first_and_replace_answers_yes() {
        use clap::Parser;

        use client::Failure;
        use proto::{Refusal, TorrentRefusal};

        use super::{Cli, Command, resume, resume_fix};
        let parse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Command::Resume { id, replace } => (id, replace),
            _ => panic!("a resume"),
        };
        assert_eq!(parse(&["phantom", "resume", "3"]), (3, false));
        assert_eq!(parse(&["phantom", "resume", "--replace", "3"]), (3, true));
        assert_eq!(resume(false), proto::TorrentCommand::Resume);
        assert_eq!(resume(true), proto::TorrentCommand::Replace);
        let asked = Failure::Refused(Refusal::Torrent { id: 3, why: TorrentRefusal::AsksFirst });
        let said = resume_fix(asked).to_string();
        assert!(said.contains("Replace your files with the torrent's? Yours go to the Trash."), "{said}");
        assert!(said.ends_with("pass --replace to say yes"), "{said}");
    }

    #[test]
    fn the_default_destination_says_why_it_cant_be_reached_as_the_rows_do() {
        let drive = Unavailable::DriveNotConnected { name: "MyDisk".into() };
        assert_eq!(
            destination_lines(&settings(Some("/Volumes/MyDisk/t"), Some(drive))),
            ["default-destination  /Volumes/MyDisk/t", "                     Drive MyDisk isn't connected"]
        );
        assert_eq!(destination_lines(&settings(Some("/srv/t"), None)), ["default-destination  /srv/t"]);
        assert_eq!(destination_lines(&settings(None, None)), ["default-destination  none (every add needs --destination)"]);
    }
}

#[cfg(test)]
mod move_tests {
    use clap::Parser;

    use super::{Cli, Command};

    /// `phantom move 3 1 2 ~/Films --clash replace`: the torrents in the order given, then the folder.
    #[test]
    fn move_takes_several_torrents_then_the_folder() {
        let cli = Cli::try_parse_from(["phantom", "move", "3", "1", "2", "/Films", "--clash", "replace"]).expect("parses");
        let Command::Move { ids, folder, clash, .. } = cli.command else { panic!("a Move") };
        assert_eq!((ids, folder.to_str(), clash.is_some()), (vec![3, 1, 2], Some("/Films"), true));
        let one = Cli::try_parse_from(["phantom", "move", "7", "/Films"]).expect("one torrent still parses");
        assert!(matches!(one.command, Command::Move { ids, .. } if ids == [7]));
        assert!(Cli::try_parse_from(["phantom", "move", "/Films"]).is_err(), "a folder alone moves nothing");
    }

    /// `phantom move 3 ~/Films --name "Album (2)"`: one torrent, under a name a file can have (#270),
    /// refused before anything is sent otherwise, saying why.
    #[test]
    fn move_under_a_new_name_takes_one_torrent_and_a_name_a_file_can_have() {
        let cli = Cli::try_parse_from(["phantom", "move", "3", "/Films", "--name", "Album (2)"]).expect("parses");
        let Command::Move { ids, name, .. } = cli.command else { panic!("a Move") };
        assert_eq!(super::new_name(&ids, name).unwrap(), Some(proto::FileName::new("Album (2)").unwrap()));
        assert_eq!(super::new_name(&[3], None).unwrap(), None);
        assert_eq!(super::new_name(&[3], Some("a/b".into())).unwrap_err().to_string(), "A name can't contain “/”");
        assert_eq!(
            super::new_name(&[3, 1], Some("Album".into())).unwrap_err().to_string(),
            "--name gives one torrent a new name: pass one ID"
        );
    }
}

/// `phantom magnet ID`: the link of any torrent in the list, one whose fetch failed included (its
/// magnet still works); refused only when it isn't there.
fn magnet_of(snapshot: &proto::Snapshot, id: TorrentId) -> Result<String, Failure> {
    let torrent = snapshot.torrent(id).ok_or(Failure::Refused(Refusal::Torrent { id, why: TorrentRefusal::NotInList }))?;
    Ok(client::magnet_link(torrent))
}

#[cfg(test)]
mod magnet_tests {
    use proto::{Actions, Refusal, Snapshot, Status, TorrentFailure, TorrentInfo, TorrentRefusal};

    use super::{Failure, magnet_of};

    #[test]
    fn a_torrent_whose_fetch_failed_still_gets_its_magnet_link() {
        let hash = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a".to_string();
        let failed = TorrentInfo {
            id: 3,
            info_hash: hash.clone(),
            name: None,
            status: Status::Error { failure: TorrentFailure::FetchFailed { detail: "no peers".into() } },
            content: None,
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions: Actions::default(),
        };
        let snapshot = Snapshot { torrents: vec![failed], ..Snapshot::default() };
        assert_eq!(magnet_of(&snapshot, 3).unwrap(), format!("magnet:?xt=urn:btih:{hash}"));
        assert!(matches!(magnet_of(&snapshot, 4), Err(Failure::Refused(Refusal::Torrent { id: 4, why: TorrentRefusal::NotInList }))));
    }
}

/// A switch: `on` or `off`, in any case.
fn on_off(text: &str) -> Result<bool, ValueProblem> {
    match text.trim().to_ascii_lowercase().as_str() {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(ValueProblem::NotOnOrOff),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn on_and_off_in_any_case_and_nothing_else(text in "[a-zA-Z]{0,4}", before in "[ \t]{0,3}") {
            let expected = match text.to_ascii_lowercase().as_str() {
                "on" => Ok(true),
                "off" => Ok(false),
                _ => Err(ValueProblem::NotOnOrOff),
            };
            prop_assert_eq!(on_off(&format!("{before}{text}")), expected);
        }
    }
}

#[cfg(test)]
mod files_tests {
    use proto::{AbsolutePath, Details, File, Priority};

    use super::file_lines;

    /// Field notes' files in 16 KiB pieces: README.txt shares a piece with Chapter 1.txt, and
    /// notes/todo.txt one with notes/ideas.txt.
    fn files() -> Vec<File> {
        let f = |index, path: &str, kib: u64| File {
            index,
            path: path.into(),
            size_bytes: kib * 1024,
            progress_bytes: Some(kib * 1024),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
            shares_with: None,
        };
        vec![f(0, "README.txt", 9), f(1, "Chapter 1.txt", 41), f(2, "notes/ideas.txt", 117), f(3, "notes/todo.txt", 12)]
    }

    fn lines(files: Vec<File>) -> Vec<String> {
        file_lines(&Details { id: 7, files, location: AbsolutePath::new("/Users/me/Downloads/Field notes").unwrap() })
    }

    /// The note after a file held back by a piece it shares says why, as the Files pane's ⓘ does: the
    /// other file is gone (Off, its part of the piece to come into its stub), or it was changed. A
    /// stubbed Off file reads as any Off file: nothing at its path is the torrent's to show.
    #[test]
    fn a_file_held_back_by_a_shared_piece_says_by_which_file_and_why() {
        let mut trashed = files();
        trashed[3] = File { priority: Priority::Off, progress_bytes: Some(0), on_disk: false, ..trashed[3].clone() };
        trashed[2] = File { progress_bytes: Some(103 * 1024), shares_with: Some(3), ..trashed[2].clone() };
        assert_eq!(
            lines(trashed)[2..],
            [
                "    0   100.0%     9.0 KiB  normal    README.txt",
                "    1   100.0%    41.0 KiB  normal    Chapter 1.txt",
                "    2    88.0%   117.0 KiB  normal    notes/ideas.txt  (shares a piece with notes/todo.txt; waiting for that piece from a peer)",
                "    3     0.0%    12.0 KiB  off       notes/todo.txt",
            ]
        );
        let mut changed = files();
        changed[0].mismatched = true;
        changed[1] = File { progress_bytes: Some(32 * 1024), shares_with: Some(0), ..changed[1].clone() };
        assert_eq!(
            lines(changed)[3],
            "    1    78.0%    41.0 KiB  normal    Chapter 1.txt  (shares a piece with README.txt, which was changed)"
        );
    }
}
