//! Keeping the computer awake while a torrent downloads (#122). An actor owns macOS's power assertion
//! (`PreventUserIdleSystemSleep`: the computer doesn't go to sleep on its own, the display still may);
//! its [`machine`] decides from what the service tells it: the setting, whether some torrent is
//! downloading (from each of the engine's snapshots), and the service stopping. The service owns
//! it, not a client: it runs without the GUI.

mod machine;

use std::sync::Mutex;

use anyhow::{Result, anyhow};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use machine::{Assertion, Command, Do, Event, Observed, State};

use crate::platform::{self, Hold};

/// The handle: every call is a message to the actor's task.
pub struct KeepAwake {
    events: mpsc::UnboundedSender<Event>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl KeepAwake {
    /// Starts the actor with the setting `on`, nothing downloading yet, holding the system's
    /// assertion.
    pub fn start(on: bool) -> Self {
        Self::holding(on, System::default())
    }

    /// [`start`](Self::start), holding through `power`.
    fn holding(on: bool, power: impl Power + Send + 'static) -> Self {
        let (events, mut inbox) = mpsc::unbounded_channel();
        let mut core = Core::new(on, power);
        let task = tokio::spawn(async move {
            while let Some(event) = inbox.recv().await {
                core.handle(event);
                if core.state == State::Stopped {
                    return;
                }
            }
        });
        Self { events, task: Mutex::new(Some(task)) }
    }

    pub fn set(&self, on: bool) {
        let _ = self.events.send(Event::Command(Command::Set(on)));
    }

    pub fn downloading(&self, downloading: bool) {
        let _ = self.events.send(Event::Observed(Observed::Downloading(downloading)));
    }

    /// Whether a [`stop`](Self::stop) has released the assertion: its task has ended.
    #[cfg(test)]
    pub fn stopped(&self) -> bool {
        self.events.is_closed()
    }

    /// Releases the assertion for good; returns once it's released.
    pub async fn stop(&self) {
        let _ = self.events.send(Event::Command(Command::Stop));
        let task = self.task.lock().unwrap().take();
        if let Some(task) = task {
            let _ = task.await;
        }
    }
}

/// The actor's state and what it holds, without the task: handles one event at a time.
struct Core<P> {
    state: State,
    assertion: Assertion,
    power: P,
    /// macOS refused the last hold: the next refusals in a row aren't logged again.
    refused: bool,
}

impl<P: Power> Core<P> {
    fn new(on: bool, power: P) -> Self {
        Self { state: State::Running { on, downloading: false }, assertion: Assertion::Released, power, refused: false }
    }

    /// Decides `event`, then makes the assertion what the state wants. A hold that fails is
    /// asked again at the next event, and logged once per run of refusals.
    fn handle(&mut self, event: Event) {
        let Ok(state) = machine::decide(&self.state, &event);
        self.state = state;
        if let Some(todo) = machine::next(&self.state, &self.assertion) {
            match todo {
                Do::Hold => match self.power.hold() {
                    Ok(()) => {
                        info!("keeping the computer awake: a torrent is downloading");
                        self.assertion = Assertion::Held;
                        self.refused = false;
                    }
                    Err(e) => {
                        if !self.refused {
                            warn!(error = %format!("{e:#}"), "can't keep the computer awake; asking again at each change");
                        }
                        self.refused = true;
                    }
                },
                Do::Release => {
                    self.power.release();
                    info!("letting the computer sleep");
                    self.assertion = Assertion::Released;
                }
            }
        }
    }
}

/// Where the assertion is held: the system's ([`System`]), or a pretend one in tests.
trait Power {
    fn hold(&mut self) -> Result<()>;
    fn release(&mut self);
}

/// The system's power assertion ([`crate::platform::prevent_idle_sleep`]: IOKit's on macOS);
/// released when dropped, and by the system when the process ends.
#[derive(Default)]
struct System {
    /// The assertion, while held.
    held: Option<platform::Assertion>,
}

/// What `pmset -g assertions` and Activity Monitor show as the reason.
const NAME: &str = "Phantom is downloading";

impl Power for System {
    fn hold(&mut self) -> Result<()> {
        if self.held.is_some() {
            return Ok(());
        }
        self.held = Some(hold_first(platform::HOLDS, |hold| platform::prevent_idle_sleep(NAME, hold))?);
        Ok(())
    }

    fn release(&mut self) {
        if let Some(held) = self.held.take()
            && let Err(e) = platform::release(held)
        {
            warn!(error = %e, "can't release the power assertion");
        }
    }
}

/// The first of `holds` (the most first) that `create` gets, the last refusal if none: Linux's
/// logind may refuse its sleep lock ([`Hold::Idle`]), and holding off idle alone is better than
/// nothing. Each refusal with a lesser hold left to ask for is logged.
fn hold_first<T>(holds: &[Hold], create: impl Fn(Hold) -> Result<T>) -> Result<T> {
    let mut refused = None;
    for &hold in holds {
        if let Some((e, more)) = refused.take() {
            warn!(error = %format!("{e:#}"), refused = ?more, asking = ?hold, "refused a hold against sleep; asking for less");
        }
        match create(hold) {
            Ok(held) => return Ok(held),
            Err(e) => refused = Some((e, hold)),
        }
    }
    Err(refused.map_or_else(|| anyhow!("no hold against sleep to ask for"), |(e, _)| e))
}

impl Drop for System {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use anyhow::bail;
    use proptest::prelude::*;

