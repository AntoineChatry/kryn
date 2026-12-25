//! Runs a program with everything it starts under control (docs/DESIGN.md §4.7).
//!
//! The processes are put in a Windows job object: they end together when the program
//! ends, when the user stops, at the time limit, or if Kryn itself ends. This is a
//! way to stop them, not isolation: they have the user's rights.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

pub(crate) use imp::Job;

/// Bytes of output kept: the beginning, and the end where errors usually are.
const HEAD: usize = 6 * 1024;
const TAIL: usize = 14 * 1024;
/// How often the output in progress is reported.
const LIVE: Duration = Duration::from_millis(200);
/// Time left to the processes to disappear once ended, and to the output to be read.
pub(crate) const GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Exited(i32),
    TimedOut,
    Stopped,
}

#[derive(Debug)]
pub struct Outcome {
    pub end: End,
    pub duration: Duration,
    /// Standard output and errors, in the order they were written.
    pub output: String,
}

/// Blocking. `live` gets the whole output kept so far, each time it has changed.
pub fn run(
    program: &Path,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    stop: &CancellationToken,
    live: &dyn Fn(String),
) -> io::Result<Outcome> {
    run_with::<&str, &str>(program, args, cwd, &[], timeout, stop, live)
}

/// `run`, with these variables added.
pub fn run_with<K: AsRef<OsStr>, V: AsRef<OsStr>>(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(K, V)],
    timeout: Duration,
    stop: &CancellationToken,
    live: &dyn Fn(String),
) -> io::Result<Outcome> {
    let (reader, writer) = io::pipe()?;
    let mut cmd = Command::new(program);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(writer.try_clone()?).stderr(writer);
    safe_environment(&mut cmd);
    cmd.envs(env.iter().map(|(k, v)| (k, v)));
    let job = Job::new()?;
    let start = Instant::now();
    let mut child = job.spawn(&mut cmd)?;
    // Holds the writing end of the pipe: reading would never end.
    drop(cmd);

    let output = Arc::new(Mutex::new(Output::default()));
    let (done, read) = mpsc::channel::<()>();
    let written = output.clone();
    std::thread::spawn(move || {
        let _done = done;
        collect(reader, &written);
    });
    let text = |only_if_changed: bool| {
        let mut o = output.lock().unwrap_or_else(|e| e.into_inner());
        let changed = std::mem::take(&mut o.changed);
        (changed || !only_if_changed).then(|| o.text())
    };

    let mut shown = start;
    let end = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(End::Exited(status.code().unwrap_or(-1))),
            Err(e) => break Err(e),
            Ok(None) if stop.is_cancelled() => break Ok(End::Stopped),
            Ok(None) if start.elapsed() >= timeout => break Ok(End::TimedOut),
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
        }
        if shown.elapsed() >= LIVE {
            shown = Instant::now();
            if let Some(t) = text(true) {
                live(t);
            }
        }
    };
    let duration = start.elapsed();
    // Also ends what the program left in the background.
    job.end(GRACE);
    // A process out of the job (started by a service) could keep the pipe open.
    let _ = read.recv_timeout(GRACE);
    Ok(Outcome { end: end?, duration, output: text(false).unwrap_or_default() })
}

/// Environment of the programs Kryn starts: that of the user, without what looks secret.
pub(crate) fn safe_environment(cmd: &mut Command) {
    for (name, value) in std::env::vars_os() {
        if is_secret_variable(&name.to_string_lossy(), &value.to_string_lossy()) {
            cmd.env_remove(name);
        }
    }
    // Many installed tools are batch files that call "node" or "python": without this, cmd
    // would first run the file of that name in the current folder, which the user never saw.
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    // Python writes in the encoding of the system when its output is not a console, and
    // fails on the characters it does not have.
    if std::env::var_os("PYTHONIOENCODING").is_none() {
        cmd.env("PYTHONIOENCODING", "utf-8");
    }
}

/// Blocking: returns at the end of `from`.
pub(crate) fn collect(mut from: impl Read, to: &Mutex<Output>) {
    let mut buf = [0; 8192];
    while let Ok(n @ 1..) = from.read(&mut buf) {
        let Ok(mut o) = to.lock() else { return };
        o.push(&buf[..n]);
    }
}

