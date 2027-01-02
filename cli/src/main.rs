//! `phantom`: the command line client. Parses arguments, makes requests through `client` and
//! prints the answers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use client::setting::{self, ValueProblem};
use client::{Client, Failure, display};
use proto::{
    AddSource, Clash, Details, Direction, FileName, FilePath, Priority, Reach, Refusal, Setting, Settings, StartReport, TorrentCommand,
    TorrentId, TorrentInfo, TorrentRefusal,
};

#[cfg(windows)]
mod platform;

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
        /// The folder its files go into (a torrent that is a folder gets its own there);
        /// the default destination if left out
        #[arg(long, value_name = "FOLDER")]
        destination: Option<PathBuf>,
    },
    Pause {
        id: TorrentId,
    },
    /// Start a torrent; one that's missing files checks them first and downloads them again. One whose
    /// files don't match asks first (--replace says yes), unless one changed since: then it's checked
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
    /// Stop a check that's running; the torrent goes back to the state it had before it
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
        /// them to the Trash and puts the torrent's in their place, rename leaves them and puts each of
        /// the torrent's beside its own under its name numbered (" (2)"). It applies to the files there
        /// as the command is given, and only those: one put there before that torrent's turn (by
        /// an earlier Move of the list, say) leaves it unmoved, and says so. Without it, a Move
        /// that meets one says which, and moves that torrent nothing
        #[arg(long, value_enum)]
        clash: Option<ClashArg>,
        /// The name the torrent takes in FOLDER, its folder's or, of a torrent that is a
        /// file, the file's, for one torrent: something at FOLDER/NAME as its turn comes refuses it
        #[arg(long)]
        name: Option<String>,
    },
    /// Give a torrent a new name on disk, where it is: a torrent that is a file the file's, one
    /// that is a folder the folder's (the files in it keep theirs); it keeps what it had. A folder at the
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
    /// Move files of a torrent into FOLDER inside the torrent's own folder ("" for its top), keeping
    /// their names: FILE is an index `files` lists. Each is renamed where it goes, never copied, and the
    /// torrent keeps what it had; one missing stays missing there, and a file of yours at its old path
    /// stays where it is. Anything else at a new path refuses it unless --clash says what to do with it.
    /// `phantom undo` moves them back
    MoveFiles {
        id: TorrentId,
        folder: String,
        #[arg(required = true, num_args = 1.., value_name = "FILE")]
        files: Vec<usize>,
        /// What to do with files at the new paths, as move's --clash: they are asked for first, and
        /// the answer holds for those only
        #[arg(long, value_enum)]
        clash: Option<ClashArg>,
    },
    /// Give a file of a torrent a new name where it is, in its folder: FILE is an index `files` lists.
    /// As move-files does, for one file. `phantom undo` renames it back
    RenameFile {
        id: TorrentId,
        file: usize,
        name: String,
        /// What to do with a file at the new name, as move's --clash
        #[arg(long, value_enum)]
        clash: Option<ClashArg>,
    },
    /// Undo the last Remove, Delete, Move to Trash, Rename, file move or priority change (up to 20): the
    /// torrents come back as they were, Delete's files out of the Trash, where they were, a Rename's old
    /// name, files moved in a torrent back where they were, and the priorities files had
    Undo,
    /// List a torrent's files with their progress, size and priority
    Files {
        id: TorrentId,
    },
    /// Print a torrent's magnet link: its info hash, name and trackers
    Magnet {
        id: TorrentId,
    },
    /// Set the priority of a torrent's files, by the indices `files` lists (High ones download
    /// first and Low ones last; Off isn't downloaded)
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
    /// The service Phantom runs in the background
    Service {
        #[command(subcommand)]
        ask: ServiceAsk,
    },
    /// Keep the service running until Ctrl+C
    Keepalive,
    /// Stop the service, even if other clients are connected
    Stop,
    /// For an installer: has the Phantom that runs from this folder quit, the app and then the service, and returns once
    /// its files can be replaced. Otherwise it says what still runs, and ends nothing by force
    #[cfg(windows)]
    #[command(hide = true)]
    Quit {
        /// How long to wait. A service that's stuck ends by itself 22 s after it last got on with its stop
        #[arg(long, value_name = "SECONDS", default_value_t = 60)]
        within: u64,
    },
}

