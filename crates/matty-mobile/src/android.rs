//! What Android needs before the app can use HTTPS.

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::JObject;

/// Lets the phone's own certificate check decide which servers to trust. It is
/// Java code, which the network library can only call with the app's context.
/// `MainActivity.kt` calls this before anything connects.
#[allow(unsafe_code, reason = "Java finds it by its name")]
#[jni::jni_mangle("dev.karyalabs.matty.MainActivity")]
pub fn prepare_https<'a>(mut env: EnvUnowned<'a>, _activity: JObject<'a>, context: JObject<'a>) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<ThrowRuntimeExAndDefault>();
}
