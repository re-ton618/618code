//! What the app has in the notification shade: that it stays in touch, with the
//! foreground service that has it do so (`android/java/com/code618/Stay.java`),
//! and what is new in a thread (`Notices.java`). The app's own and not NSH's, which
//! has a single channel for all: here each kind sounds as it should, and the user
//! can turn one of them off in Android's settings.
//!
//! A press on a notification goes the way of NSH's own: its Java opens the app with
//! what NSH's would, and NSH tells the app.

use nsh_android::jni::JNIEnv;
use nsh_android::jni::errors::Result;
use nsh_android::jni::objects::{JClass, JObject, JValue};

use super::{app_class, context};
use crate::device::Stays;
use crate::model::news::Kind;
use crate::remote::wire::Notice;

const STAY: &str = "com.code618.Stay";
const NOTICES: &str = "com.code618.Notices";

pub(crate) fn stay(stays: Option<&Stays>) {
    call(STAY, |env, class| {
        let Some(Stays { title, text }) = stays else {
            return env.call_static_method(class, "end", "()V", &[]).map(drop);
        };
        let title = JObject::from(env.new_string(title)?);
        let text = JObject::from(env.new_string(text)?);
        env.call_static_method(
            class,
            "show",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&context()),
                JValue::Object(&title),
                JValue::Object(&text),
            ],
        )
        .map(drop)
    });
}

/// `name` is what the notification goes by, and what a press on it tells.
pub(crate) fn notify(name: &str, notice: &Notice) {
    let channel = match notice.kind {
        Kind::NeedsYou => "needs-you",
        Kind::Failed => "failed",
        Kind::Finished => "finished",
    };
    call(NOTICES, |env, class| {
        let channel = JObject::from(env.new_string(channel)?);
        let name = JObject::from(env.new_string(name)?);
        let title = JObject::from(env.new_string(&notice.title)?);
        let says = JObject::from(env.new_string(&notice.says)?);
        env.call_static_method(
            class,
            "show",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&context()),
                JValue::Object(&channel),
                JValue::Object(&name),
                JValue::Object(&title),
                JValue::Object(&says),
            ],
        )
        .map(drop)
    });
}

pub(crate) fn take_back(name: &str) {
    call(NOTICES, |env, class| {
        let name = JObject::from(env.new_string(name)?);
        env.call_static_method(
            class,
            "takeBack",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(&context()), JValue::Object(&name)],
        )
        .map(drop)
    });
}

fn call(class: &str, with: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>) -> Result<()>) {
    let called = nsh_android::with_env(|env| {
        let class = app_class(env, class)?;
        with(env, &class)
    });
    if let Err(error) = called {
        log::error!("618code: the notification shade: {error}");
    }
}
