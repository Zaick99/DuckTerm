//! I pezzi di iOS che winit non copre: tastiera (anche il suo spazio), appunti, cartelle.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use eframe::egui::{Context, Event, Key, Modifiers};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSSet, NSString, NSValue};
use objc2_ui_kit::{
    NSValueUIGeometryExtensions, UIApplication, UIKey, UIKeyInput, UIKeyModifierFlags, UIKeyboardAppearance, UIKeyboardFrameEndUserInfoKey, UIKeyboardWillChangeFrameNotification, UIPasteboard, UIPress,
    UIPressesEvent, UIResponder, UITextAutocapitalizationType, UITextAutocorrectionType, UITextInputTraits, UITextSmartDashesType, UITextSmartQuotesType, UITextSpellCheckingType, UIView, UIWindow,
};

// Tutto vive sul thread principale, l'unico che può toccare UIKit.
thread_local! {
    static TYPED: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static TALL: Cell<f32> = const { Cell::new(0.0) };
    static CTX: RefCell<Option<Context>> = const { RefCell::new(None) };
    static DESK: RefCell<Option<Retained<Keys>>> = const { RefCell::new(None) };
}

fn push(events: impl IntoIterator<Item = Event>) {
    TYPED.with_borrow_mut(|t| t.extend(events));
    wake();
}

fn wake() {
    CTX.with_borrow(|c| c.iter().for_each(Context::request_repaint));
}

fn stroke(key: Key, modifiers: Modifiers) -> [Event; 2] {
    [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers })
}

define_class!(
    // SAFETY: UIView si può estendere, e questa classe non ha `Drop`.
    /// Riceve ciò che si scrive. Quella di winit perde Invio e lascia le maiuscole automatiche.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DuckKeys"]
    #[ivars = ()]
    struct Keys;

    unsafe impl NSObjectProtocol for Keys {}

    impl Keys {
        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first(&self) -> bool {
            true
        }

        // Una tastiera vera: i tasti che non scrivono, e quelli con Ctrl.
        #[unsafe(method(pressesBegan:withEvent:))]
        fn presses_began(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            let mut mine = false;
            for p in presses.iter() {
                if let Some((k, m)) = p.key(self.mtm()).and_then(|k| special(&k)) {
                    push(stroke(k, m));
                    mine = true;
                }
            }
            if !mine {
                // SAFETY: stessa firma del metodo della classe madre.
                let _: () = unsafe { msg_send![super(self), pressesBegan: presses, withEvent: event] };
            }
        }
    }

    unsafe impl UITextInputTraits for Keys {
        #[unsafe(method(autocapitalizationType))]
        fn capitals(&self) -> UITextAutocapitalizationType {
            UITextAutocapitalizationType::None
        }
        #[unsafe(method(autocorrectionType))]
        fn correction(&self) -> UITextAutocorrectionType {
            UITextAutocorrectionType::No
        }
        #[unsafe(method(spellCheckingType))]
        fn spelling(&self) -> UITextSpellCheckingType {
            UITextSpellCheckingType::No
        }
        #[unsafe(method(smartQuotesType))]
        fn quotes(&self) -> UITextSmartQuotesType {
            UITextSmartQuotesType::No
        }
        #[unsafe(method(smartDashesType))]
        fn dashes(&self) -> UITextSmartDashesType {
            UITextSmartDashesType::No
        }
        // Del colore dell'app, che può non essere quello del telefono.
        #[unsafe(method(keyboardAppearance))]
        fn appearance(&self) -> UIKeyboardAppearance {
            let dark = CTX.with_borrow(|c| c.as_ref().is_some_and(|c| c.theme() == eframe::egui::Theme::Dark));
            if dark { UIKeyboardAppearance::Dark } else { UIKeyboardAppearance::Light }
        }
    }

    unsafe impl UIKeyInput for Keys {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            true
        }
        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let text = text.to_string();
            match text.as_str() {
                "\n" | "\r" => push(stroke(Key::Enter, Modifiers::NONE)),
                "\t" => push(stroke(Key::Tab, Modifiers::NONE)),
                _ => push([Event::Text(text)]),
            }
        }
        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            push(stroke(Key::Backspace, Modifiers::NONE));
        }
    }
);

fn special(k: &UIKey) -> Option<(Key, Modifiers)> {
    let f = k.modifierFlags();
    let has = |x| f.contains(x);
    let cmd = has(UIKeyModifierFlags::Command);
    let m = Modifiers { alt: has(UIKeyModifierFlags::Alternate), ctrl: has(UIKeyModifierFlags::Control), shift: has(UIKeyModifierFlags::Shift), mac_cmd: cmd, command: cmd };
    // I codici sono quelli USB delle tastiere.
    let key = match k.keyCode().0 {
        0x29 => Key::Escape,
        0x2B if m.shift => Key::Tab,
        0x3A => Key::F1,
        0x3B => Key::F2,
        0x3C => Key::F3,
        0x3D => Key::F4,
        0x3E => Key::F5,
        0x3F => Key::F6,
        0x40 => Key::F7,
        0x41 => Key::F8,
        0x42 => Key::F9,
        0x43 => Key::F10,
        0x44 => Key::F11,
        0x45 => Key::F12,
        0x4A => Key::Home,
        0x4B => Key::PageUp,
        0x4C => Key::Delete,
        0x4D => Key::End,
        0x4E => Key::PageDown,
        0x4F => Key::ArrowRight,
        0x50 => Key::ArrowLeft,
        0x51 => Key::ArrowDown,
        0x52 => Key::ArrowUp,
        _ if m.ctrl || cmd => Key::from_name(&k.charactersIgnoringModifiers().to_string().to_uppercase())?,
        _ => return None,
    };
    Some((key, m))
}