#[derive(Subcommand)]
enum ServiceAsk {
    /// Whether it runs, the port it listens on, how many torrents it has, and whether peers on the
    /// internet can connect to it
    Status,
}

#[derive(Subcommand)]
enum SettingsChange {
    /// default-destination FOLDER, listening-port PORT (1-65535, kept even when another app takes
    /// it), upnp on|off, keep-awake on|off (the computer doesn't sleep while a torrent downloads, fetches info or checks), or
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
    Rename,
}

impl ClashArg {
    fn choice(self) -> Clash {
        match self {
            ClashArg::UseExisting => Clash::UseExisting,
            ClashArg::Replace => Clash::Replace,
            ClashArg::Rename => Clash::Rename,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum PriorityArg {
    High,
    Normal,
    Low,
    Off,
}

fn main() -> Result<()> {
    // After clap, which answers `--help` and refuses a bad command without a service; before any
    // connection, start, restart or replace of one (from Cargo's build folder, only on a data dir it was told: #1088).
    let cli = Cli::parse();
    proto::build_folder::require_data_dir();
    if let Some(why) = proto::platform::unfinished() {
        anyhow::bail!(why);
    }

    if let Command::Stop = cli.command {
        match Client::connect() {
            Ok(mut client) => client.shutdown()?,
            Err(e) if silent(&e) => return Err(way_out(e)),
            Err(_) => println!("service is not running"),
        }
        return Ok(());
    }

    #[cfg(windows)]
    if let Command::Quit { within } = cli.command {
        return platform::quit(std::time::Duration::from_secs(within));
    }

    // Only looks: it starts no service.
    if let Command::Service { ask: ServiceAsk::Status } = cli.command {
        match Client::open() {
            Ok(_) => {}
            Err(e) if silent(&e) => return Err(way_out(e)),
            Err(_) => {
                println!("service is not running");
                return Ok(());
            }
        }
        let mut client = Client::connect().map_err(way_out)?;
        let (reach, settings, torrents) = (client.reach()?, client.settings()?, client.list()?.len());
        for line in status_lines(&client.service_version, &reach, &settings, torrents) {
            println!("{line}");
        }
        return Ok(());
    }

    let mut client = Client::connect_or_spawn(&client::sibling_service_exe()?).map_err(|e| way_out(e.into()))?;
    match cli.command {
        // The first snapshot, then the connection closes.
        Command::List => {
            let snapshot = client.snapshot(Vec::new())?;
            print_listing(&snapshot.torrents);
            print_start_report(&snapshot.start);
        }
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
        Command::Rename { id, name, clash } => answered(&mut client, id, rename(name)?, clash.map(ClashArg::choice))?,
        Command::MoveFiles { id, folder, files, clash } => {
            let to = into_folder(&client.details(id)?, &folder, &files)?;
            answered(&mut client, id, TorrentCommand::PlaceFiles { to, clash: None }, clash.map(ClashArg::choice))?;
        }
        Command::RenameFile { id, file, name, clash } => {
            let to = renamed_file(&client.details(id)?, file, name)?;
            answered(&mut client, id, TorrentCommand::PlaceFiles { to, clash: None }, clash.map(ClashArg::choice))?;
        }
        // Of a selection, each torrent that didn't come back says why, and then how many: a partial
        // failure, as a Remove's is.
        Command::Undo => {
            let undone = client.undo()?;
            println!("{}", display::undone(&undone.undo, &undone.stayed));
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
                PriorityArg::High => Priority::High,
                PriorityArg::Normal => Priority::Normal,
                PriorityArg::Low => Priority::Low,
                PriorityArg::Off => Priority::Off,
            };
            client.command(id, TorrentCommand::SetPriority { files, priority })?;
        }
        Command::Settings { change: None } => {
            let settings = client.settings()?;
            print_settings(&settings);
            print_start_report(&client.snapshot(Vec::new())?.start);
        }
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
                    Setting::SeedRatio(Some(setting::ratio(&value).map_err(problem)?))
                }
                SettingsChange::Set { name: SettingName::SeedTime, value } => {
                    Setting::SeedTime(Some(setting::seed_time(&value).map_err(problem)?))
                }
                SettingsChange::Unset { name: SettingName::SeedRatio } => Setting::SeedRatio(None),
                SettingsChange::Unset { name: SettingName::SeedTime } => Setting::SeedTime(None),
                SettingsChange::Undo => unreachable!("undone above"),
            };
            let settings = client.set_setting(setting)?;
            print_settings(&settings);
            print_start_report(&client.snapshot(Vec::new())?.start);
        }
        Command::Keepalive => {
            println!("keeping service {} alive, Ctrl+C to release", client.service_version);
            client.wait_closed()?;
            println!("service stopped");
        }
        Command::Stop | Command::Service { .. } => unreachable!("answered above"),
        #[cfg(windows)]
        Command::Quit { .. } => unreachable!("answered above"),
    }
    Ok(())
}

