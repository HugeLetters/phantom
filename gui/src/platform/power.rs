//! What the system says of its power: whether its own power saving is on (Low Power Mode on macOS, the "Power Saver"
//! profile on Linux). Nothing asks it again and again: the system tells, and the windows are woken only when the
//! answer changed. Where a system says nothing of it, it's off.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The latest the system said, one for both windows.
#[derive(Clone, Default)]
pub struct Power(Arc<AtomicBool>);

impl Power {
    /// Whether the system's own power saving is on.
    pub fn saving(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// The system says `saving`; whether that's news.
    pub fn set_saving(&self, saving: bool) -> bool {
        self.0.swap(saving, Ordering::Relaxed) != saving
    }
}

/// Follows the system's power for as long as Phantom runs; `wake` has both windows look again. Called once, on the
/// main thread, by a run that shows a window: a headless one keeps [`Power::default`].
pub fn follow(wake: impl Fn() + Send + Sync + 'static) -> Power {
    let power = Power::default();
    system::follow(power.clone(), Box::new(wake));
    power
}

type Wake = Box<dyn Fn() + Send + Sync>;

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::Retained;
    use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject, NSProcessInfo, NSProcessInfoPowerStateDidChangeNotification};

    use super::{Power, Wake};

    define_class!(
        // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[name = "PhantomPower"]
        #[ivars = (Power, Wake)]
        struct Observer;

        impl Observer {
            /// On whichever thread the system tells it.
            #[unsafe(method(powerChanged:))]
            fn power_changed(&self, _: &NSNotification) {
                let (power, wake) = self.ivars();
                if power.set_saving(low_power_mode()) {
                    wake();
                }
            }
        }
    );

    fn low_power_mode() -> bool {
        NSProcessInfo::processInfo().isLowPowerModeEnabled()
    }

    pub fn follow(power: Power, wake: Wake) {
        let observer = Observer::alloc().set_ivars((power.clone(), wake));
        // SAFETY: NSObject's init, on the object just allocated.
        let observer: Retained<Observer> = unsafe { msg_send![super(observer), init] };
        // SAFETY: the observer has the method, whose argument is the notification, and lives for the process (below).
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &observer,
                sel!(powerChanged:),
                Some(NSProcessInfoPowerStateDidChangeNotification),
                None,
            );
        }
        std::mem::forget(observer);
        // The system tells of changes only to who has asked once; and one before this line isn't missed.
        power.set_saving(low_power_mode());
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::{Power, Wake};

    /// The desktop's power profiles, under the name of today and the one before (power-profiles-daemon, and tuned in
    /// its place, answer to both).
    const PROFILES: [[&str; 2]; 2] = [
        ["org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"],
        ["net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"],
    ];

    /// The property `name` of `object`, which its service `of` keeps, as `gdbus` writes it; none where nothing
    /// answers.
    fn property([of, object]: [&str; 2], name: &str) -> Option<String> {
        let get = "org.freedesktop.DBus.Properties.Get";
        let out = Command::new("gdbus")
            .args(["call", "--system", "--timeout", "5", "--dest", of, "--object-path", object, "--method", get, of, name])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Runs `changed` now and each time `object` tells of a change, on a thread that otherwise sleeps. `gdbus` says a
    /// line for each, and one at first, on whether the service is there. It ends at the first it has to say after
    /// Phantom is gone.
    fn on_change([of, object]: [&'static str; 2], changed: impl Fn() + Send + 'static) {
        let watch = move || {
            let monitor = Command::new("gdbus")
                .args(["monitor", "--system", "--dest", of, "--object-path", object])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            // No `gdbus`: nothing is known, as with no such service.
            let Ok(mut monitor) = monitor else { return };
            let Some(says) = monitor.stdout.take() else { return };
            for _ in BufReader::new(says).lines().map_while(Result::ok) {
                changed();
            }
            let _ = monitor.wait();
        };
        let _ = std::thread::Builder::new().name("power".into()).spawn(watch);
    }

    pub(super) fn power_saver(profile: &str) -> bool {
        profile.contains("'power-saver'")
    }

    pub fn follow(power: Power, wake: Wake) {
        let changed = move || {
            let profile = PROFILES.into_iter().find_map(|service| property(service, "ActiveProfile"));
            if power.set_saving(profile.is_some_and(|p| power_saver(&p))) {
                wake();
            }
        };
        on_change(PROFILES[1], changed);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod system {
    pub fn follow(_: super::Power, _: super::Wake) {}
}

#[cfg(test)]
mod tests {
    use super::Power;

    /// The windows are woken for a change alone, not for each time the system speaks.
    #[test]
    fn only_a_change_is_news() {
        let power = Power::default();
        assert!(!power.saving() && !power.set_saving(false));
        assert!(power.clone().set_saving(true) && power.saving(), "one for both windows");
        assert!(!power.set_saving(true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn power_saver_is_read_from_what_gdbus_writes() {
        use super::system::power_saver;
        assert!(power_saver("(<'power-saver'>,)\n"));
        assert!(!power_saver("(<'balanced'>,)\n") && !power_saver("(<'performance'>,)\n"));
    }
}
