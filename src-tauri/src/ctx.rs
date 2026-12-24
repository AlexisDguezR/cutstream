//! What the pipeline needs from the running app: where its folders are,
//! the shared task/live state, and a way to report progress.
//!
//! In the desktop app that is Tauri's `AppHandle`, unchanged. In the
//! headless CLI (`--no-default-features`, see `cli.rs`) it is a small
//! struct with the same shape, so every pipeline module works in both
//! without knowing which one it is running in. Progress events go to the
//! CLI's callback (printed to stderr) instead of a webview.

#[cfg(feature = "gui")]
pub use tauri::{AppHandle, Emitter, Manager};

#[cfg(not(feature = "gui"))]
pub use headless::AppHandle;

#[cfg(not(feature = "gui"))]
mod headless {
    use serde::Serialize;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use crate::jobs::LiveState;
    use crate::tasks::Tasks;

    /// Called for every progress event the GUI would send to the webview:
    /// the event name and its payload as JSON.
    pub type EventHandler = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

    struct Inner {
        data_dir: PathBuf,
        config_dir: PathBuf,
        video_dir: PathBuf,
        tasks: Tasks,
        live: LiveState,
        on_event: Option<EventHandler>,
    }

    /// The headless stand-in for Tauri's `AppHandle`. Cheap to clone.
    #[derive(Clone)]
    pub struct AppHandle {
        inner: Arc<Inner>,
    }

    impl AppHandle {
        pub fn new(data_dir: PathBuf, config_dir: PathBuf, video_dir: PathBuf) -> Self {
            Self {
                inner: Arc::new(Inner {
                    data_dir,
                    config_dir,
                    video_dir,
                    tasks: Tasks::default(),
                    live: LiveState::default(),
                    on_event: None,
                }),
            }
        }

        /// Report progress events to `handler` instead of dropping them.
        pub fn with_event_handler(mut self, handler: EventHandler) -> Self {
            // Freshly built, so this is the only reference.
            if let Some(inner) = Arc::get_mut(&mut self.inner) {
                inner.on_event = Some(handler);
            }
            self
        }

        pub fn path(&self) -> Paths<'_> {
            Paths(&self.inner)
        }

        pub fn state<T: State>(&self) -> StateRef<'_, T> {
            StateRef(T::get(&self.inner))
        }

        /// Send a progress event to the CLI's handler, if it set one.
        pub fn emit<S: Serialize>(&self, event: &str, payload: S) -> Result<(), String> {
            if let Some(handler) = &self.inner.on_event {
                let value = serde_json::to_value(payload).map_err(|e| e.to_string())?;
                handler(event, value);
            }
            Ok(())
        }

        /// The GUI lets the webview read rendered clips through the asset
        /// protocol; headless there is no webview, so this does nothing.
        pub fn asset_protocol_scope(&self) -> Scope {
            Scope
        }
    }

    /// The app's folders, like Tauri's path resolver.
    pub struct Paths<'a>(&'a Inner);

    impl Paths<'_> {
        pub fn app_data_dir(&self) -> Result<PathBuf, String> {
            Ok(self.0.data_dir.clone())
        }

        pub fn app_config_dir(&self) -> Result<PathBuf, String> {
            Ok(self.0.config_dir.clone())
        }

        pub fn video_dir(&self) -> Result<PathBuf, String> {
            Ok(self.0.video_dir.clone())
        }
    }

    /// Shared state the pipeline reaches through the handle. Only the two
    /// types the GUI registers as Tauri state.
    pub trait State: Sized {
        fn get(inner: &Inner) -> &Self;
    }

    impl State for Tasks {
        fn get(inner: &Inner) -> &Self {
            &inner.tasks
        }
    }

    impl State for LiveState {
        fn get(inner: &Inner) -> &Self {
            &inner.live
        }
    }

    /// A borrowed piece of shared state, like Tauri's `State`.
    pub struct StateRef<'a, T>(&'a T);

    impl<T> std::ops::Deref for StateRef<'_, T> {
        type Target = T;
        fn deref(&self) -> &T {
            self.0
        }
    }

    pub struct Scope;

    impl Scope {
        pub fn allow_directory(&self, _dir: impl AsRef<Path>, _recursive: bool) -> Result<(), String> {
            Ok(())
        }

        pub fn allow_file(&self, _file: impl AsRef<Path>) -> Result<(), String> {
            Ok(())
        }
    }
}
