//! Android, for [`crate::device`]: what its Java API gives by itself is asked for
//! here, and what takes classes of the app's own (`android/java`, which
//! `android/build.sh` makes `android/phone.jar` of) in the modules under this: the
//! camera that reads a code ([`scanner`]) and all that is in the notification
//! shade ([`shade`]).
//!
//! What the app warns of is in the system's log under NSH's tag, `nsh`, and so is
//! what the Java logs and why Rust panicked: `scripts/android.sh log`. What a
//! program prints Android drops.

mod scanner;
mod shade;

use nsh_android::jni::JNIEnv;
use nsh_android::jni::errors::Result;
use nsh_android::jni::objects::{JClass, JObject, JString, JValue};
use nsh_android::jni::sys::jobject;

pub(crate) use scanner::{can_scan, scan};
pub(crate) use shade::{notify, stay, take_back};

/// Has the log tell of what panics, and of nothing below a warning: iroh has a
/// line for each packet, all day. Called before the app draws anything.
pub(crate) fn set_up_log() {
    log::set_max_level(log::LevelFilter::Warn);
    std::panic::set_hook(Box::new(|panic| log::error!("618code: {panic}")));
}

pub(crate) fn name() -> String {
    let asked = nsh_android::with_env(|env| {
        let context = context();
        let resolver = env
            .call_method(
                &context,
                "getContentResolver",
                "()Landroid/content/ContentResolver;",
                &[],
            )?
            .l()?;
        let key = JObject::from(env.new_string("device_name")?);
        let given = env
            .call_static_method(
                "android/provider/Settings$Global",
                "getString",
                "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&resolver), JValue::Object(&key)],
            )?
            .l()?;
        let model = env
            .get_static_field("android/os/Build", "MODEL", "Ljava/lang/String;")?
            .l()?;
        Ok([text(env, given)?, text(env, model)?])
    });
    let names = asked.unwrap_or_else(|error| {
        log::warn!("618code: the phone's name is not known: {error}");
        [None, None]
    });
    names
        .into_iter()
        .flatten()
        .find(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Phone".to_owned())
}

/// Also where a link opened the app: Android would end it on Back.
pub(crate) fn leave_screen() {
    let left = nsh_core::prelude::run_on_main_thread(|| {
        nsh_android::with_env(|env| {
            if let Some(activity) = nsh_android::presenting_activity(env)? {
                // Also when it is not the first of its task.
                let any = [JValue::Bool(1)];
                env.call_method(activity.as_obj(), "moveTaskToBack", "(Z)Z", &any)?;
            }
            Ok(())
        })
    });
    nsh_core::prelude::spawn(async move {
        if let Ok(Err(error)) = left.await {
            log::error!("618code: the app stayed on the screen: {error}");
        }
    });
}

/// Whether the system opened the app with `link` only as it reopened it from the
/// recent apps, with what it was started with once: the user followed no link
/// then. True once each time it is reopened, as one they follow after that is
/// theirs.
pub(crate) async fn is_replayed(link: &str) -> bool {
    /// `Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY`.
    const FROM_HISTORY: i32 = 0x0010_0000;
    let link = link.to_owned();
    let asked = nsh_core::prelude::run_on_main_thread(move || {
        nsh_android::with_env(|env| {
            let Some(activity) = nsh_android::presenting_activity(env)? else {
                return Ok(false);
            };
            let intent = env
                .call_method(
                    activity.as_obj(),
                    "getIntent",
                    "()Landroid/content/Intent;",
                    &[],
                )?
                .l()?;
            let flags = env.call_method(&intent, "getFlags", "()I", &[])?.i()?;
            let data = env
                .call_method(&intent, "getDataString", "()Ljava/lang/String;", &[])?
                .l()?;
            if flags & FROM_HISTORY == 0 || text(env, data)? != Some(link) {
                return Ok(false);
            }
            env.call_method(
                &intent,
                "setFlags",
                "(I)Landroid/content/Intent;",
                &[JValue::Int(flags & !FROM_HISTORY)],
            )?;
            Ok(true)
        })
    });
    match asked.await {
        Ok(Ok(replayed)) => replayed,
        Ok(Err(error)) => {
            log::warn!("618code: what the app was opened with is not known: {error}");
            false
        }
        Err(_) => false,
    }
}

/// The application's `Context`.
#[allow(unsafe_code)] // The one place: `Cargo.toml` denies it elsewhere.
fn context<'local>() -> JObject<'local> {
    // SAFETY: NSH sets it before the app's code runs, to a global reference
    // that is never deleted (`nsh_android::context`).
    unsafe { JObject::from_raw(ndk_context::android_context().context() as jobject) }
}

/// The app's own class `name`. Its loader has to be asked: a thread that Rust
/// started finds only the system's classes by name.
fn app_class<'local>(env: &mut JNIEnv<'local>, name: &str) -> Result<JClass<'local>> {
    let loader = env
        .call_method(
            context(),
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        )?
        .l()?;
    let name = JObject::from(env.new_string(name)?);
    let class = env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&name)],
    )?;
    Ok(JClass::from(class.l()?))
}

/// A Java string, unless it is null.
fn text(env: &mut JNIEnv<'_>, of: JObject<'_>) -> Result<Option<String>> {
    if of.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(of))?.into()))
}
