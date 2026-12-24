// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `cutstream clip …` (and --help/--version) runs headless, with no
    // window; anything else opens the desktop app. A build without the
    // `gui` feature is CLI-only and always runs headless.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let headless = cfg!(not(feature = "gui"))
        || matches!(
            args.first().map(String::as_str),
            Some("clip" | "--help" | "-h" | "help" | "--version" | "-V" | "version")
        );
    if headless {
        std::process::exit(cutstream_lib::cli::run(&args));
    }
    #[cfg(feature = "gui")]
    cutstream_lib::run();
}
