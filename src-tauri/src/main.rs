fn main() {
    // `choumai --session-host`: the per-launch helper that hosts a game's process tree.
    if std::env::args().nth(1).as_deref() == Some(choumai_lib::launch::host::ARG) {
        std::process::exit(choumai_lib::launch::host::run());
    }
    // `choumai --steam-watch`: records a Steam game while Choumai may be closed.
    if std::env::args().nth(1).as_deref() == Some(choumai_lib::launch::steam_watch::ARG) {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(choumai_lib::launch::steam_watch::run(&args));
    }
    choumai_lib::run()
}
