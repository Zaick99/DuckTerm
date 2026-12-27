//! DuckTerm: terminale, SSH, Telnet e seriale con le connessioni in una cassaforte post-quantum.

#[cfg(target_os = "android")]
mod android;
pub mod app;
pub mod capture;
mod compare;
mod digest;
mod duck;
pub mod files;
mod sight;
mod form;
mod glyphs;
pub mod group;
mod history;
#[cfg(not(target_os = "android"))]
pub mod import;
mod journal;
pub mod keys;
pub mod lang;
mod keep;
mod layout;
pub mod ls;
pub mod model;
pub mod motion;
pub mod probe;
pub mod schemes;
pub mod session;
mod sound;
pub mod sshconfig;
pub mod store;
pub mod term;
mod tint;
mod update;
pub mod vault;
mod view;

/// `open`: la connessione da aprire subito, se il comando ne indica una.
pub fn run(options: eframe::NativeOptions, open: Option<model::Profile>) -> eframe::Result {
    eframe::run_native("DuckTerm", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, open)))))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android::init(&app);
    let mut o = app::options();
    o.android_app = Some(app);
    let _ = run(o, None);
}
