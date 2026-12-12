# Reading the service's log

The service writes one log, `service.log`, in the data dir. Read it when something went wrong in a real install; a test never needs it unless it spawns a service.

## Where it is

| Run | Path |
|---|---|
| macOS app | `~/Library/Application Support/Phantom/service.log` |
| Linux | `$XDG_DATA_HOME/phantom/service.log`, else `~/.local/share/phantom/service.log` |
| A test or render | `$PHANTOM_DATA_DIR/service.log` |

The rotated file sits beside each: `service.log.1`.

The path comes from `proto::files::data_dir` (`proto/src/files.rs`). The client opens the file for append and gives it to the service as stdout and stderr (`client/src/lib.rs:396`); the service's `tracing` writes to stderr (`service/src/run.rs:179`).

- **Read it, never start a service on the user's data dir.**
- **Capped at two files** (`service/src/log.rs`): when `service.log` reaches 5 MiB (`log::CAP`) the service renames it to `service.log.1`, replacing the one before, and a new `service.log` takes over its stderr, so panics follow. At most 10 MiB stay, the oldest lines go first, and a long run's start may be gone: read `service.log.1` first when `service.log` begins mid-run. A run starts after its `service listening` line. 5 MiB is weeks of a normal run (info lines are few); a noisy `RUST_LOG` fills it in hours, and the older half is lost then. Only a stderr that is the data dir's own `service.log` rotates: a terminal, or a log a test redirects the service to elsewhere, grows as before. The check runs on each line written, so a log already over the cap at start rotates with its first line.
- **GUI and CLI write no log.** Neither initialises `tracing`; the GUI shows the file through Show log (`gui/src/views/status_bar.rs:78`), and the CLI's start errors point at it (`client/src/display/connection.rs`).

## Verbosity

The filter is `RUST_LOG`, default `log::DEFAULT_FILTER`, `info,librqbit=warn,librqbit_upnp=debug,librqbit_dht=warn` (`service/src/log.rs`). The service inherits the environment of the client that started it, so set `RUST_LOG` on the first client.

- `RUST_LOG=info,service=debug`: adds one line per request a client sends (its kind, for a torrent command which one and the ids; nothing it carries), per command and Moves batch reaching the engine (`engine: command`), per torrent phase change (`phase changed id=7 from=Checking to=Ready`) and per service state change. Set it on the first client, as above.
- `RUST_LOG=info,librqbit=info`: librqbit's own lines, per torrent and per peer; noisy. `librqbit_dht` is the noisiest.
- Our code has one `ERROR` line, a stuck stop (`service/src/run.rs`, below); every other failure is a `WARN`.

## Following one torrent

Lines about a torrent carry `id=<n>`, the torrent's id (`TorrentId`), or `hash=<info hash>` where the record is read (`service/src/engine/store.rs:670`). `grep 'id=7 '` follows torrent 7. Lines without either are about the service or every torrent. A few put the id inside the message instead, as `torrent 7` (`service/src/engine/actor/undoing.rs:635`) or `file 3` (`service/src/engine/storage.rs:511`).

Info lines are few: **a command received is logged at debug only** (a Shutdown also at info, below). Most of the log is `WARN`s for something that failed or was left behind, so an empty stretch means nothing went wrong, not nothing happened.

## Lines and what they mean

Shapes as the code emits them; `…` stands for the timestamp and level prefix. Field order is the code's.

