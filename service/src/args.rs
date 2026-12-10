//! `phantom-service` takes no arguments: the GUI and `phantom` start it with none, and it
//! would otherwise start (or replace) a service on whatever data dir the environment names for any
//! argument at all, `--help` and a mistyped flag included.

use std::ffi::OsString;

/// What to do instead of starting the service.
#[derive(Debug, PartialEq, Eq)]
pub enum Instead {
    /// Print this to stdout, exit 0.
    Usage(String),
    /// Print this to stderr, exit 2.
    Refuse(String),
}

/// `None` when `args` (without the program's name) is empty: start the service.
pub fn instead(args: impl IntoIterator<Item = OsString>) -> Option<Instead> {
    let args: Vec<String> = args.into_iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let first = args.first()?;
    Some(match first.as_str() {
        "--help" | "-h" => Instead::Usage(USAGE.to_owned()),
        other => Instead::Refuse(format!("phantom-service: unexpected argument {other:?}\n{USAGE}")),
    })
}

const USAGE: &str = "usage: phantom-service\nIt takes no arguments: the Phantom app and `phantom` start it.\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_starts_the_service() {
        assert_eq!(instead(os(&[])), None);
    }

    #[test]
    fn help_prints_the_usage_and_starts_nothing() {
        for flag in ["--help", "-h"] {
            assert_eq!(instead(os(&[flag])), Some(Instead::Usage(USAGE.to_owned())));
        }
        assert!(matches!(instead(os(&["--help", "--bogus"])), Some(Instead::Usage(_))));
    }

    #[test]
    fn any_other_argument_is_refused_by_name() {
        for args in [&["--version"][..], &["-V"], &["--bogus"], &["x"], &["--agent"], &["--snap=a.png"], &["--"], &[""], &["a", "--help"]] {
            let Some(Instead::Refuse(said)) = instead(os(args)) else { panic!("{args:?} isn't refused") };
            assert!(said.contains(&format!("{:?}", args[0])), "{said}");
        }
    }
}