    use super::*;

    /// A pretend assertion: whether it's held, how many times it was taken, and whether the next
    /// hold fails.
    #[derive(Default)]
    struct Pretend {
        held: bool,
        holds: usize,
        fail_next: bool,
    }

    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Pretend>>);

    impl Power for Shared {
        fn hold(&mut self) -> Result<()> {
            let mut p = self.0.lock().unwrap();
            assert!(!p.held, "held twice");
            if std::mem::take(&mut p.fail_next) {
                bail!("refused");
            }
            p.held = true;
            p.holds += 1;
            Ok(())
        }

        fn release(&mut self) {
            let mut p = self.0.lock().unwrap();
            assert!(p.held, "released without holding");
            p.held = false;
        }
    }

    #[derive(Debug, Clone)]
    enum Step {
        Event(Event),
        /// The next hold fails, as when macOS refuses it.
        HoldFails,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            3 => any::<bool>().prop_map(|on| Step::Event(Event::Command(Command::Set(on)))),
            6 => any::<bool>().prop_map(|d| Step::Event(Event::Observed(Observed::Downloading(d)))),
            1 => Just(Step::Event(Event::Command(Command::Stop))),
            1 => Just(Step::HoldFails),
        ]
    }

    proptest! {
        /// After every event the assertion is held exactly while the setting is on, some torrent
        /// downloads and the service hasn't stopped, but for a hold macOS refused, which the next
        /// event asks again; never held twice, never released unheld; none left once stopped.
        #[test]
        fn held_exactly_while_on_and_downloading(on in any::<bool>(), steps in proptest::collection::vec(step(), 0..40)) {
            let power = Shared::default();
            let mut core = Core::new(on, power.clone());
            // The reference: the setting, whether something downloads, stopped.
            let (mut on, mut downloading, mut stopped) = (on, false, false);
            for step in steps {
                let event = match step {
                    Step::HoldFails => {
                        power.0.lock().unwrap().fail_next = true;
                        continue;
                    }
                    Step::Event(event) => event,
                };
                match event {
                    Event::Command(Command::Set(now)) => on = now,
                    Event::Observed(Observed::Downloading(now)) => downloading = now,
                    Event::Command(Command::Stop) => stopped = true,
                }
                let refused = power.0.lock().unwrap().fail_next;
                core.handle(event);
                let p = power.0.lock().unwrap();
                let wanted = on && downloading && !stopped;
                let failed = refused && !p.fail_next;
                prop_assert_eq!(p.held, wanted && !failed, "after {:?}", event);
                prop_assert_eq!(core.assertion == Assertion::Held, p.held);
            }
        }
    }

    /// What's asked for, in order, of Linux's holds, answered from `answers` (`true`: granted).
    fn asked(answers: &[bool]) -> (Result<&'static str>, Vec<Hold>) {
        let calls = RefCell::new(Vec::new());
        let held = hold_first(&[Hold::Sleep, Hold::Idle], |hold| {
            let granted = answers[calls.borrow().len()];
            calls.borrow_mut().push(hold);
            if granted { Ok("held") } else { bail!("refused") }
        });
        (held, calls.into_inner())
    }

    #[test]
    fn the_hold_asks_for_sleep_first() {
        let (held, calls) = asked(&[true]);
        assert_eq!(held.unwrap(), "held");
        assert_eq!(calls, [Hold::Sleep]);
    }

    #[test]
    fn a_refused_sleep_lock_falls_back_to_idle_alone() {
        let (held, calls) = asked(&[false, true]);
        assert_eq!(held.unwrap(), "held");
        assert_eq!(calls, [Hold::Sleep, Hold::Idle]);
    }

    #[test]
    fn every_hold_refused_is_an_error() {
        let (held, calls) = asked(&[false, false]);
        assert!(held.is_err());
        assert_eq!(calls, [Hold::Sleep, Hold::Idle]);
    }

    /// The handle, on its task: a stop returns once released.
    #[tokio::test]
    async fn a_stop_returns_once_released() {
        let power = Shared::default();
        let awake = KeepAwake::holding(true, power.clone());
        awake.downloading(true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !power.0.lock().unwrap().held {
            assert!(std::time::Instant::now() < deadline, "never held");
            tokio::task::yield_now().await;
        }
        awake.stop().await;
        assert!(!power.0.lock().unwrap().held);
        awake.downloading(true);
        assert!(!power.0.lock().unwrap().held, "nothing after a stop");
    }

    /// macOS itself, which can't be generated: the assertion is listed under this process while
    /// held, and gone once released. macOS only: `pmset` lists IOKit's assertions.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_lists_the_assertion_while_held() {
        let listed = || {
            let _spawning = crate::spawn_lock::spawning();
            let out = std::process::Command::new("pmset").args(["-g", "assertions"]).output().unwrap();
            let pid = format!("pid {}(", std::process::id());
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|l| l.contains(&pid) && l.contains("PreventUserIdleSystemSleep") && l.contains(NAME))
        };
        let mut power = System::default();
        power.hold().unwrap();
        assert!(listed(), "held");
        power.release();
        assert!(!listed(), "released");
        power.hold().unwrap();
        drop(power);
        assert!(!listed(), "released when dropped");
    }
}
