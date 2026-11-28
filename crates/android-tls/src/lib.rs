//! HTTPS on Android: rustls-platform-verifier checks certificates with the
//! phone's own trust store through its Kotlin part (`org.rustls.platformverifier`, kept
//! from its source in `src-tauri/gen/android`), and needs the app's JVM and context
//! first. Without them the first HTTPS answer panics ("Expect rustls-platform-verifier to
//! be initialized"). tao keeps the application context in `ndk_context` when the
//! activity is made, before the app's setup runs.
//!
//! The launcher's core forbids unsafe code; this crate holds the JNI it needs
//! On other systems it does nothing.

/// Gives the verifier the JVM and the application context, once.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub fn init() -> Result<(), String> {
    use jni::JavaVM;
    use jni::objects::JObject;

    let android = ndk_context::android_context();
    if android.vm().is_null() || android.context().is_null() {
        return Err("no Android context".to_owned());
    }
    // SAFETY: tao stores the process's JavaVM pointer, which lives as long as the
    // process, and it is not null (checked above).
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        // SAFETY: tao keeps a global reference to the application context for the life
        // of the process; this wrapper never deletes it, and the verifier makes its own
        // global reference from it.
        let context = unsafe { JObject::from_raw(env, android.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
    .map_err(|error| format!("the certificate verifier did not start: {error}"))
}

/// Nothing to start away from Android.
#[cfg(not(target_os = "android"))]
pub fn init() -> Result<(), String> {
    Ok(())
}
