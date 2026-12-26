//! Native Shell lifecycle for the desktop Cargo launcher.
//!
//! `nsh run` and `nsh package` generate their own runners from the same
//! `crate::App` root. This module only exists so that `cargo run` starts
//! the app too.

/// The app's id (`nsh.json`'s too).
pub(crate) const APP_ID: &str = "com.code618.app";

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub fn run() -> impl std::process::Termination {
    #[cfg(target_os = "linux")]
    use nsh_platform_linux as platform;
    #[cfg(target_os = "macos")]
    use nsh_platform_macos as platform;
    #[cfg(target_os = "windows")]
    use nsh_platform_windows as platform;

    #[cfg(unix)]
    crate::cli::run_if_asked();
    env_logger::init();
    platform::run_app(
        // The root carries the id too: what the app keeps is under it.
        platform::AppSource::Rust(platform::Root::of::<crate::App>().app_id(APP_ID)),
        platform::AppOptions {
            title: crate::TITLE.to_owned(),
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            app_id: APP_ID.to_owned(),
            // As `nsh.json` has it. Elsewhere the app sees to that itself, by the
            // folder of its data ([`crate::instance`]).
            #[cfg(target_os = "windows")]
            single_instance: true,
            size: crate::shell::DEFAULT_SIZE,
            ..Default::default()
        },
    )
}
