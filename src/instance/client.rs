//! Asking the app that has a data folder, from another process.

use std::io;
use std::path::Path;
use std::time::Instant;

use serde::de::DeserializeOwned;

use super::said::{Refusal, Request};

/// Why there is no answer.
#[derive(Debug)]
pub(crate) enum Failed {
    /// No app has the folder.
    NotRunning,
    /// One has it that does not answer in time.
    Hangs,
    /// It ended before it answered, and took nothing in.
    Ended,
    Refused(Refusal),
    Other(io::Error),
}

/// Asks the app that has the data folder, and waits until it did that.
#[cfg(unix)]
pub(crate) fn ask<T: DeserializeOwned>(data: &Path, request: &Request) -> Result<T, Failed> {
    unix::Asked::new(data, request)?.answer()
}

/// The same of what takes its time: none where it was not done by `until`. It
/// looks now and then whether the app is well.
#[cfg(unix)]
pub(crate) fn wait<T: DeserializeOwned>(
    data: &Path,
    request: &Request,
    until: Option<Instant>,
) -> Result<Option<T>, Failed> {
    let mut asked = unix::Asked::new(data, request)?;
    while !asked.is_answered(until)? {
        if until.is_some_and(|until| until <= Instant::now()) {
            return Ok(None);
        }
        let well = Request::Status { thread: None };
        let _: serde::de::IgnoredAny = ask(data, &well)?;
    }
    asked.answer().map(Some)
}

#[cfg(not(unix))]
pub(crate) fn ask<T: DeserializeOwned>(_: &Path, _: &Request) -> Result<T, Failed> {
    Err(Failed::Other(io::ErrorKind::Unsupported.into()))
}

#[cfg(not(unix))]
pub(crate) fn wait<T: DeserializeOwned>(
    _: &Path,
    _: &Request,
    _: Option<Instant>,
) -> Result<Option<T>, Failed> {
    Err(Failed::Other(io::ErrorKind::Unsupported.into()))
}

#[cfg(unix)]
mod unix {
    use std::fs::{File, TryLockError};
    use std::io::BufRead;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use super::super::{ANSWERS, FOLDER, LOCK, LONGEST, SOCKET, read_line, said::Answer};
    use super::*;

    /// How often it is looked whether an app that takes its time is well.
    const LOOKS: Duration = Duration::from_secs(10);
    /// The shortest a system lets one wait.
    const LEAST: Duration = Duration::from_millis(1);

    /// A request whose answer is on its way.
    pub(super) struct Asked(io::BufReader<UnixStream>);

    impl Asked {
        pub(super) fn new(data: &Path, request: &Request) -> Result<Self, Failed> {
            let folder = data.join(FOLDER);
            let stream = match UnixStream::connect(folder.join(SOCKET)) {
                Ok(stream) => stream,
                Err(error) => return Err(why_not(&folder, error)),
            };
            stream
                .set_write_timeout(Some(ANSWERS))
                .map_err(Failed::Other)?;
            let line = serde_json::to_vec(request).map_err(|of| Failed::Other(of.into()))?;
            if line.len() as u64 >= LONGEST {
                let error = "That is longer than a message can be.";
                return Err(Failed::Refused(Refusal::new(Default::default(), error)));
            }
            super::super::write_line(&stream, line).map_err(failed)?;
            Ok(Self(io::BufReader::new(stream)))
        }

        /// Whether the answer began to come, by `until` or before it is time
        /// to look.
        pub(super) fn is_answered(&mut self, until: Option<Instant>) -> Result<bool, Failed> {
            let left = |until: Instant| until.saturating_duration_since(Instant::now());
            let patience = until.map_or(LOOKS, |until| left(until).clamp(LEAST, LOOKS));
            self.patient(patience)?;
            match self.0.fill_buf() {
                Ok(_) => Ok(true),
                Err(error) if is_late(&error) => Ok(false),
                Err(error) => Err(failed(error)),
            }
        }

        pub(super) fn answer<T: DeserializeOwned>(mut self) -> Result<T, Failed> {
            self.patient(ANSWERS)?;
            let line = read_line(&mut self.0).map_err(failed)?;
            if !line.ends_with('\n') {
                return Err(Failed::Ended);
            }
            let answer: Answer =
                serde_json::from_str(&line).map_err(|of| Failed::Other(of.into()))?;
            answer.read().map_err(Failed::Refused)
        }

        fn patient(&self, patience: Duration) -> Result<(), Failed> {
            let set = self.0.get_ref().set_read_timeout(Some(patience));
            set.map_err(Failed::Other)
        }
    }

    fn is_late(error: &io::Error) -> bool {
        use io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
        matches!(error.kind(), WouldBlock | TimedOut | Interrupted)
    }

    fn failed(error: io::Error) -> Failed {
        use io::ErrorKind::{BrokenPipe, ConnectionReset};
        match error.kind() {
            _ if is_late(&error) => Failed::Hangs,
            BrokenPipe | ConnectionReset => Failed::Ended,
            _ => Failed::Other(error),
        }
    }

