//! DuckTerm: terminale, SSH, Telnet e seriale con le connessioni in una cassaforte post-quantum.

pub mod agents;
#[cfg(target_os = "android")]
#[path = "android.rs"]
mod handset;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod handset;
pub mod app;
pub mod bundle;
mod clock;
mod risk;
pub mod capture;
mod compare;
mod digest;
mod duck;
mod peek;
pub mod files;
mod sight;
mod form;
mod glyphs;
pub mod group;
mod history;
#[cfg(not(handheld))]
pub mod import;
mod journal;
pub mod keys;
pub mod lang;
mod keep;
mod layout;
pub mod ls;
pub mod model;
pub mod opened;
pub mod motion;
pub mod probe;
pub mod schemes;
pub mod session;
#[cfg(windows)]
pub mod setup;
mod sound;
pub mod sshconfig;
pub mod stay;
pub mod store;
pub mod term;
mod tint;
mod trash;
mod update;
pub mod vault;
mod view;

/// Prima di leggere qualunque file.
#[cfg(target_os = "ios")]
pub fn ready() {
    handset::init();
}

/// `open`: la connessione da aprire subito, se il comando ne indica una.
pub fn run(options: eframe::NativeOptions, open: Option<model::Profile>) -> eframe::Result {
    eframe::run_native("DuckTerm", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, open)))))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    handset::init(&app);
    let mut o = app::options();
    o.android_app = Some(app);
    let _ = run(o, None);
}
