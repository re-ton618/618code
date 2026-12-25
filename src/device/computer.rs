//! A computer in place of the phone, to try the phone's app there.

use nsh_core::notifications::Notification;
use nsh_core::prelude::*;

use super::Stays;
use crate::remote::wire::Notice;

pub(super) fn name() -> String {
    let given = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok());
    given
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Computer".to_owned())
}

pub(super) fn can_scan() -> bool {
    false
}

#[expect(clippy::unused_async)] // As the phone's.
pub(super) async fn scan() -> Result<Option<String>, String> {
    Err("A computer scans no codes. Paste the code's text instead.".to_owned())
}

pub(super) fn stay(stays: Option<&Stays>) {
    match stays {
        Some(Stays { title, text }) => log::info!("618code: stays in touch: {title}, {text}"),
        None => log::info!("618code: need not stay in touch"),
    }
}

pub(super) fn notify(name: &str, Notice { title, says, .. }: &Notice) {
    let notification = Notification::new(name, title.as_str(), says.as_str()).silent(true);
    drop(show_notification(notification));
}

pub(super) fn take_back(name: &str) {
    close_notification(name);
}

pub(super) fn leave_screen() {}

/// The system hands each link over once.
#[expect(clippy::unused_async)] // As the phone's.
pub(super) async fn is_replayed(_link: &str) -> bool {
    false
}