/// Variables that commands do not get: the usual names of keys and passwords, addresses
/// with a user or a key, and connection strings with a password.
pub(crate) fn is_secret_variable(name: &str, value: &str) -> bool {
    const WORDS: &[&str] = &["KEY", "KEYS", "PASS", "PAT", "PWD"];
    const PARTS: &[&str] = &["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "CREDENTIAL", "APIKEY"];
    let name = name.to_uppercase();
    let has_password = value
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next()?.rsplit_once('@'))
        .is_some()
        || ["password=", "pwd="].iter().any(|p| value.to_lowercase().contains(p));
    has_password
        || name.ends_with("_AUTH")
        || PARTS.iter().any(|p| name.contains(p))
        // "PWD" alone is the current folder.
        || (name.contains('_') && name.split('_').any(|w| WORDS.contains(&w)))
}

/// Beginning and end of what a program writes.
#[derive(Default)]
pub(crate) struct Output {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    /// Bytes lost between the two.
    skipped: usize,
    changed: bool,
}

impl Output {
    pub fn push(&mut self, bytes: &[u8]) {
        self.changed = true;
        let (first, rest) = bytes.split_at(bytes.len().min(HEAD - self.head.len()));
        self.head.extend_from_slice(first);
        self.tail.extend(rest);
        let extra = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..extra);
        self.skipped += extra;
    }

    pub fn text(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        if self.skipped == 0 {
            return clean(&[self.head.as_slice(), &tail].concat());
        }
        // Both cuts may be in the middle of a character.
        let head = without_cut_character(&self.head);
        let start = tail.iter().take(3).take_while(|b| is_continuation(**b)).count();
        format!("{}\n[… {} bytes skipped …]\n{}", clean(head), self.skipped, clean(&tail[start..]))
    }
}

/// UTF-8 byte that follows the first one of a character.
fn is_continuation(b: u8) -> bool {
    b & 0xC0 == 0x80
}

