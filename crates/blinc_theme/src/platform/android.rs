//! Android color scheme detection

use crate::theme::ColorScheme;

/// Detect the system color scheme on Android.
///
/// This reads `Configuration.uiMode` of the activity through JNI, so it is right at any time after
/// the activity exists, from any thread. The activity must list `uiMode` in its
/// `android:configChanges`, so that the configuration is refreshed when the user switches between
/// light and dark. It is light when the activity cannot be read.
pub fn detect_color_scheme() -> ColorScheme {
    match is_night() {
        Ok(true) => ColorScheme::Dark,
        Ok(false) => ColorScheme::Light,
        Err(error) => {
            tracing::warn!("Cannot read the Android UI mode: {error:?}");
            ColorScheme::Light
        }
    }
}

/// `Configuration.UI_MODE_NIGHT_MASK`.
const UI_MODE_NIGHT_MASK: i32 = 0x30;
/// `Configuration.UI_MODE_NIGHT_YES`.
const UI_MODE_NIGHT_YES: i32 = 0x20;

fn is_night() -> Result<bool, jni::errors::Error> {
    let context = ndk_context::android_context();
    // Safety: the pointers come from the Android glue, which keeps the VM and the activity
    // alive for the life of the process.
    let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { jni::objects::JObject::from_raw(context.context().cast()) };
    let read = |env: &mut jni::JNIEnv| -> Result<i32, jni::errors::Error> {
        let resources = env
            .call_method(
                &activity,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
        let configuration = env
            .call_method(
                &resources,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
        env.get_field(&configuration, "uiMode", "I")?.i()
    };
    match read(&mut env) {
        Ok(ui_mode) => Ok(ui_mode & UI_MODE_NIGHT_MASK == UI_MODE_NIGHT_YES),
        Err(error) => {
            // A failed call can leave an exception pending, which later calls must not see.
            let _ = env.exception_clear();
            Err(error)
        }
    }
}
