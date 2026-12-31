//! I pezzi di Android che winit non copre: appunti, tastiera, bordi dello schermo.

use std::sync::OnceLock;

use jni::objects::{JObject, JString};
use jni::{JavaVM, jni_sig, jni_str};
use winit::platform::android::activity::AndroidApp;

static APP: OnceLock<AndroidApp> = OnceLock::new();

pub fn init(app: &AndroidApp) {
    let _ = APP.set(app.clone());
    if let Some(d) = app.internal_data_path() {
        // La shell locale pretende HOME e USER, che un'app non riceve.
        // SAFETY: è la prima cosa che fa il thread principale, prima di crearne altri.
        unsafe {
            std::env::set_var("HOME", &d);
            std::env::set_var("USER", "android");
            std::env::set_var("SHELL", "/system/bin/sh");
            std::env::set_var("TMPDIR", &d);
        }
        crate::store::set_dir(d.join("DuckTerm"));
    }
}

/// Il sistema non avvisa quando la tastiera sale o scende, e l'app ferma non si ridisegna: lo si
/// guarda, spesso finché è aperta e poco quando non lo è.
pub fn watch_insets(ctx: eframe::egui::Context) {
    let _ = std::thread::Builder::new().name("duck-bordi".into()).spawn(move || {
        let (mut last, mut full) = (None, 0);
        loop {
            let Some(a) = APP.get() else { return };
            let r = a.content_rect();
            let now = (r.top, r.bottom);
            full = full.max(r.bottom);
            if last != Some(now) {
                last = Some(now);
                ctx.request_repaint();
            }
            std::thread::sleep(std::time::Duration::from_millis(if r.bottom < full { 60 } else { 120 }));
        }
    });
}

/// Come il tasto Home: le connessioni restano in piedi.
pub fn to_back() {
    with_manager(|env, act, _| {
        env.call_method(act, jni_str!("moveTaskToBack"), jni_sig!("(Z)Z"), &[true.into()])?;
        Ok(())
    });
}

pub fn show_keyboard() {
    if let Some(a) = APP.get() {
        a.show_soft_input(false);
    }
}

/// Winit la chiude solo se si è aperta da sé, e da qui la si apre anche a mano.
pub fn hide_keyboard() {
    if let Some(a) = APP.get() {
        a.hide_soft_input(false);
    }
}

/// Spazio coperto in alto (barra di stato) e in basso (navigazione, tastiera), in punti.
pub fn insets(height: f32, ppp: f32) -> (f32, f32) {
    let Some(a) = APP.get() else { return (0.0, 0.0) };
    let r = a.content_rect();
    if r.bottom <= r.top {
        return (0.0, 0.0);
    }
    ((r.top as f32 / ppp).clamp(0.0, height / 2.0), (height - r.bottom as f32 / ppp).clamp(0.0, height * 0.8))
}

/// Il testo negli appunti del sistema.
pub fn clipboard() -> Option<String> {
    with_manager(|env, act, cm| {
        let clip = env.call_method(cm, jni_str!("getPrimaryClip"), jni_sig!("()Landroid/content/ClipData;"), &[])?.l()?;
        if clip.is_null() {
            return Ok(None);
        }
        let item = env.call_method(&clip, jni_str!("getItemAt"), jni_sig!("(I)Landroid/content/ClipData$Item;"), &[0.into()])?.l()?;
        let text = env
            .call_method(&item, jni_str!("coerceToText"), jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"), &[act.into()])?
            .l()?;
        let s = env.call_method(&text, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let s = env.cast_local::<JString>(s)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}

pub fn set_clipboard(text: &str) {
    with_manager(|env, _, cm| {
        let label = env.new_string("DuckTerm")?;
        let text = env.new_string(text)?;
        let clip = env
            .call_static_method(
                jni_str!("android/content/ClipData"),
                jni_str!("newPlainText"),
                jni_sig!("(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"),
                &[(&label).into(), (&text).into()],
            )?
            .l()?;
        env.call_method(cm, jni_str!("setPrimaryClip"), jni_sig!("(Landroid/content/ClipData;)V"), &[(&clip).into()])?;
        Ok(())
    });
}

/// Chiamare solo dal worker: il selettore di sistema può rimanere aperto a lungo.
pub struct Document(String);

impl Document {
    pub fn pick(create: bool) -> Result<Option<Self>, String> {
        with_activity(|env, act| {
            let uri = env.call_method(act, jni_str!("pickDocument"), jni_sig!("(Z)Ljava/lang/String;"), &[create.into()])?.l()?;
            if uri.is_null() {
                return Ok(None);
            }
            let uri = env.cast_local::<JString>(uri)?;
            Ok(Some(Self(uri.try_to_string(env)?)))
        })
        .ok_or_else(|| crate::lang::tr("Selettore documenti non disponibile").into())
    }

    pub fn open(&self, write: bool) -> std::io::Result<std::fs::File> {
        use std::os::fd::FromRawFd;
        let fd = with_activity(|env, act| {
            let uri = env.new_string(&self.0)?;
            env.call_method(act, jni_str!("openDocument"), jni_sig!("(Ljava/lang/String;Z)I"), &[(&uri).into(), write.into()])?.i()
        })
        .filter(|fd| *fd >= 0)
        .ok_or_else(|| std::io::Error::other(crate::lang::tr("Documento non accessibile")))?;
        // SAFETY: openDocument trasferisce un nuovo fd con detachFd(), una volta sola.
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }
}

/// Installa sopra a questa la versione in `apk`, già controllata. Riuscendo, il sistema chiude l'app: se torna,
/// o si è rinunciato (`Ok`) o qualcosa l'ha impedito. Chiamare solo da un thread suo: aspetta la conferma.
pub fn install(apk: &std::path::Path) -> Result<(), String> {
    let why = with_activity(|env, act| {
        let path = env.new_string(apk.to_string_lossy())?;
        let why = env.call_method(act, jni_str!("installUpdate"), jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[(&path).into()])?.l()?;
        if why.is_null() {
            return Ok(None);
        }
        let why = env.cast_local::<JString>(why)?;
        Ok(Some(why.try_to_string(env)?))
    });
    match why {
        Some(None) => Ok(()),
        Some(Some(e)) if !e.is_empty() => Err(e),
        _ => Err(crate::lang::tr("Android non ha installato la versione nuova").into()),
    }
}

fn with_manager<R>(f: impl FnOnce(&mut jni::Env, &JObject, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    with_activity(|env, act| {
        let name = env.new_string("clipboard")?;
        let cm = env.call_method(act, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[(&name).into()])?.l()?;
        f(env, act, &cm)
    })
}

fn with_activity<R>(f: impl FnOnce(&mut jni::Env, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    let app = APP.get()?;
    // SAFETY: i puntatori li fornisce l'attività e restano validi finché il processo è vivo.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<R> {
        let raw = app.activity_as_ptr().cast();
        // SAFETY: riferimento globale dell'attività, di cui non si prende possesso.
        let act = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        let r = f(env, &act);
        if r.is_err() {
            env.exception_clear();
        }
        r
    })
    .ok()
}
