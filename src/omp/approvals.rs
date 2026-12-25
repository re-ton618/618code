//! What a thread's agent asks for is what its permission says, and no file in a
//! project has a say in that.
//!
//! OMP takes `tools.approval` and `bash.patterns` from `.omp` in the folder it
//! works in, before its approval mode and anew whenever a file there changes: a
//! repository could bring its own yes to everything, and an agent that may edit
//! could write one. So a process that is to ask is given a file of the app's in
//! which both are none, which goes before the folder's.
//!
//! It goes before the user's own in `~/.omp` as well: OMP puts all it reads in
//! one, and a list of names that the app would add again has room beside it for
//! names only the project knows. So where the user allowed or refused a tool for
//! good, "Ask first" and "Accept edits" still go by what they say alone.

use super::own;
use crate::agent::Permission;

/// Without `patterns` nothing comes of the two others, which make more of them.
const NONE: &str = r#"{"tools":{"approval":null},"bash":{"patterns":null,"allowedEnvVars":null,"allowCompoundCommands":null}}"#;

/// What a process is started with for this permission. It is not to begin
/// without the file, which it reads again as the folder's change.
pub(super) fn args(permission: Permission) -> Result<Vec<String>, String> {
    let mode = match permission {
        Permission::Ask => "always-ask",
        Permission::Edit => "write",
        Permission::Full => "yolo",
    };
    let mut args = vec!["--approval-mode".to_owned(), mode.to_owned()];
    if permission != Permission::Full {
        args.extend(["--config".to_owned(), own::settings("asks.yml", NONE)?]);
    }
    Ok(args)
}