    /// Why nobody is at the socket: the lock tells whether an app runs.
    fn why_not(folder: &Path, error: io::Error) -> Failed {
        use io::ErrorKind::{ConnectionRefused, NotFound};
        if !matches!(error.kind(), ConnectionRefused | NotFound) {
            return Failed::Other(error);
        }
        // Shared: several that ask at once are not in each other's way.
        let lock = File::open(folder.join(LOCK)).map(|lock| lock.try_lock_shared());
        match lock {
            Ok(Err(TryLockError::WouldBlock)) => Failed::Hangs,
            _ => Failed::NotRunning,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::File;
    use std::time::Duration;

    use serde::de::IgnoredAny;

    use super::super::said::{One, Whole, Why};
    use super::super::{Calls, FOLDER, LOCK, listen};
    use super::*;
    use crate::testing::Folder;

    const WAIT: Request = Request::Wait { thread: 5 };
    const LONG: Duration = Duration::from_secs(10);
    const WELL: Whole = Whole {
        threads: 1,
        running: 1,
        needs_user: 0,
        window: true,
    };

    /// An app with that data folder, as far as it can be asked.
    fn app(data: &Path) -> Calls {
        let (tell, calls) = tokio::sync::mpsc::unbounded_channel();
        listen(data, tell).unwrap();
        calls
    }

    #[test]
    fn it_tells_no_app_from_one_that_hangs_and_from_one_that_ends() {
        let data = Folder::new("client", &[]);
        let ask = || client(&data);
        assert!(matches!(ask(), Err(Failed::NotRunning)));
        assert!(!data.exists());

        std::fs::create_dir_all(data.join(FOLDER)).unwrap();
        let mut calls = app(&data);
        let ends = std::thread::spawn(move || drop(calls.blocking_recv()));
        assert!(matches!(ask(), Err(Failed::Ended)));
        ends.join().unwrap();

        // What a crash leaves: the socket is there, and nobody at it.
        let left = data.join("left");
        std::fs::create_dir_all(left.join(FOLDER)).unwrap();
        let socket = left.join(FOLDER).join(super::super::SOCKET);
        drop(std::os::unix::net::UnixListener::bind(socket).unwrap());
        // Another test may start a process now, which has a copy of the
        // socket for a moment.
        let began = Instant::now();
        while !matches!(client(&left), Err(Failed::NotRunning)) {
            assert!(began.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        }
        let lock = File::create(left.join(FOLDER).join(LOCK)).unwrap();
        lock.lock().unwrap();
        assert!(matches!(client(&left), Err(Failed::Hangs)));
    }

    fn client(data: &Path) -> Result<IgnoredAny, Failed> {
        ask(data, &Request::Status { thread: None })
    }

    #[test]
    fn a_wait_ends_with_its_time_or_with_the_app_and_leaves_nobody_behind() {
        let data = Folder::new("client-waits", &[]);
        std::fs::create_dir_all(data.join(FOLDER)).unwrap();
        let mut calls = app(&data);
        let until = Some(Instant::now() + Duration::from_millis(50));
        let waited = wait::<One>(&data, &WAIT, until);
        assert!(matches!(waited, Ok(None)));
        let call = calls.blocking_recv().unwrap();
        assert_eq!(call.request, WAIT);
        // Another test may start a process now, which has a copy of the
        // socket for a moment.
        while !call.has_left() {
            assert!(until.is_some_and(|until| until.elapsed() < LONG));
            std::thread::sleep(Duration::from_millis(1));
        }

        let ends = std::thread::spawn(move || {
            let call = calls.blocking_recv().unwrap();
            assert!(!call.has_left());
        });
        let waited = wait::<One>(&data, &WAIT, None);
        assert!(matches!(waited, Err(Failed::Ended)));
        ends.join().unwrap();
    }

    #[test]
    fn what_is_told_and_refused_comes_as_it_is() {
        let data = Folder::new("client-told", &[]);
        std::fs::create_dir_all(data.join(FOLDER)).unwrap();
        let mut calls = app(&data);
        let answers = std::thread::spawn(move || {
            calls.blocking_recv().unwrap().answer(Ok(WELL));
            let refusal = Refusal::new(Why::NeedsUser, "It waits.");
            let refused = Err::<(), _>(refusal);
            calls.blocking_recv().unwrap().answer(refused);
            let much = "a".repeat(super::super::LONGEST as usize);
            calls.blocking_recv().unwrap().answer(Ok(much));
        });
        let status = Request::Status { thread: None };
        assert_eq!(ask::<Whole>(&data, &status).unwrap(), WELL);
        for (why, error) in [
            (Why::NeedsUser, "It waits."),
            (Why::Refused, "There is too much to tell."),
        ] {
            let Err(Failed::Refused(refusal)) = ask::<String>(&data, &status) else {
                panic!("it is refused");
            };
            assert_eq!(refusal, Refusal::new(why, error));
        }
        answers.join().unwrap();
        let text = "\u{1}".repeat(super::super::LONGEST as usize / 6);
        let long = Request::Send {
            thread: "5".to_owned(),
            text,
            way: None,
        };
        assert!(matches!(ask::<One>(&data, &long), Err(Failed::Refused(_))));
    }
}
