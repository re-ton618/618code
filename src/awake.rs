//! Keeps the computer from going to sleep. The screen still turns off, and
//! what the user does themselves (closing the lid) still works.
//!
//! On Linux it is a lock of logind's, which systemd's `systemd-inhibit
//! --list` tells of. It is a file: closed, by the app or as its process
//! ends in whichever way, the computer may sleep again. Elsewhere nothing
//! does it yet.

use std::any::Any;

/// Whether there is something here that does it.
pub(crate) const CAN: bool = cfg!(target_os = "linux");

/// What keeps the computer awake; the tests have a stand-in.
pub(crate) trait Awake: Send + Sync {
    /// Keeps it awake until what is returned is dropped. It may take a
    /// moment.
    fn hold(&self) -> Result<Box<dyn Any + Send>, String>;
}

/// The system.
pub(crate) struct Installed;

#[cfg(target_os = "linux")]
impl Awake for Installed {
    fn hold(&self) -> Result<Box<dyn Any + Send>, String> {
        let lock = linux::inhibit().map_err(|error| error.to_string())?;
        Ok(Box::new(lock))
    }
}

#[cfg(not(target_os = "linux"))]
impl Awake for Installed {
    fn hold(&self) -> Result<Box<dyn Any + Send>, String> {
        Err("nothing here keeps the computer awake".to_owned())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::OwnedFd;

    use nsh_platform_linux::gtk4::gio::prelude::*;
    use nsh_platform_linux::gtk4::{gio, glib};

    /// How long logind may take, in milliseconds.
    const ANSWERS: i32 = 5_000;

    /// The lock, which is let go as this is closed.
    pub(super) fn inhibit() -> Result<OwnedFd, glib::Error> {
        // A connection of its own: the one that is shared ends the app as
        // the bus goes. The lock does not need it any more.
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::System, gio::Cancellable::NONE)?;
        let bus = gio::DBusConnection::for_address_sync(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
            gio::Cancellable::NONE,
        )?;
        // What for, who, why, and that it is not only to be put off.
        let what = (
            "sleep",
            crate::TITLE,
            "An agent works, or a phone may connect",
            "block",
        );
        let (_, files) = bus.call_with_unix_fd_list_sync(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "Inhibit",
            Some(&what.to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            ANSWERS,
            gio::UnixFDList::NONE,
            gio::Cancellable::NONE,
        )?;
        match files {
            Some(files) => files.get(0),
            None => Err(glib::Error::new(
                gio::IOErrorEnum::InvalidData,
                "logind gave no lock",
            )),
        }
    }
}
