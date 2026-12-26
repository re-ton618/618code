//! PowerShell, the shell of the terminals on Windows, and how it tells of its
//! prompts and commands. There nothing else does: the system does not say what
//! runs in a console.

/// Has it tell so with the marks of [`super::screen::Told`], after the user's
/// files. What is told of a prompt and of how the last command ended is before the
/// user's own prompt, which finds `$?` as it was; that one begins is told once its
/// line was read, and which by the title, until it ends or has one of its own. One
/// that was interrupted ends as on Unix. It is without a double quote, which would
/// not get there as it is.
pub(super) const READY: &str = "
$global:__618 = @{ prompt = $function:prompt; reads = $function:PSConsoleHostReadLine }
function global:prompt {
    $ok = $global:?
    $code = if ($ok) { 0 } elseif ($global:LASTEXITCODE) { $global:LASTEXITCODE } else { 1 }
    if ($code -eq -1073741510) { $code = 130 }
    [Console]::Write(('{0}]133;D;{1}{2}' -f [char]27, $code, [char]7))
    if ($null -ne $global:__618.title) { [Console]::Title = $global:__618.title }
    if (-not $ok) { Write-Error 'failed' -ErrorAction Ignore }
    & $global:__618.prompt
}
if ($global:__618.reads) {
    function global:PSConsoleHostReadLine {
        $line = [string](& $global:__618.reads)
        $global:__618.title = [Console]::Title
        [Console]::Title = $line.Trim().Split([char]10)[0]
        [Console]::Write(('{0}]133;C{1}' -f [char]27, [char]7))
        $line
    }
}";

#[cfg(all(test, windows))]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Instant;

    use super::super::screen::Screen;
    use super::super::*;

    struct Terminal {
        shell: Arc<dyn Shell>,
        output: Arc<Output>,
        screen: Rc<RefCell<Screen>>,
    }

    impl Terminal {
        fn new() -> Self {
            let size = TerminalSize::new(100, 24);
            let output = Output::new(|| {});
            let folder = std::env::temp_dir();
            let shell = Installed.start(folder.to_str().unwrap(), size, output.clone(), true);
            Self {
                shell: shell.unwrap(),
                output,
                screen: Screen::new(size),
            }
        }

        fn types(&self, line: &str) {
            self.shell.write(format!("{line}\r").into_bytes());
        }

        /// Takes in what it writes until `is` so, and tells how a command ended by
        /// then.
        fn until(&self, what: &str, is: impl Fn(&Screen) -> bool) -> Option<i32> {
            let began = Instant::now();
            loop {
                let told = self.screen.borrow_mut().feed(&self.output.take(READ).bytes);
                self.shell.write(told.reply);
                if told.ended.is_some() || is(&self.screen.borrow()) {
                    return told.ended;
                }
                let last = self.screen.borrow().last_line();
                assert!(began.elapsed() < Duration::from_secs(60), "{what}: {last}");
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn ended(&self, what: &str) -> i32 {
            self.until(what, |_| false).unwrap()
        }
    }

    /// Whether a `ping` runs that was started `with` this.
    fn pings(with: &str) -> bool {
        let asks = format!(
            "@(Get-CimInstance Win32_Process | Where-Object {{ $_.Name -eq 'PING.EXE' -and \
             $_.CommandLine -like '*{with}*' }}).Count"
        );
        let found = crate::programs::command("powershell")
            .args(["-NoProfile", "-Command", &asks])
            .output()
            .unwrap();
        String::from_utf8_lossy(&found.stdout).trim() != "0"
    }

    #[test]
    fn it_tells_of_its_commands_and_ends_with_all_that_runs_in_it() {
        let terminal = Terminal::new();
        assert!(tells_of_prompts(terminal.shell.name()));
        terminal.until("it prompts", Screen::has_prompted);
        assert!(!terminal.screen.borrow().is_in_command());
        for (line, code) in [
            ("cmd /c exit 7", 7),
            ("cmd /c exit 0", 0),
            ("cmd /c exit -1073741819", -1_073_741_819),
            ("$null = 1", 0),
        ] {
            terminal.types(line);
            assert_eq!(terminal.ended(line), code, "{line}");
        }
        terminal.types("ping -n 618 127.0.0.1");
        terminal.until("it runs", Screen::is_in_command);
        terminal.until("it says so", |screen| {
            screen.last_line().contains("127.0.0.1")
        });
        thread::sleep(Duration::from_secs(1));
        terminal.shell.write(vec![3]);
        assert_ne!(terminal.ended("it was interrupted"), 0);

        terminal.types("ping -n 619 127.0.0.1");
        terminal.until("it runs again", Screen::is_in_command);
        terminal.until("ping is there", |_| pings("619"));
        terminal.output.close();
        terminal.shell.end();
        let began = Instant::now();
        while pings("619") {
            assert!(began.elapsed() < Duration::from_secs(10), "it goes on");
        }
    }
}
