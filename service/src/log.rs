//! The size cap of `service.log` (#573): the log is the service's stderr, a file the client opened
//! for append, so the service rotates it itself ([`crate::platform::rotate_stderr`]). When the file grows to [`CAP`] it is renamed to
//! `service.log.1` (replacing the one before) and a new `service.log` takes over fd 2, so what
//! else writes to stderr (a panic) follows. Two files of at most [`CAP`] each, plus one line.
//!
//! Only stderr that is the data dir's `service.log` rotates: a terminal, or a log a test or
//! script chose, is left alone.

use std::io::{self, Write};
use std::sync::Mutex;

/// The size at which `service.log` is rotated. Info lines are few (a command received isn't
/// logged), so 5 MiB holds weeks of a normal run, and two files bound the log at 10 MiB.
const CAP: u64 = 5 * 1024 * 1024;

/// Stderr, rotating the data dir's `service.log` first when it is full. For the `tracing`
/// subscriber: one value per event.
pub(crate) struct Stderr;

static ROTATING: Mutex<()> = Mutex::new(());

impl Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        {
            let _one_at_a_time = ROTATING.lock().unwrap_or_else(|e| e.into_inner());
            // A failed rotation leaves the log as it was: it only keeps growing.
            let _ = crate::platform::rotate_stderr(&proto::files::data_dir().join("service.log"), CAP);
        }
        io::stderr().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

/// The filter when `RUST_LOG` isn't set. librqbit's UPnP logs at debug what it found: the routers
/// that answered a search (`discovered N endpoints`) and each port it mapped (`successfully port
/// forwarded`), so the log says whether UPnP works, not only when it fails (#818). [`Repeats`]
/// keeps those to one line each.
pub(crate) const DEFAULT_FILTER: &str = "info,librqbit=warn,librqbit_upnp=debug,librqbit_dht=warn";

/// The targets whose lines [`Repeats`] logs once: librqbit's UPnP, which searches every minute and
/// maps the port every half minute, and logs the outcome each time (#818).
const REPEATING: &[&str] = &["librqbit_upnp"];

/// Drops a line from a [`REPEATING`] target that says what that line last said: logged once, and
/// again only when it says something else. Other lines pass.
#[derive(Default)]
pub(crate) struct Repeats {
    /// Each call site's last line, as its fields read.
    last: Mutex<std::collections::HashMap<tracing::callsite::Identifier, String>>,
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Repeats {
    fn event_enabled(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) -> bool {
        let meta = event.metadata();
        if !REPEATING.iter().any(|t| meta.target().starts_with(t)) {
            return true;
        }
        let mut said = Said(String::new());
        event.record(&mut said);
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        last.insert(meta.callsite(), said.0.clone()).as_ref() != Some(&said.0)
    }
}

/// An event's fields, as one string.
struct Said(String);

impl tracing::field::Visit for Said {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={value:?};", field.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_upnp_line_is_logged_once_and_again_when_it_changes() {
        use tracing_subscriber::layer::SubscriberExt;

        /// What reached the log: each line's target and message.
        #[derive(Clone, Default)]
        struct Logged(std::sync::Arc<Mutex<Vec<String>>>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Logged {
            fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
                let mut said = Said(String::new());
                event.record(&mut said);
                self.0.lock().unwrap().push(format!("{} {}", event.metadata().target(), said.0));
            }
        }
        fn discovery(error: &str) {
            tracing::warn!(target: "librqbit_upnp", "failed to run SSDP/UPNP discovery: {error}");
        }
        fn forward(error: &str) {
            tracing::warn!(target: "librqbit_upnp", "failed to forward port: {error}");
        }
        fn found(n: u32) {
            tracing::debug!(target: "librqbit_upnp", "discovered {n} endpoints");
        }
        fn mapped(port: u16) {
            tracing::debug!(target: "librqbit_upnp", local_ip = "192.168.1.5", port, "successfully port forwarded");
        }
        fn ours(n: u32) {
            tracing::warn!(n, "ours");
        }

        let logged = Logged::default();
        let subscriber = tracing_subscriber::registry().with(Repeats::default()).with(logged.clone());
        tracing::subscriber::with_default(subscriber, || {
            for error in ["no route", "no route", "no route", "refused", "refused", "no route"] {
                discovery(error);
            }
            // Another call site keeps its own last line.
            forward("500");
            forward("500");
            // What UPnP found, as often as it finds it: once, and again when it changes.
            for n in [0, 0, 1, 1] {
                found(n);
            }
            mapped(51413);
            mapped(51413);
            // Other targets always pass.
            ours(1);
            ours(1);
        });
        let line = |m: &str| format!("librqbit_upnp message={m};");
        assert_eq!(
            *logged.0.lock().unwrap(),
            vec![
                line("failed to run SSDP/UPNP discovery: no route"),
                line("failed to run SSDP/UPNP discovery: refused"),
                line("failed to run SSDP/UPNP discovery: no route"),
                line("failed to forward port: 500"),
                line("discovered 0 endpoints"),
                line("discovered 1 endpoints"),
                "librqbit_upnp message=successfully port forwarded;local_ip=\"192.168.1.5\";port=51413;".to_string(),
                format!("{} message=ours;n=1;", module_path!()),
                format!("{} message=ours;n=1;", module_path!()),
            ]
        );
    }

    #[test]
    fn the_default_filter_shows_what_upnp_found_and_keeps_the_rest_of_librqbit_quiet() {
        use tracing_subscriber::Layer as _;
        use tracing_subscriber::layer::SubscriberExt;

        /// The targets and levels of the lines that reached the log.
        #[derive(Clone, Default)]
        struct Logged(std::sync::Arc<Mutex<Vec<String>>>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Logged {
            fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
                let meta = event.metadata();
                self.0.lock().unwrap().push(format!("{} {}", meta.level(), meta.target()));
            }
        }

        let logged = Logged::default();
        let filter = tracing_subscriber::EnvFilter::new(DEFAULT_FILTER);
        let subscriber = tracing_subscriber::registry().with(logged.clone().with_filter(filter));
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "librqbit_upnp", "discovered 0 endpoints");
            tracing::trace!(target: "librqbit_upnp", "AddPortMapping response");
            tracing::debug!(target: "librqbit", "a peer");
            tracing::warn!(target: "librqbit", "a torrent");
            tracing::debug!(target: "librqbit_dht", "a node");
        });
        assert_eq!(*logged.0.lock().unwrap(), ["DEBUG librqbit_upnp", "WARN librqbit"]);
    }
}