/// Se la finestra non si apre, l'app sparisce: il perché resta nel registro del sistema.
struct Notes;

impl log::Log for Notes {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn || m.target().starts_with("eframe") || m.target().starts_with("egui_wgpu")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("{} {}: {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

/// Al chip si chiedono i limiti che ha: quelli predefiniti di wgpu, più alti, non li hanno tutti.
pub fn graphics() -> eframe::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    let setup = WgpuSetupCreateNew {
        device_descriptor: std::sync::Arc::new(|adapter| wgpu::DeviceDescriptor { label: Some("DuckTerm"), required_limits: adapter.limits(), ..Default::default() }),
        ..WgpuSetupCreateNew::without_display_handle()
    };
    eframe::WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}

/// Prima di tutto il resto: i dati nella cartella dell'app, che il backup di iOS conserva.
pub fn init() {
    let _ = log::set_logger(&Notes).map(|()| log::set_max_level(log::LevelFilter::Info));
    if let Some(h) = std::env::var_os("HOME") {
        crate::store::set_dir(std::path::PathBuf::from(h).join("Library/Application Support/DuckTerm"));
    }
}

/// Quando la tastiera sale o scende si ridisegna con lo spazio che resta.
pub fn watch_insets(ctx: Context) {
    CTX.set(Some(ctx));
    let moved = RcBlock::new(|n: NonNull<NSNotification>| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: il sistema passa una notifica valida per la durata della chiamata.
        let info = unsafe { n.as_ref() }.userInfo();
        // SAFETY: costante di UIKit.
        let frame = info.and_then(|i| i.objectForKey(unsafe { UIKeyboardFrameEndUserInfoKey })).and_then(|v| v.downcast::<NSValue>().ok());
        let (Some(frame), Some(w)) = (frame, window(mtm)) else { return };
        // SAFETY: sotto questa chiave UIKit mette sempre un rettangolo.
        let frame: CGRect = unsafe { frame.CGRectValue() };
        TALL.set((w.bounds().size.height - frame.origin.y).max(0.0) as f32);
        wake();
    });
    // SAFETY: il blocco non cattura nulla; l'osservatore resta per tutta la vita dell'app.
    let seen = unsafe { NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(UIKeyboardWillChangeFrameNotification), None, None, &moved) };
    std::mem::forget(seen);
}

#[allow(deprecated)]
fn window(mtm: MainThreadMarker) -> Option<Retained<UIWindow>> {
    UIApplication::sharedApplication(mtm).windows().firstObject()
}

fn keys() -> Option<Retained<Keys>> {
    let mtm = MainThreadMarker::new()?;
    let v = DESK.with_borrow_mut(|d| {
        d.get_or_insert_with(|| {
            let this = Keys::alloc(mtm).set_ivars(());
            // SAFETY: costruttore di UIView, con la sua firma.
            unsafe { msg_send![super(this), initWithFrame: CGRect::ZERO] }
        })
        .clone()
    });
    if v.superview().is_none() {
        window(mtm)?.addSubview(&v);
    }
    Some(v)
}

pub fn show_keyboard() {
    if let Some(k) = keys() {
        k.becomeFirstResponder();
    }
}

pub fn hide_keyboard() {
    if let Some(k) = keys() {
        k.resignFirstResponder();
    }
}

/// La tastiera dell'iPhone non ha un tasto per chiudersi: lo fa un altro tocco sulla console.
pub fn toggle_keyboard() {
    if keys().is_some_and(|k| k.isFirstResponder()) { hide_keyboard() } else { show_keyboard() }
}

/// Ciò che si è scritto dall'ultimo fotogramma.
pub fn typed() -> Vec<Event> {
    TYPED.take()
}

/// Spazio che la tastiera copre in basso, in punti di iOS.
pub fn keyboard() -> f32 {
    TALL.get()
}

pub fn clipboard() -> Option<String> {
    // SAFETY: si chiama solo dal thread principale, quello che disegna.
    unsafe { UIPasteboard::generalPasteboard().string() }.map(|s| s.to_string())
}

pub fn set_clipboard(text: &str) {
    // SAFETY: come sopra.
    unsafe { UIPasteboard::generalPasteboard().setString(Some(&NSString::from_str(text))) };
}
