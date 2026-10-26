//! Android's `ClipboardManager` as Freya's clipboard (copypasta has no
//! Android backend): editor copy / cut / paste and `Clipboard::get` / `set`.

use freya_clipboard::copypasta::ClipboardProvider;
use jni::{
    Env, JValue, jni_sig, jni_str,
    objects::{JObject, JString},
};
use winit::platform::android::activity::AndroidApp;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct AndroidClipboard {
    pub app: AndroidApp,
}

impl ClipboardProvider for AndroidClipboard {
    fn get_contents(&mut self) -> Result<String> {
        self.with_manager(|env, activity, manager| {
            let clip = env
                .call_method(
                    manager,
                    jni_str!("getPrimaryClip"),
                    jni_sig!("()Landroid/content/ClipData;"),
                    &[],
                )?
                .l()?;
            if clip.is_null() {
                return Ok(String::new());
            }
            let item = env
                .call_method(
                    &clip,
                    jni_str!("getItemAt"),
                    jni_sig!("(I)Landroid/content/ClipData$Item;"),
                    &[JValue::Int(0)],
                )?
                .l()?;
            let text = env
                .call_method(
                    &item,
                    jni_str!("coerceToText"),
                    jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                    &[JValue::Object(activity)],
                )?
                .l()?;
            let text = env
                .call_method(
                    &text,
                    jni_str!("toString"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let text = env.cast_local::<JString>(text)?;
            text.try_to_string(env)
        })
    }

    fn set_contents(&mut self, contents: String) -> Result<()> {
        self.with_manager(|env, _, manager| {
            let label = env.new_string("")?;
            let text = env.new_string(contents)?;
            let clip = env
                .call_static_method(
                    jni_str!("android/content/ClipData"),
                    jni_str!("newPlainText"),
                    jni_sig!(
                        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                    ),
                    &[JValue::Object(&label), JValue::Object(&text)],
                )?
                .l()?;
            env.call_method(
                manager,
                jni_str!("setPrimaryClip"),
                jni_sig!("(Landroid/content/ClipData;)V"),
                &[JValue::Object(&clip)],
            )?;
            Ok(())
        })
    }
}

impl AndroidClipboard {
    /// Runs `f` with the activity and its `ClipboardManager`; a Java exception
    /// it leaves is cleared (and reported as the error).
    fn with_manager<T>(
        &self,
        f: impl FnOnce(&mut Env, &JObject, &JObject) -> jni::errors::Result<T>,
    ) -> Result<T> {
        let vm = unsafe { jni::JavaVM::from_raw(self.app.vm_as_ptr() as *mut _) };
        let result = vm.attach_current_thread(|env| {
            let activity = unsafe { JObject::from_raw(env, self.app.activity_as_ptr() as *mut _) };
            let name = env.new_string("clipboard")?;
            let manager = env
                .call_method(
                    &activity,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&name)],
                )?
                .l()?;
            let result = f(env, &activity, &manager);
            if result.is_err() && env.exception_check() {
                env.exception_clear();
            }
            result
        });
        Ok(result?)
    }
}