| Meaning | Shape | Where |
|---|---|---|
| Start | `service listening socket=/…/service.sock pid=4242` | `service/src/run.rs:213` |
| Peer port | `peer listener port=51413 upnp=true` | `service/src/run.rs:75` |
| UPnP: what it found, each line once, and again only when it says something else (`log::Repeats`). `discovered 0 endpoints` means no router answered the search (UPnP off on the router, or none on the network); `successfully port forwarded` means the router maps the port | `DEBUG librqbit_upnp: discovered N endpoints`; `DEBUG …manage_port{port=…}: librqbit_upnp: successfully port forwarded local_ip=… port=…` | `service/src/log.rs` |
| Whether peers on the internet can connect, when that changes (#9) | `reachable from the internet reach=Hard { cause: NoRouter }` | `service/src/engine/reach.rs` |
| UPnP failing, logged as UPnP's lines above. `No route to host (os error 65)` on macOS is Local Network privacy blocking the service (System Settings ▸ Privacy & Security ▸ Local Network, "phantom-service") | `WARN librqbit_upnp: failed to run SSDP/UPNP discovery: …`; `WARN librqbit_upnp: failed to forward port: …`; a router that refuses, `WARN librqbit_upnp: failed port forwarding: 500 …` | `service/src/log.rs` |
| Start, a service already runs | `another service is running, exiting: Exiting` | `service/src/run.rs:197` |
| Stop asked | `SIGTERM` or `SIGINT`; or `Stopping: Shutdown` (a client's) | `service/src/run.rs:256`, `:265` |
| Stop held: no progress for 10 s (no turn of the engine's stop, no item trashed or put back, no chunk copied) | `WARN … the engine's stop has made no progress for a while secs=10` | `service/src/run.rs:460` |
| Stop stuck: no progress for 20 s (`proto::STOP_WITHIN`), and the service exits without it (its socket removed, exit code 1), its torrents left as after a crash. A long stop that goes on (a big Delete) never gets here | `ERROR … the engine's stop made no progress: exiting without it, which leaves its torrents as after a crash secs=20` | `service/src/run.rs:466` |
| Stop done | `Exiting: EngineStopped`, then `stopped`, the last line of a run | `service/src/run.rs:266`, `:277` |
| Idle stop (no client for `IDLE_GRACE`, 10 s) | `Stopping: Tick`, the state decided and what was observed | `service/src/run.rs:266` |
| Engine restart for a new port or UPnP | `restarting the engine with new settings port=… upnp=…` | `service/src/settings/actor.rs:179` |
| Restart failed | `the engine didn't start again: stopping error=…` | `service/src/run.rs:171` |
| Speed limits set | `speed limits download_bps=… upload_bps=…` | `service/src/engine/mod.rs:561` |
| Settings file reset | `invalid settings reset to their defaults reset=…` | `service/src/settings.rs:38` |
| A check, after a Delete's undo | `its files changed since it was kept aside: checked in full id=7`, or `a file it has pieces of is gone: checked in full id=7` | `service/src/engine/actor/undoing.rs:670`, `:673` |
| Delete, undo, put back failing | `failed to keep the torrent aside for Undo`, `its Delete can't be undone`, `failed to finish an undo cut short`, `failed to finish a Delete a start ran again`, `failed to save the undo stack` | `undoing.rs:178`, `:66`, `:735`, `actor/steps.rs:326`, `undoing.rs:867` |
| `undo.json` unreadable | `can't read undo.json: nothing to undo`; `undo.json doesn't read: nothing to undo, the file kept as undo.invalid.json` | `service/src/engine/undo.rs:357`, `:363` |
| Records unreadable | `the torrents' records can't be read: kept aside …`; `a torrent's record can't be read: left out of the list …` | `service/src/engine/store.rs:599`, `:670` |
| A move left files behind | `a move left something behind id=7 warning=…` | `service/src/engine/actor/moving.rs:633` |
| The gate (files open for writing) refused or deferred | `a write into file 3, which the torrent gets, before it was granted: kept aside`; `its files aren't the ones its check read, or not its own to write id=7 refused=…` | `service/src/engine/storage.rs:511`, `service/src/engine/actor.rs:1452` |
| Lost a torrent | `failed to follow librqbit id=7 error=…`; `failed to add a torrent to librqbit at start id=7 error=…` | `service/src/engine/actor.rs:1571`, `:547` |
| Client trouble | `accept failed error=…`; `client connection failed error=…` | `service/src/run.rs:441`, `:449` |
| Mac asleep guard | `keeping the computer awake: a torrent is downloading`; `letting the computer sleep` | `service/src/awake.rs:83`, `:96` |

Every `warn!` is a line worth reading first, and the service's one `error!`, a stuck stop: `grep -nE 'WARN|ERROR' service.log`. The full list is `grep -rn 'warn!(' service/src`.

## When a test fails

- **In-process tests** (the engine against a temp dir, the GUI's fake) install no subscriber: there is no log, and `RUST_LOG` does nothing. Debug them with `eprintln!` or `dbg!`; nextest shows a failing test's captured output.
- **Tests that spawn a real service** (`service/tests/`, `client` tests) set `PHANTOM_DATA_DIR` to a temp dir (`service/tests/fake/mod.rs:20`), so the log is `service.log` there, and the service's output never reaches nextest's capture. The dir goes when the test ends: to read it, keep the dir for the run (e.g. `tempfile`'s `keep`, temporarily), or read it from inside the test as `service/tests/settings.rs:200` does (`std::fs::read_to_string(proto::files::data_dir().join("service.log"))`).
- The spawned-service tests in `service/tests/` print `service.log` to stderr when they end (`fake::isolate`'s guard; nextest shows it for a failure only) and run their service at `service=debug`. Keep what `isolate` returns in a `let _log`, declared after the temp dir.
- `RUST_LOG` set on a `scripts/heavy.sh` run reaches the test and its spawned service (`scripts/heavy.sh:133`).
