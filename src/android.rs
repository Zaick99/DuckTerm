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

pub fn show_keyboard() {
    if let Some(a) = APP.get() {
        a.show_soft_input(false);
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

fn with_manager<R>(f: impl FnOnce(&mut jni::Env, &JObject, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    let app = APP.get()?;
    // SAFETY: i puntatori li fornisce l'attività e restano validi finché il processo è vivo.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<R> {
        let raw = app.activity_as_ptr().cast();
        // SAFETY: riferimento globale dell'attività, di cui non si prende possesso.
        let act = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        let name = env.new_string("clipboard")?;
        let cm = env
            .call_method(&*act, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[(&name).into()])?
            .l()?;
        let r = f(env, &act, &cm);
        if r.is_err() {
            env.exception_clear();
        }
        r
    })
    .ok()
}
