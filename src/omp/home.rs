//! Where OMP keeps what is its own, by its own rule.

use std::env;
use std::path::{Path, PathBuf};

/// The folder OMP keeps what is of one kind in: the kind that the variable
/// `elsewhere` can give another place (`XDG_CACHE_HOME`, `XDG_DATA_HOME`).
pub(super) fn folder(elsewhere: &str) -> PathBuf {
    folder_in(&env::home_dir().unwrap_or_default(), elsewhere, |name| {
        env::var_os(name).map(|value| value.to_string_lossy().into_owned())
    })
}

/// The same, in the `home` of a user, with the variables that are `set`. It
/// is in OMP's folder there, with a folder in that for each profile but the
/// default one. The default one's may be anywhere. Where it is not, it is
/// under what the system has for that kind, if OMP was given a folder there.
pub(super) fn folder_in(
    home: &Path,
    elsewhere: &str,
    set: impl Fn(&str) -> Option<String>,
) -> PathBuf {
    let set_to = |name: &str| set(name).filter(|value| !value.is_empty());
    let profile = |named: Option<String>| {
        let name = named?.trim().to_owned();
        (!name.is_empty() && name != "default").then_some(name)
    };
    let root = home.join(set_to("PI_CONFIG_DIR").unwrap_or_else(|| ".omp".to_owned()));
    let of = |profile: &Option<String>| match profile {
        Some(name) => root.join("profiles").join(name),
        None => root.clone(),
    };
    // The first one that is set holds, be it to nothing.
    let used = profile(set("OMP_PROFILE").or_else(|| set("PI_PROFILE")));
    if used.is_none()
        && let Some(agent) = set_to("PI_CODING_AGENT_DIR")
    {
        // An OMP in a profile tells this to what it starts, with the profile.
        let agent = std::path::absolute(&agent).unwrap_or_else(|_| agent.into());
        let told = profile(set("PI_PROFILE")).map(|name| of(&Some(name)).join("agent"));
        if Some(&agent) != told.as_ref() && agent != root.join("agent") {
            return agent;
        }
    }
    let system = set_to(elsewhere).map(|folder| Path::new(&folder).join("omp"));
    let system = system.map(|folder| match &used {
        Some(name) => folder.join("profiles").join(name),
        None => folder,
    });
    let system = system.filter(|folder| folder.exists());
    system.unwrap_or_else(|| of(&used).join("agent"))
}
