//! Whether Phantom is the app in front, one for both windows: which of them has the keys doesn't matter. macOS says
//! when the app becomes active and stops being it, which also counts a panel of its own that holds the keys (the file
//! picker). Elsewhere, and until macOS first says, it's in front while either window has the keys.

use std::sync::{Arc, Mutex, PoisonError};

use crate::windows::Which;

#[derive(Clone, Default)]
pub struct Front(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Has both windows look again.
    wake: Option<Box<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
struct State {
    /// What the system last said of the app.
    app: Option<bool>,
    /// Which windows have the keys, by [`Which`].
    windows: [bool; 2],
}

impl State {
    fn front(&self) -> bool {
        self.app.unwrap_or(self.windows.contains(&true))
    }
}

impl Front {
    /// `wake` is called whenever [`Front::is`] changes.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Front {
        Front(Arc::new(Shared { wake: Some(Box::new(wake)), ..Shared::default() }))
    }

    /// Whether Phantom is the app in front.
    pub fn is(&self) -> bool {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner).front()
    }

    /// `window` has the keys, or doesn't.
    pub fn window(&self, window: Which, focused: bool) {
        self.change(|s| s.windows[window as usize] = focused);
    }

    /// [`Front::is`], once `window` has said whether it has the keys: what a window's local state asks.
    pub fn is_with(&self, window: Which, focused: bool) -> bool {
        self.window(window, focused);
        self.is()
    }

    /// The system says the app is active, or isn't.
    #[cfg(any(target_os = "macos", test))]
    fn app(&self, active: bool) {
        self.change(|s| s.app = Some(active));
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let changed = {
            let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
            let before = state.front();
            change(&mut state);
            state.front() != before
        };
        if changed && let Some(wake) = &self.0.wake {
            wake();
        }
    }
}

/// Follows the app's being active for as long as Phantom runs. Called once, on the main thread, by a run that shows a
/// window: a headless one has only what its windows say.
pub fn follow(wake: impl Fn() + Send + Sync + 'static) -> Front {
    let front = Front::new(wake);
    #[cfg(target_os = "macos")]
    system::follow(front.clone());
    front
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::Retained;
    use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_app_kit::{NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject};

    use super::Front;

    define_class!(
        // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[name = "PhantomFront"]
        #[ivars = Front]
        struct Observer;

        impl Observer {
            #[unsafe(method(becameActive:))]
            fn became_active(&self, _: &NSNotification) {
                self.ivars().app(true);
            }

            #[unsafe(method(resignedActive:))]
            fn resigned_active(&self, _: &NSNotification) {
                self.ivars().app(false);
            }
        }
    );

    pub fn follow(front: Front) {
        let observer = Observer::alloc().set_ivars(front);
        // SAFETY: NSObject's init, on the object just allocated.
        let observer: Retained<Observer> = unsafe { msg_send![super(observer), init] };
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the observer has both methods, whose argument is the notification, and lives for the process (below);
        // the names are AppKit's own constants.
        unsafe {
            center.addObserver_selector_name_object(&observer, sel!(becameActive:), Some(NSApplicationDidBecomeActiveNotification), None);
            center.addObserver_selector_name_object(&observer, sel!(resignedActive:), Some(NSApplicationDidResignActiveNotification), None);
        }
        std::mem::forget(observer);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Either window will do, the system's word goes before theirs, and only a change wakes.
    #[test]
    fn the_app_is_in_front_while_either_window_is_or_as_the_system_says() {
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let front = Front::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let both = |main, settings| {
            front.window(Which::Main, main);
            front.window(Which::Settings, settings);
            front.is()
        };
        assert!(!front.is() && both(true, false) && both(true, true) && both(false, true) && !both(false, false));
        assert_eq!(woken.load(Ordering::Relaxed), 2, "in, and out");
        front.app(true);
        assert!(front.is(), "a panel of its own holds the keys");
        front.app(false);
        assert!(!both(true, false));
    }

    /// As AppKit posts them.
    #[cfg(target_os = "macos")]
    #[test]
    fn follows_appkit() {
        use objc2_app_kit::{NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification};
        use objc2_foundation::NSNotificationCenter;

        let front = follow(|| {});
        // SAFETY: AppKit's constants, and no object.
        let post = |name| unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(name, None) };
        // SAFETY: as above.
        unsafe { post(NSApplicationDidBecomeActiveNotification) };
        assert!(front.is());
        // SAFETY: as above.
        unsafe { post(NSApplicationDidResignActiveNotification) };
        assert!(!front.is());
    }
}
