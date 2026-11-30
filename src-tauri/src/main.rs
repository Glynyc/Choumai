// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `choumai --session-host`: the per-launch helper that hosts a game's process tree.
    if std::env::args().nth(1).as_deref() == Some(choumai_lib::launch::host::ARG) {
        std::process::exit(choumai_lib::launch::host::run());
    }
    choumai_lib::run()
}
