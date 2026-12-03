# The service as a launch agent (macOS)

What we know about starting `phantom-service` as a launch agent the app registers with
`SMAppService.agent` (#829, from #818), so it keeps Local Network access after the GUI that
started it quits. Researched 2026-12-02 on macOS 27.2.1.

**How sure:** each fact says where it comes from. Apple's documentation and man pages come first;
third-party reports are marked as such, and where they disagree, nothing here is settled until a spike
on a real Mac (see [Open questions](#open-questions-for-a-spike)).

## Does it fix #818?

**Probably, but Apple doesn't say so outright.**

- macOS tracks down the *responsible code* of a process that uses the local network. A helper an app
  spawns has the app as its responsible code [TN3179, macOS considerations]. That's the case today:
  the GUI spawns the service, and once that GUI process is gone, macOS blocks the service even though
  Phantom is allowed (#818's log: `Failed to get the signing identifier for <gui pid>: No such
  process`).
- launchd *agents* are subject to Local Network privacy. Only launchd *daemons*, root and
  command-line tools run from Terminal or SSH (with their children) are exempt [TN3179]. So an agent
  needs Phantom's Allow, and macOS has to tie the agent to Phantom.
- TN3179: "If you ship a `launchd` agent that's not installed using `SMAppService`, make macOS aware of
  the responsible code by setting the `AssociatedBundleIdentifiers` property". By implication, an agent
  installed with `SMAppService` is tied to its app without that key. The ServiceManagement guide says
  the same for Login Items: "LaunchAgents and LaunchDaemons in the app bundle automatically associate
  with that app" [Updating helper executables].
- Apple DTS (Quinn, forums, privacy tag): "If you're building a launchd daemon or agent and you find
  that it's not correctly attributed to your app, add the AssociatedBundleIdentifiers property".
- An agent is started by launchd (its parent is pid 1), never by a GUI process, so no GUI pid can go
  missing from its responsibility chain. This is our inference: Apple documents no responsibility
  rule for launchd jobs. Third parties report that an agent with no bundle association is *silently
  denied* ("PPID 1 with no GUI ancestor") [Domoney], and that an ad hoc signed `.app` with a
  LaunchAgent that carries `AssociatedBundleIdentifiers` got the local network alert and then worked
  [opencode#58080].

**What to verify:** after the GUI quits, the agent's SSDP sends keep working, and `log stream`
shows no `UserEventAgent: Got local network blocked notification` for it. Also whether the existing
"Allowed for Phantom" carries over, or a new alert asks again.

## SMAppService (ServiceManagement, macOS 13+)

From Apple's [SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice) reference:

- `SMAppService.agent(plistName:)`: "The property list name must correspond to a property list in the
  calling app's `Contents/Library/LaunchAgents` directory."
- `register()`: for a LaunchAgent, "the LaunchAgent is immediately bootstrapped and may begin
  running. In addition LaunchAgents registered with this method bootstrap on each subsequent login."
  It's per user: "call the API once per user while that user is running the app." Already registered
  returns `kSMErrorAlreadyRegistered`, and not approved by the user returns `kSMErrorLaunchDeniedByUser`.
- `unregister()`: "If the service corresponds to a … LaunchAgent … and the service is currently
  running it, the system terminates it." Not registered returns `kSMErrorJobNotFound`.
- `status`: `notRegistered`, `enabled`, `requiresApproval` ("registered, but the user needs to take
  action in System Settings … also returns this status if the user revokes consent for the service to
  run in System Settings"), `notFound` ("the framework couldn't find this service").
- `openSystemSettingsLoginItems()`: opens System Settings at Login Items.

From [Updating helper executables from earlier versions of macOS](https://developer.apple.com/documentation/servicemanagement/updating-helper-executables-from-earlier-versions-of-macos):

- The plist goes in `Contents/Library/LaunchAgents`; "replace the `Program` key with the
  `BundleProgram` key and make the path relative to the bundle".
- "Every app that supports a … `LaunchAgent` … has a corresponding switch in the Login Items panel in
  System Settings."
- "If your app can't run or operate correctly without helper executables, check the authorization
  status at launch. If helper executables don't have authorization, alert the user, and call
  `openSystemSettingsLoginItems()`."

## launchd.plist (`man launchd.plist`, macOS 27.2)

| Key | What the man page says | For us |
|---|---|---|
| `BundleProgram` | "an app-bundle relative path to the executable … only supported for plists that are installed using SMAppService" | `Contents/MacOS/phantom-service` |
| `ProgramArguments` | argv | `["phantom-service", "--agent"]`, so the service knows it's the agent |
| `AssociatedBundleIdentifiers` | which bundles the Login Items UI associates with the job; meant for legacy plists | redundant with SMAppService; harmless |
| `KeepAlive` | default false: "only demand will start the job"; true implies `RunAtLoad` | leave it unset (see the sketch) |
| `RunAtLoad` | default false; "should be avoided" | unset: nothing runs at login |
| `Sockets` / `SockPathName` | on-demand sockets, checked in with `launch_activate_socket(3)`; `SockPathName` is a fixed path | not usable: our socket is under `$HOME`, and the plist is fixed, signed, the same for every user |
| `ExitTimeOut` | time between SIGTERM and SIGKILL when launchd stops the job | above `proto::STOP_WITHIN` (20 s) |
| `ThrottleInterval` | "by default, jobs will not be spawned more than once every 10 seconds" | see open questions |
| `ProcessType` | unset applies "light resource limits … throttling its CPU usage and I/O bandwidth"; `Interactive` = "same resource limitations as apps, that is to say, none" | `Interactive`: a download is work the person asked for |
| `LimitLoadToSessionType` | agents only, the session types it loads in | `Aqua` |
| `EnvironmentVariables` | fixed strings | none: the data dir is the default one |
| `StandardErrorPath` | a fixed path | not usable (under `$HOME`); the service opens its own log |

`man launchctl`: `kickstart [-kp] service-target`: "Instructs launchd to run the specified service
immediately, regardless of its configured launch conditions" (`gui/<uid>/<label>`). `launchctl print`
output "is NOT API in any sense at all".

## Signing: does an ad hoc signed app work?

Phantom is ad hoc signed (`codesign --sign -`, [scripts/package-mac.sh](../../scripts/package-mac.sh)).
Apple's ServiceManagement pages state no signing requirement for agents. What they do say:

- TN3179, Build-time considerations: "Local network privacy tracks the identity of your program
  using its code signature … To ensure that local network privacy reliably tracks the identity of your
  macOS program, sign it with an Apple-issued code-signing identity." Ad hoc code has no stable
  designated requirement across builds [TN3127]. Today's spawned service works with it anyway (#818:
  "Local network allowed by preference for Phantom").
- The ServiceManagement guide: a *legacy* plist's `AssociatedBundleIdentifiers` needs the executable's
  Team ID to match the app's. Ad hoc code has no Team ID. That's the legacy path, not SMAppService.

Third-party reports disagree:

| Report | Setup | Result |
|---|---|---|
| [nix-darwin#871](https://github.com/nix-darwin/nix-darwin/issues/871) (2026-03) | ad hoc `.app`, separate C wrapper executables as `SMAppService.agent`s, full SIP | "registers and enables automatically, with toggle ON, no approval needed" |
| [Dully Labs](https://dullylabs.com/notes/launch-at-login-ad-hoc-signed-macos-apps/) (macOS 26.6.2) | ad hoc, `SMAppService.mainApp` (not an agent) | survived a rebuild (new CDHash) and a move, no duplicate entries |
| [MicGuard#1](https://github.com/pszypowicz/MicGuard/issues/1) (2026-03) | ad hoc, the app's *main* executable as the agent | `xpcproxy exited due to OS_REASON_CODESIGNING \| Launch Constraint Violation` |
| [PureMouse](https://github.com/mblauberg/PureMouse/issues/71) (source comment) | ad hoc | "without a Developer ID team, launchd pins its agents to the exact build that registered them, and after an update refuses to start the new binary (EX_CONFIG)" |
| [shiinalabs](https://shiinalabs.com/blog/macbook-awake-with-lid-closed/) | a *daemon* | the launch constraint carries `validation-category = 6` (Developer ID); ad hoc fails |
| Apple forums, "Upgrading an SMAppService daemon and changing the plist" | Developer ID daemon | changing the plist across an update: Launch Constraint Violation; unregister first didn't help |

So an ad hoc agent may register and run, and may also be pinned to the build that registered it.
Re-registering after each new build is the likely remedy. Only a spike on this Mac settles it.

## What the person sees

- **On register:** a system notification. Its wording varies by version; third-party sources quote
  "Background Items Added: "<app>" added items that can run in the background. You can manage this
  in Login Items Settings." [codonic, macpaw]. There's no API to suppress it, and it can't be turned
  off in Notifications.
- **In System Settings ▸ General ▸ Login Items & Extensions:** a switch under *App Background
  Activity* ("Allow in the Background" before macOS 15/27) [Apple support 125671; third-party
  guides]. An ad hoc legacy agent shows as "Item from unidentified developer" [Dully Labs]; how an
  ad hoc SMAppService agent shows is unverified.
- **If they switch it off:** `status` becomes `requiresApproval` [SMAppService.Status]. Our inference
  is that launchd stops a running job when it's switched off (it does for `unregister`); verify.
- **macOS 27:** "your Mac shows you when an app continues running in the background after you quit it"
  [Apple support 125671]. That's about the app's own process. Whether it fires for an agent is
  unverified.

## Open questions for a spike

On this Mac (macOS 27.2.1), with an ad hoc `Phantom.app` from `scripts/package-mac.sh` plus the plist:

1. Does `register()` succeed, with status `enabled`, and does `launchctl kickstart gui/$UID/<label>`
   start the service (not a launch constraint violation)?
2. Quit the GUI and wait past several discovery ticks: does SSDP keep working (#818's symptom gone)?
3. Rebuild (new CDHash, same path), install over it: does the agent still start? If not, does
   unregister then register fix it, and does the notice show again?
4. Two copies with the same bundle id (`dist/` and `/Applications/`): which one does the job run?
5. Switch it off in Login Items while it runs: is it stopped, and what is the status? Switch it on again.
6. Does `kickstart` within 10 s of the job's last exit start it at once, or is it throttled?
7. `ProcessType` unset vs `Interactive`: download throughput against today's spawned service.

Questions 1, 2, 3 and 7 are answered under [Spike results](#spike-results). 4, 5 and 6 are still open.

## Spike results

Run 2026-12-03 on this Mac (macOS 27.2.1), ad hoc signing only. The code is on the throwaway branch
`829-spike` (commit `86724f33`, not pushed): `spike/src/main.rs` and `spike/bundle.sh`.

**Setup.** "Phantom Spike.app" (`io.github.hugeletters.phantom.spike`) sat in a scratch folder.
Inside it, `Contents/MacOS/Phantom Spike` was a stand-in GUI (`objc2` `msg_send!` on `SMAppService`,
about 40 lines; modes register, unregister, status, kickstart and spawn), alongside
`Contents/MacOS/phantom-service` from a release build. The plist was in `Contents/Library/LaunchAgents`, with
`BundleProgram`, `ProcessType Interactive`, `ExitTimeOut 30`, `LimitLoadToSessionType Aqua`, no
`KeepAlive` or `RunAtLoad`, and `PHANTOM_DATA_DIR`/`PHANTOM_DOWNLOAD_DIR` pointed at a temp dir. Both
were signed ad hoc as `package-mac.sh` does. The stand-in was always started with `open`, so
LaunchServices launched it, as it launches the real app. A `nc -U` on the socket kept each service
past its idle grace after its GUI quit. Discovery was logged each minute
(`RUST_LOG=…,librqbit_upnp=debug`): `discovered N endpoints` means the SSDP send went out.

### 1. `register()` works ad hoc, with no approval needed

`register()` returned no error. `status` went from `notFound` to `enabled` with no trip to Login
Items, and macOS showed its "Background Items Added" notice. launchd then had the job:

```
gui/501/io.github.hugeletters.phantom.spike.service = {
	managed_by = com.apple.xpc.ServiceManagement
	program identifier = Contents/MacOS/phantom-service (mode: 2)
	parent bundle identifier = io.github.hugeletters.phantom.spike
	LWCR = { "reqs" => { "cdhash" => { "$in" => [ … ] } } … }
	spawn type = interactive (4)
	exit timeout = 30
```

The `LWCR` (a launch constraint) pins the job to the CDHash of the `phantom-service` that registered.
That's what breaks updates (question 3).

### 2. `kickstart` starts it with parent pid 1

`launchctl kickstart gui/501/<label>` from the stand-in exited 0. The service ran as pid 621 with
`ppid 1` (`ps -o pid,ppid`), and `launchctl print` showed `state = running, pid = 621`. No Launch
Constraint Violation on the build that registered.

The bundle's location matters: the socket path has to fit `SUN_LEN`. The first run, with the data dir
deep in the scratch folder, exited at once with `path must be shorter than SUN_LEN`.

### 3. #818: the agent keeps the local network after its GUI quits

The agent kept sending SSDP after the stand-in that kickstarted it quit (at 03:02:13Z):

```
03:01:58Z DEBUG librqbit_upnp: discovered 0 endpoints
03:02:58Z DEBUG librqbit_upnp: discovered 0 endpoints     (GUI gone)
03:03:58Z … 03:21:58Z, every minute, no error
```

No IGD answered (`0 endpoints`), so the spike made no port mappings on the router.

**It works, but not for the reason the research assumed.** macOS doesn't tie the agent to the app.
The agent is its own responsible code, under the signing identifier of `phantom-service`:

```
UserEventAgent: LocalNetwork: found bundle id phantom-service-55554944ff89e0c9c33f359ebc1bc0d4b238ceb4 by PID
```

Its first send was blocked (`No route to host`), and macOS showed a Local Network prompt for the
agent. The user allowed it (about 3 s later), and every send after that went out. The rule it left in
`/Library/Preferences/com.apple.networkextension.plist` belongs to that identifier, not to the app:
`SigningIdentifier = phantom-service-55554944ff89…`, `DenyMulticast = false`,
`MulticastPreferenceSet = true`, empty `DesignatedRequirement` with `AllowEmptyDesignatedRequirement =
true`. System Settings ▸ Privacy & Security ▸ Local Network lists it as **"phantom-service"**, not
"Phantom". The "Phantom Spike" app rule never got a decision (`DenyMulticast = true`,
`MulticastPreferenceSet = false`).

For ad hoc code, that identifier changes with every build. When `codesign --sign -` is given no `-i`, it
keeps the linker's identifier, `phantom-service-55554944` + the Mach-O UUID. So:

- **A new build is a new Local Network identity, blocked with no prompt.** After the rebuild
  (identifier `…c7c34144…`), and again with a fresh fixed identifier
  (`io.github.hugeletters.phantom.spike.service`), every send failed with `EHOSTUNREACH`, one block
  event a minute, for the whole run. No prompt appeared, and no rule or Settings entry was
  added. The first identity got a prompt; why the later ones didn't is unknown. A guess: nehelper
  prompts once per executable path, and later identities at the same path get nothing. The user's
  installed `~/Applications/Phantom.app/Contents/MacOS/phantom-service` already has such entries,
  from older builds. If the guess holds, Phantom's agent would never be prompted on this Mac.
- **A fixed identifier carries an Allow across builds.** A different build (new CDHash), signed with
  `-i phantom-service-55554944ff89…` (the allowed identifier), sent without a single error from its
  first tick. The rule matches ad hoc code by identifier alone. With a fixed `-i` from the start,
  one Allow would last across updates.

**Directly spawned, for comparison.** This only partly reproduces #818. neagent never finds the spike
app in LaunchServices from a temp folder, even after `lsregister -f` ("Failed to find
io.github.hugeletters.phantom.spike in LaunchServices"), so the app can't get a Local Network
decision. What was seen:

- A child of the first build kept sending after its GUI quit (03:10:20Z, 03:11:20Z; GUI gone
  03:09:35Z). Its own identity was the one the user had allowed for the agent. That suggests the
  service's own identity counts when it has an Allow.
- A child of the second build (own identity undecided) was attributed to the GUI, `found bundle id
  io.github.hugeletters.phantom.spike by PID`, and blocked from its first send. Once the GUI quit,
  the log showed #818's exact line: `Failed to get the signing identifier for 19237: No such process`.

The user's own service (pid 14434) logged that line for GUI 10376 every minute throughout the spike.
That's #818 still happening, from the same build: `Phantom` is still UUID `BB2A17C2…`, so #818 isn't
caused by an update.

### 4. An update is refused until re-registered, and re-registering is flaky

After the rebuild, the bundle was replaced at the same path (new CDHash). The agent still running
(pid 621) carried on. Once it had exited, `kickstart` exited 0 but nothing started:

```
last exit reason = OS_REASON_CODESIGNING
properties = partial import | resolve program | needs LWCR update | has LWCR
backgroundtaskmanagementd: … monitor: got an update with info spawn failed, error=162: Codesigning issue
```

A second `kickstart` gave `last exit code = 78: EX_CONFIG`, as PureMouse reports. `register()` while
registered returned no error and changed nothing. `unregister()` then `register()` fixed it, but not
reliably:

| Change | unregister + register cycles until it ran |
|---|---|
| new build (linker identifier), right after a failed kickstart and a `register()` | 1 |
| new identifier, about 2 s after replacing the bundle | 2 |
| new identifier, 20 s after replacing the bundle | 3, with a `register()` before the third, which had 5 s between its calls |
| plist only (`ProcessType`), same `phantom-service` CDHash | 1 |

Every attempt reported `enabled` either way, so a failure only shows in `launchctl print` or in a
hello that never comes. The "Background Items Added" notice may show again with each re-register;
this wasn't checked.

### 5. Speed: `ProcessType` makes no visible difference here

The same Debian 13.8.0 netinst torrent (758 MiB, official `cdimage.debian.org`) was downloaded into
the temp dir, one run after another, with the size sampled each second:

| Service | All bytes on disk | `spawn type` |
|---|---|---|
| direct child of the stand-in | 14 s (about 85 MB/s) | – |
| agent, `ProcessType Interactive` | 14 s | `interactive (4)` |
| agent, `ProcessType Standard` (= unset) | 16 s | `daemon (3)` |

That's one sample each, within noise, on a Mac that was also compiling. `Interactive` costs nothing,
so keep it.

### What this means for #829

**It works ad hoc, but only with three additions, and one risk is still unverified:**

1. Sign `phantom-service` with a fixed identifier (`codesign --sign - -i
   io.github.hugeletters.phantom.service`). Without it, each update silently loses the local network,
   which is #818 again.
2. Re-register after every new build, and check that the job actually ran: unregister + register,
   kickstart, and wait for a hello. Retry a bounded number of times, then fall back to spawning. The
   stamp in the sketch decides when; the retry is new.
3. The Local Network entry the person sees is "phantom-service", with its own prompt. It isn't
   Phantom's existing Allow.

**Unverified:** whether a never-prompted identity gets a prompt at all. Two new identities in this
spike didn't, and nothing in Settings let them be allowed. If that holds for the installed app's
path, the agent is blocked from the start with no way to fix it. A test needs a clean path and a new
fixed identifier, run once: does the first send prompt?

**Left after the spike:** the agent was unregistered (`status` `notRegistered`, `launchctl print`
"Could not find service", nothing in `launchctl list | grep spike`). The app was removed from
LaunchServices (`lsregister -u`), and the app and its temp dirs were deleted. Two Local Network rules
stay in `/Library/Preferences/com.apple.networkextension.plist`, and removing them needs admin:
`io.github.hugeletters.phantom.spike` (no decision) and `phantom-service-55554944ff89…` (allowed,
listed as "phantom-service" under Local Network, pointing at the deleted path). The worktree `../spike` (branch
`829-spike`) is still there. The final BTM check (`sfltool dumpbtm`) didn't run: it was stopped
while waiting for the admin password, with no output. So whether the BTM database still holds a
record for the spike is unchecked. System Settings ▸ General ▸ Login Items & Extensions should show
no "Phantom Spike" or "phantom-service" item.

## Disclaimed spawn

The route taken instead of a launch agent (option A): the app spawns the service with
`responsibility_spawnattrs_setdisclaim(attr, 1)` on its `posix_spawnattr_t`, which makes the service
its own responsible process. It's private libSystem API, used by Terminal, iTerm2, VS Code and Chrome.
`phantom-service` is signed with a fixed identifier, so one Allow lasts across builds.

Run 2026-12-03 on this Mac (macOS 27.2.1, build 26B131), ad hoc signing, no sudo.

**Setup.** A throwaway "Phantom Spike.app" (`io.github.hugeletters.phantom.disclaimspike`, `LSUIElement`)
sat in a scratch folder. Its main executable was a 60-line C stand-in GUI, started with `open -n`
so LaunchServices launched it. It looked up the function with `dlsym(RTLD_DEFAULT, …)` (found in
`/usr/lib/system/libquarantine.dylib`, returned 0), then started `Contents/MacOS/phantom-service` with
`posix_spawn` (own process group, `PHANTOM_*` in a temp dir), waited 60 s and exited. Next to it was
a release `phantom-service` signed `codesign --sign - -i <id>`. A `nc -U` on the socket kept each
service past its idle grace. `discovered N endpoints` in the service log means an SSDP send went out.

| Run | Service identifier | Spawn | First send | After its GUI quit |
|---|---|---|---|---|
| 1 | `…phantom.spike.service` (already allowed: a rule from the launch-agent spike's path, though that spike saw none added) | disclaim | went out | sent every minute for 7 min |
| 2 | `…phantom.disclaim.service` (never seen) | disclaim | `EHOSTUNREACH`, then an Allow rule within 2 s | sent every minute for 4 min |
| 2b | the same, rebuilt (new Mach-O UUID and CDHash), same path, re-signed with the same `-i` | disclaim | went out | sent every minute for 3 min |
| 3 | the same as 2b | plain (no disclaim) | went out | sent every minute for 3 min |

**The disclaimed service is its own responsible code.** Run 2's first send logged
`UserEventAgent: LocalNetwork: found bundle id io.github.hugeletters.phantom.disclaim.service by PID`:
the service, not the app (whose `…disclaimspike` rule stayed undecided: `DenyMulticast = true`,
`MulticastPreferenceSet = false`). `launchctl procinfo`, which would show the responsible pid,
needs root and wasn't run.

**A never-seen identifier gets a Local Network decision of its own.** In run 2, a new rule for
`io.github.hugeletters.phantom.disclaim.service` appeared (`DenyMulticast = false`,
`MulticastPreferenceSet = true`) about 2 s after the blocked first send. The user had agreed to allow a
prompt, and the timing fits one being allowed. The screen wasn't seen, and `log show` returned nothing
without admin, so the prompt itself is unconfirmed. Either way the risk left open by the launch-agent
spike, a new identity that is blocked with no way to allow it, didn't happen here. That spike's new
identities ran undisclaimed, as launch agents; this one is disclaimed.

**A rebuild keeps the Allow.** Run 2b's first send went out, with no second rule and no block event:
the rule matches ad hoc code by signing identifier.

**Plain spawn worked too, once the service's own identifier was allowed** (run 3). So an allowed
identity of its own covers the service with or without disclaim. What disclaim adds is the first
decision: the launch-agent spike saw a plain child with an undecided identity attributed to the GUI
(`found bundle id … by PID` for the app), and after the GUI quit it got #818's
`Failed to get the signing identifier for <gui pid>`. Disclaimed, the service is judged on its own
from the first send, so its first prompt names "phantom-service" and the app's rule never matters.
A plain spawn with a never-seen identifier wasn't tried (another prompt).

**What the person sees** after installing a build with this change: one Local Network prompt for
"phantom-service" on the service's first send, then none across updates. Until they answer, UPnP's
first search fails once and the next one, a minute later, goes out.

**Left after the spike:** the services were stopped, the apps unregistered from LaunchServices
(`lsregister -u`) and deleted with their temp dirs. Two more rules stay in
`/Library/Preferences/com.apple.networkextension.plist`, and removing them needs admin:
`io.github.hugeletters.phantom.disclaim.service` (allowed, pointing at the deleted path) and
`io.github.hugeletters.phantom.disclaimspike` (no decision).

## Sources

- [TN3179: Understanding local network privacy](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy) (revision 2026-10-06)
- [SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice), [agent(plistName:)](https://developer.apple.com/documentation/servicemanagement/smappservice/agent(plistname:)), [register()](https://developer.apple.com/documentation/servicemanagement/smappservice/register()), [unregister()](https://developer.apple.com/documentation/servicemanagement/smappservice/unregister()), [SMAppService.Status](https://developer.apple.com/documentation/servicemanagement/smappservice/status-swift.enum)
- [Updating helper executables from earlier versions of macOS](https://developer.apple.com/documentation/servicemanagement/updating-helper-executables-from-earlier-versions-of-macos)
- `man launchd.plist`, `man launchctl` (macOS 27.2.1)
- [TN3127: Inside Code Signing: Requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)
- [Apple support 125671: If an app continues running in the background after you quit it](https://support.apple.com/en-us/125671)
- Apple Developer Forums, [privacy tag](https://developer.apple.com/forums/tags/privacy?page=3) (Quinn on responsible code) and [thread 767391](https://developer.apple.com/forums/thread/767391)
- Third-party: [nix-darwin#871](https://github.com/nix-darwin/nix-darwin/issues/871), [Dully Labs](https://dullylabs.com/notes/launch-at-login-ad-hoc-signed-macos-apps/), [MicGuard#1](https://github.com/pszypowicz/MicGuard/issues/1), [PureMouse#71](https://github.com/mblauberg/PureMouse/issues/71), [shiinalabs](https://shiinalabs.com/blog/macbook-awake-with-lid-closed/), [opencode#58080](https://github.com/anomalyco/opencode/issues/58080), [Colin Domoney](https://colindomoney.com/writing/the-privacy-layer-that-broke-launchd/), [codonic](https://codonic.dev/guides/background-items-added-mac), [MacPaw](https://macpaw.com/how-to/stop-background-items-added-mac)
