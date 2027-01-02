# service

The background process: one per data dir. The socket, the
lifetime, the settings and keeping awake are here; the torrents are the
[engine](src/engine/ARCHITECTURE.md). Words follow [GLOSSARY.md](GLOSSARY.md); how to add a
setting or a message: [RECIPES.md](RECIPES.md).

```mermaid
flowchart TD
  run["run: the socket, serve, main's loop"]
  lifetime["lifetime: the process's lifetime"]
  settings["settings::actor: settings.json, one change at a time"]
  awake["awake: keeping the computer awake"]
  streaming["streaming: files to players, over HTTP"]
  engine["engine: the torrents, on librqbit"]
  platform["platform: what the OS is asked"]
  run --> lifetime
  run --> settings
  run --> engine
  run --> awake
  run --> streaming
  streaming --> engine
  engine --> platform
  awake --> platform
```

## Lifetime (`lifetime`)

The service's lifetime is a machine (`service::lifetime`: idle shutdown, starting the engine once the socket is bound and restarting it when the listening port or UPnP changes, during both of which requests that need the engine wait and the rest are answered (a hello among them, so a client that started the service is answered while the start waits on the disk, #746), refusing every request while it stops, and exiting without the engine once its stop makes no progress (no turn of it, no item trashed or put back) for `proto::STOP_WITHIN`, 20 s, shorter than a client's `proto::REPLACE_WITHIN`, so a long Delete goes on, and a client counts its own 30 s from the last progress it saw (a hello answers with it while the service stops), so a stop that sticks, at its start or later, is gone before a client tells it to quit (`run::watch_stop`); a Shutdown or SIGTERM while the engine starts or restarts is decided at once, so the service refuses from then on, and that wait is watched the same way, the engine's return its progress (#1308); a Shutdown's connection closes only once it refuses, so a client that reconnects never reaches it).

## Settings (`settings`, `settings::actor`)

The settings (`settings.json`, its format `service::settings`'s alone: the default destination, the listening port, UPnP, whether new torrents start, which each add reads (`Settings::starts`), keeping the computer awake, the speed limits, which the engine sets on the running session: nothing restarts; a port a start picks is saved once its engine is up), owned by one actor (`settings::actor`), which takes the changes one at a time, as they came: each decided by `settings_changes` and carried out (saved, told to the engine; for UPnP or a port the engine doesn't listen on already, the engine started again, by the actor, when `main`'s loop restarts it), while everyone else reads what it last published; each that takes effect kept, in memory, for `UndoSetting`, which takes the newest back whoever made it (#221), and the settings with those changes in every snapshot, sent again at once when they change; a .torrent URL is fetched before its add reaches the engine.

## Keeping awake (`awake`)

An actor that holds macOS's power assertion exactly while the setting is on and the engine's latest snapshot has a torrent Downloading, Fetching info or Checking, released when the service stops (`awake::machine`).

## Streaming (`streaming`)

A file plays in a video player while it downloads (#126): `Request::Stream` is answered with a URL, and a small HTTP server on `hyper` serves its byte ranges. The player gets bytes as the torrent does; one it has yet to get waits, and is downloaded next ([the engine's streams](src/engine/ARCHITECTURE.md#streams-streamrs-actorstreamsrs)).

- **What's streamed:** `lifecycle::streaming` says, by the file's kind (one list), priority and torrent. The engine is asked at every request, so a URL outlives a check, a Move, a pause and a restart for new settings.
- **URL:** `http://127.0.0.1:<port>/<128 random bits>/<name>`, one per file. It ends with its torrent's removal and with the service. All of them end, and the socket closes, once nothing has been connected for an hour.
- **Who gets in:** it listens on 127.0.0.1 alone. Other users of the Mac reach that too, so the random part is the lock: a URL is never logged or saved, and `StreamUrl`'s `Debug` hides it. A web page is kept out by the `Host` check (DNS rebinding) and by there being no CORS header.

## Platform (`platform`)

What the service asks of the OS, one thin function each: keeping the machine awake, a folder's disk and its figures, which drive a path is on, moving to the Trash, which file is at a path, a rename that never replaces, a full flush, a name as the drive compares it, its socket. macOS's (IOKit, Foundation, Darwin) for the app; Linux's (`keepawake`, the FreeDesktop trash, `statvfs`, `renameat2`) so the workspace builds and its tests run there too; Windows' own calls. Its doc lists each with both. What Linux still lacks overall: [docs/platform-parity.md](../docs/platform-parity.md).

## The log

`service.log` in the data dir: [docs/service-log.md](../docs/service-log.md).

## Tests

`service/tests/` go end to end through `client` (a dev-dependency); `cases` runs the slow
properties side by side. `run::explore` explores the service's start, stop and replace with its clients, with
Stateright ([docs/research/formal-checks.md](../docs/research/formal-checks.md)).
