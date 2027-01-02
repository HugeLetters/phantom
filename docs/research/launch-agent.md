# The service and Local Network access (macOS)

macOS decides who may use the local network by a process's *responsible code*. A service the app spawns has the app as
its own, so once that app quit, macOS blocked the service, and UPnP never mapped the port (#818). Two ways out were tried
on macOS 27.2.1 on 2 and 3 December 2026, with Phantom's ad hoc signature. The disclaimed spawn is what Phantom does.
The full notes are in this file's history: `git log -p -- docs/research/launch-agent.md`.

## Disclaimed spawn

The app starts the service with `responsibility_spawnattrs_setdisclaim(attr, 1)`, which makes the service its own
responsible process. It's private libSystem API, used by Terminal, iTerm2, VS Code and Chrome. What was seen:

- **It keeps its access after the app quits.** Its sends went out every minute for as long as it was watched.
- **It has an entry of its own** under Privacy & Security ▸ Local Network, "phantom-service", apart from Phantom's. Until
  the person answers the first prompt, UPnP's search fails once; the next one, a minute later, goes out.
- **A fixed signing identifier keeps the Allow across builds** (`scripts/package-mac.sh`): macOS matches ad hoc code by
  that alone. The linker's own changes with every build, and a new one may be blocked with no prompt.

Not confirmed: that the person sees a prompt the first time. An Allow appeared about 2 s after the first blocked send, which fits one.

## Turned down: a launch agent (#829)

An agent registered with `SMAppService.agent` works with an ad hoc signature: no approval needed, launchd as its
parent, downloads as fast. But:

- **Every new build is refused until it's registered again.** launchd pins the job to the exact build that registered it. Unregister
  and register took one to three tries, and a failed one still reports `enabled`.
- **It doesn't count as Phantom either:** it needs its own Allow, as the disclaimed service does. Of the identifiers tried
  as an agent, only the first got a prompt; the later ones were blocked with no way to allow them.
- macOS tells the person that something was added that runs in the background, and lists it in Login Items.

**Worth another look** if Apple takes the private call away, or if Phantom is ever signed with a Developer ID: macOS
then pins an agent to the signer and not to the build (by third-party reports). The user won't pay for a certificate (1 January 2027).

## Sources

- [TN3179: Understanding local network privacy](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy)
- [SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice) and `man launchd.plist`
- [PureMouse#71](https://github.com/mblauberg/PureMouse/issues/71): agents of ad hoc apps are pinned to their build
