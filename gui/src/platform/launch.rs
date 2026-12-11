//! What launching does that depends on the system, in the order `main` runs it. Each step is a
//! no-op where it has nothing to do.

/// The main window's band has no Windows frame yet (`band::Windows`), and its stubs are reached
/// on the way to the first frame: refuses the launch before the app is built.
pub fn refuse_unsupported() {
    if cfg!(windows) {
        eprintln!("unsupported on Windows: the main window's band (docs/platform-parity.md, Windows gaps)");
        std::process::exit(1);
    }
}

/// Linux: `scripts/install-linux.sh` has the installed GUI write its menu entry, and nothing else:
/// as the only argument, so a harness flag after it is refused, not run past a file written.
pub fn write_entry_if_asked() {
    #[cfg(target_os = "linux")]
    if std::env::args_os().len() == 2 && std::env::args_os().nth(1).is_some_and(|a| a == super::desktop_entry::WRITE_FLAG) {
        super::desktop_entry::write_and_exit();
    }
}

/// What a launch that shows a window does first. False: this launch is done (a running GUI took
/// it over).
///
/// - Linux: a magnet link or a .torrent path in the arguments (`Exec=… %u`, a shell) is written as
///   Rune delivers it, for this process's own launch and for the running GUI a second one hands it to.
/// - Linux: a second launch brings back the running GUI's main window and ends here, before it
///   reads `gui.json` (macOS keeps one process per bundle itself).
/// - Linux: the app menu has Phantom from its first launch, pointing at wherever it runs from. Not
///   for a GUI on another data dir (a test's, an agent's): the entry would start the user's own.
///   Its icon is the App icon's, written as it changes (#564).
pub fn at_launch(headless: bool) -> bool {
    if headless {
        return true;
    }
    #[cfg(target_os = "linux")]
    super::launch_args::rewrite_and_reexec();
    #[cfg(not(target_os = "macos"))]
    if !super::instance::claim() {
        return false;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PHANTOM_DATA_DIR").is_none() {
        super::desktop_entry::at_launch();
        if let Some(home) = super::desktop_entry::data_home() {
            super::dock_icon::install(home);
        }
    }
    true
}

/// macOS: the menu bar's own items and the App icon's AppKit side, before the event loop starts.
/// A headless run has neither.
pub fn install_shell(handle: rune::AppHandle<crate::model::Phantom>, icons: super::app_icon::Icons, headless: bool) {
    #[cfg(target_os = "macos")]
    if !headless {
        super::menu_bar::install(handle);
        super::app_icon::appkit::install(icons);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (handle, icons, headless);
}