/// What `phantom service status` prints.
fn status_lines(version: &str, reach: &Reach, settings: &Settings, torrents: usize) -> Vec<String> {
    let port = settings.listening_on;
    let mut reachable = match reach {
        Reach::Unknown => vec!["not known yet: no connection from the internet so far".into()],
        Reach::Reachable { last } => {
            let ago = display::duration(last.elapsed().unwrap_or_default());
            vec![format!("yes, last connection from the internet {ago} ago")]
        }
        Reach::Hard { cause } => vec![
            "probably not: no connection from the internet so far".into(),
            display::reach::cause(*cause).into(),
            display::reach::fix(*cause, port),
        ],
    }
    .into_iter();
    let mut lines = vec![
        format!("service    running, version {version}"),
        format!("port       {port}"),
        format!("torrents   {torrents}"),
        format!("reachable  {}", reachable.next().unwrap_or_default()),
    ];
    lines.extend(reachable.map(|line| format!("           {line}")));
    lines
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

/// What a refused clash tells the person to pass: --clash use-existing, replace or rename.
fn clash_advice() -> &'static str {
    concat!(
        "pass --clash use-existing to keep them, --clash replace to send them to the ",
        client::trash!(),
        " and put its own in their place, or --clash rename to put its own beside them, numbered"
    )
}

/// `command` to torrent `id`, a Rename or a Place of files (#358): with `choice`, a clash it's refused
/// with is answered for what was found then, and only that (#270), and it's sent again; without, the
/// refusal says how.
fn answered(client: &mut Client, id: TorrentId, command: TorrentCommand, choice: Option<Clash>) -> Result<()> {
    let refused = match client.command(id, command.clone()) {
        Ok(()) => return Ok(()),
        Err(refused) => refused,
    };
    let Failure::Refused(Refusal::Torrent { why: TorrentRefusal::Clash { files }, .. }) = &refused else {
        return Err(refused.into());
    };
    let Some(choice) = choice else { anyhow::bail!("{refused}: {}", clash_advice()) };
    let clash = Some(proto::Answered::all(choice, files.clone()));
    let again = match command {
        TorrentCommand::Rename { name, .. } => TorrentCommand::Rename { name, clash },
        TorrentCommand::PlaceFiles { to, .. } => TorrentCommand::PlaceFiles { to, clash },
        other => other,
    };
    Ok(client.command(id, again)?)
}

/// Each of the torrent's `files` (indices as listed) into `folder` in its own folder ("" or "." for its
/// top), under its name: a Place (#358), or why `folder` isn't one there.
fn into_folder(details: &Details, folder: &str, files: &[usize]) -> Result<BTreeMap<usize, FilePath>> {
    let folder = folder.trim_matches('/');
    let folder = if folder.is_empty() || folder == "." { None } else { Some(folder_path(folder)?) };
    files
        .iter()
        .map(|&index| {
            let name = listed_file(details, index)?.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let path = match &folder {
                Some(folder) => format!("{folder}/{name}"),
                None => name,
            };
            Ok((index, folder_path(&path)?))
        })
        .collect()
}