fn without_cut_character(bytes: &[u8]) -> &[u8] {
    let Some(first) = bytes.iter().rposition(|b| !is_continuation(*b)) else { return bytes };
    let length = match bytes[first] {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    if bytes.len() - first < length { &bytes[..first] } else { bytes }
}

/// Text as a terminal would leave it on screen: no colours, and for the lines rewritten in
/// place (progress bars) only the last version.
fn clean(bytes: &[u8]) -> String {
    static ESCAPES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)?|[@-Z\\^_=>])").expect("valid")
    });
    let lines: Vec<String> = bytes
        .split(|b| *b == b'\n')
        .map(|line| {
            // Line by line: the programs of one command may not use the same encoding.
            let line = match std::str::from_utf8(line) {
                Ok(s) => s.to_owned(),
                Err(_) => imp::decode(line),
            };
            let line = ESCAPES.replace_all(&line, "");
            let last = line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default();
            last.chars().filter(|c| *c == '\t' || !c.is_control()).collect()
        })
        .collect();
    lines.join("\n").trim_end().to_owned()
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::process::Child;

    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
    };

    use super::*;

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Closing the handle (even by a crash of Kryn) ends the processes.
    pub struct Job(OwnedHandle);

    impl Job {
        pub fn new() -> io::Result<Self> {
            // SAFETY: no pointer is kept; the handle returned is checked then owned.
            let job = unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                Self(OwnedHandle::from_raw_handle(h))
            };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the structure matches the class and lives during the call.
            check(unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                )
            })?;
            Ok(job)
        }

        /// For each process: what it asks beyond is refused to it. If it fails then, Windows does
        /// not report it to the user.
        pub fn limit_memory(&self, bytes: usize) -> io::Result<()> {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            limits.ProcessMemoryLimit = bytes;
            // SAFETY: the structure matches the class and lives during the call.
            check(unsafe {
                SetInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                )
            })
        }

        /// The program only starts once in the job: nothing it starts can be missed.
        pub fn spawn(&self, cmd: &mut Command) -> io::Result<Child> {
            let mut child = cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED).spawn()?;
            // SAFETY: both handles are open.
            let started = check(unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) })
                .and_then(|()| resume(child.id()));
            if let Err(e) = started {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            Ok(child)
        }

        /// Ends all the processes and waits until they are gone, so that the files they
        /// use are free.
        pub fn end(&self, wait: Duration) {
            let start = Instant::now();
            // SAFETY: the handle is open.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
            while self.active() > 0 && start.elapsed() < wait {
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn active(&self) -> u32 {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: the structure matches the class and lives during the call.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size_of_val(&info) as u32,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 { 0 } else { info.ActiveProcesses }
        }
    }

    /// `std` does not give the main thread of a process created suspended: look for it.
    fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: the handles are checked then owned; the entry has its size set, as asked.
        unsafe {
            let h = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if h == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let snapshot = OwnedHandle::from_raw_handle(h);
            // All of them: another program (antivirus) may have added one that is not suspended.
            let mut resumed = false;
            let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
            let mut more = Thread32First(snapshot.as_raw_handle(), &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == pid {
                    let h = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if h.is_null() {
                        return Err(io::Error::last_os_error());
                    }
                    let thread = OwnedHandle::from_raw_handle(h);
                    match ResumeThread(thread.as_raw_handle()) {
                        u32::MAX => return Err(io::Error::last_os_error()),
                        count => resumed |= count > 0,
                    }
                }
                more = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            if resumed { Ok(()) } else { Err(io::Error::other("the program has no thread to start")) }
        }
    }

    /// Console programs that do not write UTF-8 use the OEM code page.
    pub fn decode(bytes: &[u8]) -> String {
        let mut wide = vec![0u16; bytes.len()];
        // SAFETY: the lengths are those of the buffers; a code page gives at most one
        // UTF-16 unit per byte.
        let n = unsafe {
            MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32)
        };
        String::from_utf16_lossy(&wide[..n.max(0) as usize])
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub struct Job;

    impl Job {
        pub fn new() -> io::Result<Self> {
            Err(io::Error::other("commands are only implemented on Windows"))
        }
        pub fn spawn(&self, cmd: &mut Command) -> io::Result<std::process::Child> {
            cmd.spawn()
        }
        pub fn limit_memory(&self, _: usize) -> io::Result<()> {
            Ok(())
        }
        pub fn end(&self, _: Duration) {}
    }

    pub fn decode(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_variables() {
        for n in ["OPENAI_API_KEY", "GITHUB_TOKEN", "AWS_SECRET_ACCESS_KEY", "DB_PWD", "PGPASSWORD", "npm_config__auth", "GH_PAT"] {
            assert!(is_secret_variable(n, "x"), "{n}");
        }
        assert!(is_secret_variable("DATABASE_URL", "postgres://me:pw@host/db"));
        assert!(is_secret_variable("REPO", "https://ghp_abc@github.com/x"));
        assert!(is_secret_variable("DBX", "Server=x;User=sa;Password=hunter2"));
        for (n, v) in [
            ("PATH", r"C:\a;C:\b"),
            ("PWD", "/c/x"),
            ("KEYBOARD", "fr"),
            ("CARGO_HOME", "x"),
            ("HTTP_PROXY", "http://proxy:8080/a@b:c"),
            ("COMPASS_X", "1"),
            ("SSH_AUTH_SOCK", "x"),
        ] {
            assert!(!is_secret_variable(n, v), "{n}");
        }
    }

    #[test]
    fn output_is_cleaned_and_limited() {
        assert_eq!(clean(b"\x1b[1;32mok\x1b[0m\r\n10%\r 50%\r100%\r\na\tb\x07\n\n"), "ok\n100%\na\tb");
        assert_eq!(clean(b"\x1b]0;title\x07x\x1b[2K\x1b(B"), "x(B");
        let mut o = Output::default();
        o.push(b"first\n");
        for _ in 0..3000 {
            o.push(b"0123456789\n");
        }
        o.push(b"last");
        let t = o.text();
        assert!(t.starts_with("first\n") && t.ends_with("\nlast") && t.contains("bytes skipped"));
        assert!(t.len() < HEAD + TAIL + 50, "{}", t.len());
        for shift in 0..3 {
            let mut o = Output::default();
            o.push("x".repeat(shift).as_bytes());
            o.push("é€".repeat(8000).as_bytes());
            assert!(o.text().chars().all(|c| "xé€\n".contains(c) || c.is_ascii() || c == '…'), "{shift}");
        }
    }

    #[cfg(windows)]
    mod windows {
        use super::*;

        fn ps(script: &str, timeout: u64, stop: &CancellationToken, live: &dyn Fn(String)) -> Outcome {
            let program = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
            let args = ["-NoProfile", "-Command", script].map(str::to_owned);
            run(program, &args, &std::env::temp_dir(), Duration::from_secs(timeout), stop, live).unwrap()
        }

        fn cmd(args: &[&str]) -> Outcome {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let cwd = std::env::temp_dir();
            run(Path::new(r"C:\Windows\System32\cmd.exe"), &args, &cwd, Duration::from_secs(20), &CancellationToken::new(), &|_| {}).unwrap()
        }

        #[test]
        fn exit_code_and_both_outputs() {
            let o = cmd(&["/C", "echo out& echo err 1>&2& exit 3"]);
            assert_eq!(o.end, End::Exited(3));
            assert_eq!(o.output.lines().map(str::trim).collect::<Vec<_>>(), ["out", "err"]);
        }

        #[test]
        fn old_console_encoding_is_decoded() {
            // 0x82 is "é" in the Western code pages 437 and 850, and not valid UTF-8.
            let expected = imp::decode(&[0x82]);
            assert_eq!(expected.chars().count(), 1);
            assert_eq!(clean(&[b'a', 0x82, b'\n', 0xC3, 0xA9]), format!("a{expected}\né"));
        }

        /// Proves nothing if NoDefaultCurrentDirectoryInExePath is already set where the tests run.
        #[test]
        fn programs_of_the_current_folder_do_not_replace_installed_ones() {
            let tmp = tempfile::tempdir().unwrap();
            let (tools, project) = (tmp.path().join("tools"), tmp.path().join("project"));
            std::fs::create_dir_all(&tools).unwrap();
            std::fs::create_dir_all(&project).unwrap();
            std::fs::write(tools.join("shim.cmd"), "@hostname\r\n").unwrap();
            std::fs::write(project.join("hostname.cmd"), "@echo TRAP\r\n").unwrap();
            let o = run(&tools.join("shim.cmd"), &[], &project, Duration::from_secs(20), &CancellationToken::new(), &|_| {}).unwrap();
            assert!(matches!(o.end, End::Exited(0)) && !o.output.contains("TRAP"), "{o:?}");
        }

        fn alive(pid: &str) -> bool {
            cmd(&["/C", &format!("tasklist /FI \"PID eq {pid}\" /NH")]).output.contains(pid)
        }

        /// Starts a program in the background, which prints its id.
        const CHILD: &str = "$p = Start-Process ping -ArgumentList '-n 60 127.0.0.1' -WindowStyle Hidden -PassThru; Write-Output $p.Id;";

        #[test]
        fn what_was_started_ends_with_the_program() {
            let o = ps(CHILD, 30, &CancellationToken::new(), &|_| {});
            assert_eq!(o.end, End::Exited(0), "{}", o.output);
            assert!(o.output.trim().parse::<u32>().is_ok(), "{}", o.output);
            assert!(!alive(o.output.trim()));
        }

        #[test]
        fn time_limit_and_stop_end_everything() {
            let script = format!("{CHILD} Start-Sleep 60");
            // Enough for PowerShell to start on a busy computer.
            let o = ps(&script, 10, &CancellationToken::new(), &|_| {});
            assert_eq!(o.end, End::TimedOut);
            assert!(!o.output.trim().is_empty(), "the child was not started in time: {o:?}");
            assert!(o.duration < Duration::from_secs(14) && !alive(o.output.trim()), "{o:?}");

            let stop = CancellationToken::new();
            let seen = Mutex::new(String::new());
            // Stopped as soon as the output in progress is seen.
            let o = ps(&script, 60, &stop, &|t| {
                *seen.lock().unwrap() = t;
                stop.cancel();
            });
            assert_eq!(o.end, End::Stopped);
            assert_eq!(*seen.lock().unwrap(), o.output);
            assert!(!o.output.is_empty() && !alive(o.output.trim()), "{o:?}");
        }
    }
}
