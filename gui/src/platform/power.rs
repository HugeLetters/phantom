//! What the system says of its power: whether it runs on its battery, and whether its own power saving is on (Low
//! Power Mode on macOS, the "Power Saver" profile on Linux). Nothing asks it again and again: the system tells, and
//! the windows are woken only when the answer changed. What a system doesn't say is taken as no.

use std::sync::{Arc, Mutex, PoisonError};

/// What the system last said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// It has a battery and runs on it: the charger isn't connected.
    pub on_battery: bool,
    /// Its own power saving is on.
    pub saving: bool,
}

/// The latest the system said, one for both windows.
#[derive(Clone, Default)]
pub struct Power(Arc<Mutex<State>>);

impl Power {
    pub fn state(&self) -> State {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The system says something: `change` writes it down. Whether that's news.
    pub fn set(&self, change: impl FnOnce(&mut State)) -> bool {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let before = *state;
        change(&mut state);
        *state != before
    }
}

/// Follows the system's power for as long as Phantom runs; `wake` has both windows look again. Called once, on the
/// main thread, by a run that shows a window: a headless one keeps [`Power::default`].
pub fn follow(wake: impl Fn() + Send + Sync + 'static) -> Power {
    let power = Power::default();
    system::follow(power.clone(), Arc::new(wake));
    power
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use objc2::rc::Retained;
    use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_foundation::{
        NSNotification, NSNotificationCenter, NSObject, NSProcessInfo, NSProcessInfoPowerStateDidChangeNotification, NSString,
    };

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
                if power.set(|p| p.saving = low_power_mode()) {
                    wake();
                }
            }
        }
    );

    pub(super) fn low_power_mode() -> bool {
        NSProcessInfo::processInfo().isLowPowerModeEnabled()
    }

    // IOKit's power sources (IOPowerSources.h) and the run loop they tell on.
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
        /// Tells only when what provides the power changes, not at each percent.
        fn IOPSCreateLimitedPowerNotification(callback: extern "C" fn(*mut c_void), context: *mut c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: *const c_void;
        fn CFRunLoopGetMain() -> *const c_void;
        fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
        fn CFRelease(object: *const c_void);
    }

    /// Whether the Mac's own battery is what powers it; a UPS isn't it.
    pub(super) fn on_battery() -> bool {
        // SAFETY: the snapshot is ours to release (Copy); the type is a CFString it holds (Get), which is an
        // NSString, read before the release.
        unsafe {
            let Some(snapshot) = NonNull::new(IOPSCopyPowerSourcesInfo().cast_mut()) else { return false };
            let from = IOPSGetProvidingPowerSourceType(snapshot.as_ptr()).cast::<NSString>().as_ref().map(NSString::to_string);
            CFRelease(snapshot.as_ptr());
            // kIOPMBatteryPowerKey
            from.as_deref() == Some("Battery Power")
        }
    }

    /// On the main thread, whose run loop has the source; `context` is [`follow`]'s, leaked.
    extern "C" fn source_changed(context: *mut c_void) {
        // SAFETY: `follow` made it from a Box of this type and never frees it.
        let (power, wake) = unsafe { &*context.cast::<(Power, Wake)>() };
        if power.set(|p| p.on_battery = on_battery()) {
            wake();
        }
    }

    pub fn follow(power: Power, wake: Wake) {
        let context = Box::into_raw(Box::new((power.clone(), wake.clone())));
        // SAFETY: the callback's context lives for the process, and so does the source; the main run loop is there from
        // the start.
        unsafe {
            let source = IOPSCreateLimitedPowerNotification(source_changed, context.cast());
            if !source.is_null() {
                CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            }
        }
        power.set(|p| p.on_battery = on_battery());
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
        power.set(|p| p.saving = low_power_mode());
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

    /// UPower, which says whether the machine runs on its battery.
    const UPOWER: [&str; 2] = ["org.freedesktop.UPower", "/org/freedesktop/UPower"];

    pub(super) fn yes(value: &str) -> bool {
        value.contains("<true>")
    }

    pub(super) fn power_saver(profile: &str) -> bool {
        profile.contains("'power-saver'")
    }

    pub fn follow(power: Power, wake: Wake) {
        let (battery, told) = (power.clone(), wake.clone());
        on_change(UPOWER, move || {
            let on_battery = property(UPOWER, "OnBattery").is_some_and(|v| yes(&v));
            if battery.set(|p| p.on_battery = on_battery) {
                told();
            }
        });
        on_change(PROFILES[1], move || {
            let profile = PROFILES.into_iter().find_map(|service| property(service, "ActiveProfile"));
            let saving = profile.is_some_and(|p| power_saver(&p));
            if power.set(|p| p.saving = saving) {
                wake();
            }
        });
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod system {
    pub fn follow(_: super::Power, _: super::Wake) {}
}

#[cfg(test)]
mod tests {
    use super::{Power, State};

    /// The windows are woken for a change alone, not for each time the system speaks.
    #[test]
    fn only_a_change_is_news() {
        let power = Power::default();
        assert!(power.state() == State::default() && !power.set(|p| p.saving = false));
        assert!(power.clone().set(|p| p.saving = true) && power.state().saving, "one for both windows");
        assert!(!power.set(|p| p.saving = true));
        assert!(power.set(|p| p.on_battery = true));
        assert_eq!(power.state(), State { on_battery: true, saving: true }, "each is told of by itself");
    }

    /// The Mac's own answers, as `pmset` gives them.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_says_what_pmset_says() {
        use super::system::{low_power_mode, on_battery};
        let pmset = |args: &[&str]| {
            let out = std::process::Command::new("pmset").args(args).output().expect("pmset runs");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        assert_eq!(on_battery(), pmset(&["-g", "batt"]).contains("'Battery Power'"));
        let low = pmset(&["-g"]).lines().any(|l| l.trim_start().starts_with("lowpowermode") && l.trim_end().ends_with('1'));
        assert_eq!(low_power_mode(), low);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_answers_are_read_from_what_gdbus_writes() {
        use super::system::{power_saver, yes};
        assert!(yes("(<true>,)\n") && !yes("(<false>,)\n"));
        assert!(power_saver("(<'power-saver'>,)\n"));
        assert!(!power_saver("(<'balanced'>,)\n") && !power_saver("(<'performance'>,)\n"));
    }
}