/// The torrent's file `index` (as listed) under `name` in its folder, where it is: a Place (#358).
fn renamed_file(details: &Details, index: usize, name: String) -> Result<BTreeMap<usize, FilePath>> {
    let name = FileName::new(name).map_err(|p| anyhow::anyhow!("{}", display::name_problem(p)))?;
    let path = listed_file(details, index)?.path.with_file_name(name.as_str());
    Ok([(index, FilePath::of(&path).map_err(|p| anyhow::anyhow!("{}", display::name_problem(p)))?)].into())
}

fn listed_file(details: &Details, index: usize) -> Result<&proto::File> {
    let none = || Failure::Refused(Refusal::Torrent { id: details.id, why: TorrentRefusal::NoFile { index } });
    details.files.iter().find(|f| f.index == index).ok_or_else(|| none().into())
}

/// `path` in a torrent's own folder, or why it can't be one.
fn folder_path(path: &str) -> Result<FilePath> {
    FilePath::new(path).map_err(|p| anyhow::anyhow!("{}", display::name_problem(p)))
}

/// A Move for each of `ids` (each once, in the order given) into `to`: as [`commands`] tells, but
/// a clash says how to answer it. `choice` answers what each finds there now, and only that (#270):
/// asked first, as a dialog asks.
fn moves(client: &mut Client, ids: &[TorrentId], to: proto::AbsolutePath, choice: Option<Clash>, name: Option<FileName>) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    let ids: Vec<TorrentId> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let said = |failure: &Failure| match failure {
        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::Clash { .. }, .. }) => {
            format!("{failure}: {}", clash_advice())
        }
        failure => failure.to_string(),
    };
    let found = match choice {
        Some(_) => client.clashes(&ids, to.clone(), Default::default())?,
        None => Vec::new(),
    };
    let answered = |id: TorrentId| {
        let found = found.iter().find(|c| c.id == id)?;
        Some(proto::Answered::all(choice?, found.files.clone()))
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

/// Whether `error` is that the service runs but doesn't answer.
fn silent(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(Failure::Lost(client::connection::Lost::NotAnswering)))
}

/// What to do about a service that doesn't answer, after the shared words: the app has a button for it, here the person ends it.
fn way_out(error: anyhow::Error) -> anyhow::Error {
    if silent(&error) { anyhow::anyhow!("{error}. End phantom-service, then try again") } else { error }
}

/// Resume, or Replace where `replace` answers its question (rule 4) yes.
fn resume(replace: bool) -> TorrentCommand {
    if replace { TorrentCommand::Replace { keep: Default::default(), asked: None } } else { TorrentCommand::Resume }
}

