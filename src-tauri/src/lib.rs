//! CutStream's backend: the pipeline modules, the desktop app's Tauri
//! commands (`gui`, feature `gui`) and the headless CLI (`cli`).

// Headless, the editor-only helpers (facecam finding, channel lists,
// settings screens…) are compiled but unused.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

#[macro_use]
mod i18n;
mod ai;
pub mod cli;
mod ctx;
#[cfg(feature = "gui")]
mod gui;
mod anthropic;
mod captions;
mod channels;
mod cta;
mod download;
mod emoji;
#[cfg(feature = "ai-tracker")]
mod facecam;
mod fonts;
mod home;
mod hook;
mod jobs;
mod keywords;
mod layout;
mod llm;
mod models;
#[cfg(feature = "ai-tracker")]
mod nanotrack;
mod notify;
mod platforms;
mod posts;
mod presets;
mod render;
mod scoring;
mod settings;
mod system;
mod tasks;
mod tracker;
mod transcribe;
mod ytdlp;
mod translate;
mod tools;
#[cfg(feature = "ai-tracker")]
mod track;
mod watermark;


#[cfg(feature = "gui")]
pub use gui::run;
