fn main() {
    // Only the desktop app needs Tauri's build step (icons, config, the
    // bundled tools check). The headless CLI (`--no-default-features`)
    // builds without it, on machines with no webview libraries.
    if std::env::var_os("CARGO_FEATURE_GUI").is_some() {
        #[cfg(feature = "gui")]
        tauri_build::build();
    }
}