/// A Resume that asked first says how to answer.
fn resume_fix(failure: Failure) -> anyhow::Error {
    match failure {
        Failure::Refused(Refusal::Torrent { why: TorrentRefusal::AsksFirst { .. }, .. }) => {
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
    Ok(Setting::SpeedLimit { direction, limit })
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
}

/// What the service found wrong at its start, on stderr.
fn print_start_report(start: &StartReport) {
    if let Some(notice) = display::settings_reset(&start.reset) {
        let kept = proto::files::invalid_copy(Path::new("settings.json"));
        eprintln!("note: {notice} (the file is kept as {})", kept.display());
    }
    if let Some(kept) = &start.records_set_aside {
        eprintln!("warning: {}", display::records_set_aside_why(kept));
    }
    for name in &start.records_unreadable {
        eprintln!("warning: {}", display::records_unreadable_why(name.as_deref()));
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
        if let Some(reason) =
            display::status_reason(t.display_name(), &t.status).or_else(|| display::move_progress(&t.status).map(Into::into))
        {
            println!("     {reason}");
        }
    }
}

/// A fraction as a percentage, or "—" for a halted torrent's, which has no number.
fn percent(fraction: Option<f32>) -> String {
    fraction.map_or_else(|| "—".into(), |f| format!("{:.1}%", f * 100.0))
}

/// The DONE column of a file: its percentage, or why it has none.
fn file_done(f: &proto::File) -> String {
    if f.missing {
        "missing".into()
    } else if f.mismatched {
        display::app::doesnt_match().to_lowercase()
    } else {
        percent(f.progress())
    }
}

fn print_files(details: &Details) {
    println!("{}", details.location.display());
    println!("{:>5}  {:>13}  {:>10}  {:<8}  PATH", "INDEX", "DONE", "SIZE", "PRIORITY");
    for f in &details.files {
        let done = file_done(f);
        println!(
            "{:>5}  {:>13}  {:>10}  {:<8}  {}",
            f.index,
            done,
            display::bytes(f.size_bytes),
            display::priority(f.priority).to_lowercase(),
            match &f.original {
                Some(was) => format!("{} (was {})", f.path.display(), was.display()),
                None => f.path.display().to_string(),
            },
        );
    }
}

#[cfg(test)]
mod settings_tests {
    use proto::platform::test_path;
    use proto::{ListenPort, Settings, Unavailable};

    use super::destination_lines;

    fn settings(folder: Option<&str>, unavailable: Option<Unavailable>) -> Settings {
        let port = std::num::NonZeroU16::new(51413).unwrap();
        Settings {
            default_destination: folder.map(test_path),
            default_destination_unavailable: unavailable,
            listen_port: ListenPort::Picked(port),
            listening_on: port,
            upnp: true,
            keep_awake: false,
            speed_limits: Default::default(),
            seeding: Default::default(),
        }
    }

    /// `phantom service status` says whether peers can connect, and why not and what to do.
    #[test]
    fn service_status_says_whether_peers_can_connect() {
        use std::time::{Duration, SystemTime};

        use clap::Parser;
        use proto::{HardToReach, Reach};

        use super::{Cli, Command, ServiceAsk, status_lines};
        let cli = Cli::try_parse_from(["phantom", "service", "status"]).unwrap();
        assert!(matches!(cli.command, Command::Service { ask: ServiceAsk::Status }));
        let lines = |reach| status_lines("0.1.0", &reach, &settings(None, None), 3);
        assert_eq!(
            lines(Reach::Unknown),
            [
                "service    running, version 0.1.0",
                "port       51413",
                "torrents   3",
                "reachable  not known yet: no connection from the internet so far"
            ]
        );
        let last = SystemTime::now() - Duration::from_secs(7205);
        assert_eq!(lines(Reach::Reachable { last })[3..], ["reachable  yes, last connection from the internet 2h00m ago"]);
        assert_eq!(
            lines(Reach::Hard { cause: HardToReach::NoRouter })[3..],
            [
                "reachable  probably not: no connection from the internet so far",
                "           Your router didn't answer Phantom's UPnP request",
                "           Turn on UPnP on your router, or forward port 51413 there",
            ]
        );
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
        assert_eq!(undone_line(&folder), format!("Default folder is back to {}", test_path("/srv/t").display()));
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
        assert_eq!(resume(true), proto::TorrentCommand::Replace { keep: Default::default(), asked: None });
        let asked = Failure::Refused(Refusal::Torrent { id: 3, why: TorrentRefusal::AsksFirst { yours: Vec::new() } });
        let said = resume_fix(asked).to_string();
        assert!(said.contains(concat!("Replace your files with the torrent's? Yours go to the ", client::trash!(), ".")), "{said}");
        assert!(said.ends_with("pass --replace to say yes"), "{said}");
    }

    #[test]
    fn the_default_destination_says_why_it_cant_be_reached_as_the_rows_do() {
        let drive = Unavailable::DriveNotConnected { name: "MyDisk".into() };
        assert_eq!(
            destination_lines(&settings(Some("/Volumes/MyDisk/t"), Some(drive))),
            [
                format!("default-destination  {}", test_path("/Volumes/MyDisk/t").display()),
                "                     Drive MyDisk isn't connected".to_owned()
            ]
        );
        assert_eq!(destination_lines(&settings(Some("/srv/t"), None)), [format!("default-destination  {}", test_path("/srv/t").display())]);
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
mod place_tests {
    use clap::Parser;
    use proto::{Details, File, FilePath, Priority};

    use super::{Cli, Command, into_folder, renamed_file};

    fn details() -> Details {
        let file = |index, path: &str| File {
            original: None,
            index,
            path: path.into(),
            size_bytes: 1,
            progress_bytes: Some(1),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
            too_big: None,
        };
        Details {
            id: 3,
            is_file: false,
            files: vec![file(0, "e01.mkv"), file(1, "S1/e02.mkv")],
            location: proto::platform::test_path("/d/Show"),
            tells_cases: false,
        }
    }

    fn at(places: &[(usize, &str)]) -> std::collections::BTreeMap<usize, FilePath> {
        places.iter().map(|(i, p)| (*i, FilePath::new(*p).unwrap())).collect()
    }

    /// #358: `move-files ID FOLDER FILE…` places each file, by its listed index, in FOLDER under its name
    /// ("" for the torrent's top); `rename-file ID FILE NAME` renames one where it is. A folder or a name a
    /// file can't have, or a file the torrent hasn't, is refused before anything is sent.
    #[test]
    fn move_files_and_rename_file_place_files_by_their_index() {
        let cli = Cli::try_parse_from(["phantom", "move-files", "3", "Season 1", "0", "1", "--clash", "replace"]).unwrap();
        let Command::MoveFiles { id, folder, files, clash } = cli.command else { panic!("a move-files") };
        assert_eq!((id, files, clash.is_some()), (3, vec![0, 1], true));
        assert_eq!(into_folder(&details(), &folder, &[0, 1]).unwrap(), at(&[(0, "Season 1/e01.mkv"), (1, "Season 1/e02.mkv")]));
        assert_eq!(into_folder(&details(), "", &[1]).unwrap(), at(&[(1, "e02.mkv")]));
        assert_eq!(into_folder(&details(), "a/../b", &[0]).unwrap_err().to_string(), "A name can't be “.” or “..”");
        assert!(into_folder(&details(), "x", &[7]).is_err(), "no file 7");

        let cli = Cli::try_parse_from(["phantom", "rename-file", "3", "1", "Pilot.mkv"]).unwrap();
        let Command::RenameFile { file, name, .. } = cli.command else { panic!("a rename-file") };
        assert_eq!(renamed_file(&details(), file, name).unwrap(), at(&[(1, "S1/Pilot.mkv")]));
        assert_eq!(renamed_file(&details(), 0, "a/b".into()).unwrap_err().to_string(), "A name can't contain “/”");
    }
}

#[cfg(test)]
mod words_tests {
    use clap::CommandFactory;
    use proto::{File, Priority};

    use super::{Cli, clash_advice, file_done};

    /// ADR 0015: a cancelled Check restores the state from before it, so the help doesn't say Unchecked.
    #[test]
    fn cancel_check_says_the_state_from_before_comes_back() {
        let cli = Cli::command();
        let about = cli.find_subcommand("cancel-check").and_then(|c| c.get_about()).expect("has help").to_string();
        assert_eq!(about, "Stop a check that's running; the torrent goes back to the state it had before it");
    }

    /// Replace sends what's there to the Trash (GLOSSARY: Replace), so the advice doesn't read as overwriting.
    #[test]
    fn a_clash_says_replace_sends_the_files_there_to_the_trash() {
        assert_eq!(
            clash_advice(),
            concat!(
                "pass --clash use-existing to keep them, --clash replace to send them to the ",
                client::trash!(),
                " and put its own in their place, or --clash rename to put its own beside them, numbered"
            )
        );
    }

    /// `phantom files` names a file that isn't the torrent's as the app does (GLOSSARY: Files don't match).
    #[test]
    fn files_names_a_file_that_doesnt_match_as_the_app_does() {
        let file = |progress_bytes, missing, mismatched| File {
            index: 0,
            path: "a.mkv".into(),
            original: None,
            size_bytes: 2,
            progress_bytes,
            priority: Priority::Normal,
            missing,
            mismatched,
            on_disk: true,
            too_big: None,
        };
        assert_eq!(file_done(&file(Some(1), false, false)), "50.0%");
        assert_eq!(file_done(&file(None, true, false)), "missing");
        assert_eq!(file_done(&file(None, false, true)), "doesn't match");
    }
}
