//! The camera that reads a code: a page of its own over the app's, in Java
//! (`android/java/com/code618/ScanActivity.java`), started for what it answers.

use std::pin::Pin;

use nsh_android::activity::{self, ActivityError, ActivityResult};
use nsh_android::jni::objects::{JObject, JValue};

use super::{app_class, context, text};

const CLASS: &str = "com.code618.ScanActivity";
/// What it answers with, beside `RESULT_OK` and `RESULT_CANCELED`: that there is
/// no camera to look through.
const NO_CAMERA: i32 = 1;
/// Where its answer has the text of the code, or why there is none.
const TEXT: &str = "text";

type Answer = Pin<Box<dyn Future<Output = Result<ActivityResult, ActivityError>>>>;

/// A phone without a camera is told so there.
pub(crate) fn can_scan() -> bool {
    true
}

pub(crate) async fn scan() -> Result<Option<String>, String> {
    let failed = |error: &dyn std::fmt::Display| {
        log::error!("618code: no code was scanned: {error}");
        "The camera could not be opened. Try it again, or paste the code's text.".to_owned()
    };
    let started = nsh_android::with_env(|env| {
        let class = app_class(env, CLASS)?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Landroid/content/Context;Ljava/lang/Class;)V",
            &[JValue::Object(&context()), JValue::Object(&class)],
        )?;
        // What it gives keeps nothing of the two, but its type has it so.
        let answer: Answer = Box::pin(activity::start_for_result(env, &intent));
        Ok(answer)
    });
    let answer = started
        .map_err(|error| failed(&error))?
        .await
        .map_err(|error| failed(&error))?;
    let Some(data) = answer.data else {
        return Ok(None);
    };
    let said = nsh_android::with_env(|env| {
        let name = JObject::from(env.new_string(TEXT)?);
        let said = env
            .call_method(
                data.as_obj(),
                "getStringExtra",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        text(env, said)
    });
    let said = said.map_err(|error| failed(&error))?;
    match answer.code {
        activity::RESULT_OK => Ok(said),
        NO_CAMERA => Err(said.unwrap_or_else(|| failed(&"it did not say why"))),
        _ => Ok(None),
    }
}
