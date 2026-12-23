//! Terminals of the user: a shell, or a command of the project, in a Windows pseudo console
//! (docs/DESIGN.md §4.3).
//!
//! The agent has no access to them. They have the rights and the environment of the user,
//! like any terminal. The shell and the programs attached to its console end with the
//! terminal, or with Kryn.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::run_commands::Launch;

/// Bytes sent and not yet displayed. Beyond, reading stops, and the program that writes
/// waits: otherwise a long output would fill the memory and Ctrl+C would come too late.
const MAX_UNSEEN: usize = 256 * 1024;

/// Shells a terminal can be opened with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    /// PowerShell 7.
    Pwsh,
    /// The one of Windows.
    PowerShell,
    Cmd,
    /// The one of Git, not of WSL.
    Bash,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Output(Vec<u8>),
    /// Always the last one.
    Exit(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    /// The console refuses an empty size and takes signed numbers.
    fn clamped(self) -> Self {
        Self { cols: self.cols.clamp(2, 1000), rows: self.rows.clamp(1, 1000) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub id: u32,
    /// The display depends on it (`windowsPty` of xterm.js).
    pub windows_build: u32,
}

#[derive(Default)]
struct Flow {
    unseen: usize,
    closed: bool,
}

struct Terminal {
    console: imp::Console,
    input: Mutex<std::io::PipeWriter>,
    flow: Mutex<Flow>,
    moved: Condvar,
}

impl Terminal {
    fn flow(&self) -> MutexGuard<'_, Flow> {
        self.flow.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until the output may be sent. `false` once closed: nobody reads it any more.
    fn may_send(&self, bytes: usize) -> bool {
        let mut flow = self
            .moved
            .wait_while(self.flow(), |f| !f.closed && f.unseen >= MAX_UNSEEN)
            .unwrap_or_else(|e| e.into_inner());
        flow.unseen += bytes;
        !flow.closed
    }

    fn close(&self) {
        self.flow().closed = true;
        self.moved.notify_all();
        self.console.close();
    }
}

#[derive(Default)]
struct Registry {
    last_id: u32,
    open: HashMap<u32, Arc<Terminal>>,
}

/// Open terminals, by id.
#[derive(Default)]
pub struct Terminals(Mutex<Registry>);

impl Terminals {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, id: u32) -> Result<Arc<Terminal>> {
        self.lock().open.get(&id).cloned().ok_or_else(|| CoreError::NotFound("This terminal is closed.".into()))
    }

    /// Starts `shell` in `cwd` (`None`: PowerShell). `on_event` is called from a thread of the terminal.
    pub fn open(
        &self,
        cwd: &Path,
        shell: Option<Shell>,
        size: Size,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Opened> {
        let (program, args) = program(shell)?;
        self.start(cwd, &Launch { program, args: args.into(), variables: vec![] }, size, on_event)
    }

    /// Starts a command in `cwd`, without a shell. The terminal ends with it.
    pub fn start(&self, cwd: &Path, launch: &Launch, size: Size, on_event: impl Fn(Event) + Send + 'static) -> Result<Opened> {
        if !cwd.is_dir() {
            return Err(CoreError::NotFound(format!("Folder not found: {}", cwd.display())));
        }
        let (console, process, input, mut output) = imp::start(launch, cwd, size.clamped())
            .map_err(|e| CoreError::Internal(format!("could not start the terminal: {e}")))?;
        let terminal =
            Arc::new(Terminal { console, input: Mutex::new(input), flow: Mutex::default(), moved: Condvar::new() });

        // The output only ends when the console is closed, which the end of the shell does not do.
        let (t, exit) = (terminal.clone(), process.clone());
        std::thread::spawn(move || {
            exit.wait();
            t.console.close();
        });
        let t = terminal.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 16 * 1024];
            // Read to the end even when closed: Windows waits for it to close the console.
            while let Ok(n @ 1..) = output.read(&mut buf) {
                if t.may_send(n) {
                    on_event(Event::Output(buf[..n].to_vec()));
                }
            }
            on_event(Event::Exit(process.wait()));
        });

        let mut registry = self.lock();
        registry.last_id += 1;
        let id = registry.last_id;
        registry.open.insert(id, terminal);
        Ok(Opened { id, windows_build: imp::windows_build() })
    }

    pub fn write(&self, id: u32, text: &str) -> Result<()> {
        let t = self.get(id)?;
        let mut input = t.input.lock().unwrap_or_else(|e| e.into_inner());
        Ok(input.write_all(text.as_bytes())?)
    }

    pub fn resize(&self, id: u32, size: Size) -> Result<()> {
        Ok(self.get(id)?.console.resize(size.clamped())?)
    }

    /// `bytes` of output were displayed.
    pub fn seen(&self, id: u32, bytes: usize) -> Result<()> {
        let t = self.get(id)?;
        let mut flow = t.flow();
        flow.unseen = flow.unseen.saturating_sub(bytes);
        t.moved.notify_all();
        Ok(())
    }

    /// Ends the shell and the programs of its console. Blocking.
    pub fn close(&self, id: u32) {
        let terminal = self.lock().open.remove(&id);
        if let Some(t) = terminal {
            t.close();
        }
    }

    /// Does not wait: a program may take 5 s to end, the time Windows leaves it.
    pub fn close_all(&self) {
        let all = std::mem::take(&mut self.lock().open);
        for t in all.into_values() {
            std::thread::spawn(move || t.close());
        }
    }
}

/// The installed shells.
pub fn shells() -> Vec<Shell> {
    [Shell::Pwsh, Shell::PowerShell, Shell::Cmd, Shell::Bash].into_iter().filter(|s| s.find().is_some()).collect()
}

/// Program of `shell` and its arguments. `None`: PowerShell 7 if installed, otherwise the one of Windows.
fn program(shell: Option<Shell>) -> Result<(PathBuf, &'static str)> {
    match shell {
        Some(s) => s.find().ok_or_else(|| CoreError::NotFound(format!("This shell is not installed: {}", s.name()))),
        None => Shell::Pwsh
            .find()
            .or_else(|| Shell::PowerShell.find())
            .ok_or_else(|| CoreError::NotFound("PowerShell was not found.".into())),
    }
}

impl Shell {
    fn name(self) -> &'static str {
        match self {
            Shell::Pwsh => "PowerShell 7",
            Shell::PowerShell => "Windows PowerShell",
            Shell::Cmd => "cmd",
            Shell::Bash => "Git Bash",
        }
    }

    /// Its program and arguments, if it is installed.
    fn find(self) -> Option<(PathBuf, &'static str)> {
        let folder = |variable: &str| std::env::var_os(variable).map(PathBuf::from);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let system = folder("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()).join("System32");
        let (program, args) = match self {
            Shell::Pwsh => (folders(&path).map(|d| d.join("pwsh.exe")).find(|p| p.is_file())?, "-NoLogo"),
            Shell::PowerShell => (system.join(r"WindowsPowerShell\v1.0\powershell.exe"), "-NoLogo"),
            Shell::Cmd => (system.join("cmd.exe"), ""),
            Shell::Bash => {
                let machine = folder("ProgramFiles").map(|d| d.join("Git"));
                let user = folder("LocalAppData").map(|d| d.join(r"Programs\Git"));
                (git_bash(&path, machine.into_iter().chain(user))?, "--login -i")
            }
        };
        program.is_file().then_some((program, args))
    }
}

/// Folders of `PATH`. Never the current folder, which may be a cloned project.
fn folders(path: &OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path).filter(|d| d.is_absolute())
}

/// The `bash.exe` of the Git whose `git.exe` is in `path`, otherwise that of a folder of `installed`.
/// Never the `bash.exe` of `path`, which may be the one of WSL.
fn git_bash(path: &OsStr, installed: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let named = |d: &Path, name: &str| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    folders(path)
        .filter(|d| (named(d, "cmd") || named(d, "bin")) && d.join("git.exe").is_file())
        .filter_map(|d| {
            let parent = d.parent()?;
            // `<Git>\mingw64\bin`
            let git = if named(parent, "mingw64") { parent.parent()? } else { parent };
            Some(git.to_path_buf())
        })
        .chain(installed.filter(|d| d.is_absolute()))
        .map(|git| git.join(r"bin\bash.exe"))
        .find(|p| p.is_file())
}

#[cfg(windows)]
mod imp {
    use std::collections::BTreeMap;
    use std::io::{self, PipeReader, PipeWriter};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{
        ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, SetConsoleCtrlHandler, COORD, HPCON,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows_sys::Win32::System::Threading::*;

    use super::*;

    /// `None` once closed.
    pub struct Console(Mutex<Option<HPCON>>);

    impl Console {
        fn lock(&self) -> MutexGuard<'_, Option<HPCON>> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }

        pub fn resize(&self, size: Size) -> io::Result<()> {
            match *self.lock() {
                // SAFETY: the console is open, and cannot be closed while locked.
                Some(c) => check(unsafe { ResizePseudoConsole(c, coord(size)) }),
                None => Ok(()),
            }
        }

        /// Ends the programs of the console. May wait until the output is read.
        pub fn close(&self) {
            let console = self.lock().take();
            if let Some(c) = console {
                // SAFETY: taken, so closed only once.
                unsafe { ClosePseudoConsole(c) };
            }
        }
    }

    impl Drop for Console {
        fn drop(&mut self) {
            self.close();
        }
    }

    #[derive(Clone)]
    pub struct Process(Arc<OwnedHandle>);

    impl Process {
        /// Waits for the end and returns the exit code.
        pub fn wait(&self) -> u32 {
            let mut code = 0;
            // SAFETY: the handle is open; the pointer lives during the call.
            unsafe {
                WaitForSingleObject(self.0.as_raw_handle(), INFINITE);
                GetExitCodeProcess(self.0.as_raw_handle(), &mut code);
            }
            code
        }
    }

    fn coord(s: Size) -> COORD {
        COORD { X: s.cols as i16, Y: s.rows as i16 }
    }

    /// `HRESULT`
    fn check(r: i32) -> io::Result<()> {
        if r < 0 { Err(io::Error::from_raw_os_error(r)) } else { Ok(()) }
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    /// The environment of Kryn with these variables: `NAME=value`, each ended by a zero.
    pub fn environment(added: &[(OsString, OsString)]) -> Vec<u16> {
        // Windows does not tell the case of the names apart, and wants them sorted.
        let key = |name: &OsStr| name.to_string_lossy().to_uppercase();
        let all: BTreeMap<String, (OsString, OsString)> =
            std::env::vars_os().chain(added.iter().cloned()).map(|(k, v)| (key(&k), (k, v))).collect();
        let mut block = vec![];
        for (name, value) in all.into_values() {
            block.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
        }
        block.push(0);
        block
    }

    pub fn start(launch: &Launch, cwd: &Path, size: Size) -> io::Result<(Console, Process, PipeWriter, PipeReader)> {
        let Launch { program, args, variables } = launch;
        let (console_input, input) = io::pipe()?;
        let (output, console_output) = io::pipe()?;
        let mut console: HPCON = 0;
        // SAFETY: the handles are open during the call, the console duplicates them.
        check(unsafe {
            CreatePseudoConsole(coord(size), console_input.as_raw_handle(), console_output.as_raw_handle(), 0, &mut console)
        })?;
        // From here the console is closed on every return.
        let owned = Console(Mutex::new(Some(console)));

        let mut length = 0;
        // SAFETY: this call only gives the size, and is documented to fail.
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut length) };
        // Pointers, to be aligned.
        let mut attributes = vec![0usize; length.div_ceil(size_of::<usize>())];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = attributes.as_mut_ptr().cast();
        // SAFETY: the list has the size asked for. The value of this attribute is the
        // console itself, not a pointer to it.
        unsafe {
            if InitializeProcThreadAttributeList(list, 1, 0, &mut length) == 0 {
                return Err(io::Error::last_os_error());
            }
            let set = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                console as *const _,
                size_of::<HPCON>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if set == 0 {
                let e = io::Error::last_os_error();
                DeleteProcThreadAttributeList(list);
                return Err(e);
            }
        }

        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        // Otherwise the shell gets the redirected outputs of Kryn, if any.
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
        startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
        startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
        startup.lpAttributeList = list;
        let mut line = std::ffi::OsString::from("\"");
        line.push(program);
        line.push("\" ");
        line.push(args);
        let mut line = wide(&line);
        // `None`: the one of Kryn, as it is.
        let block = (!variables.is_empty()).then(|| environment(variables));
        let (flags, block) = match &block {
            Some(b) => (EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT, b.as_ptr().cast()),
            None => (EXTENDED_STARTUPINFO_PRESENT, std::ptr::null()),
        };
        let mut info = PROCESS_INFORMATION::default();
        // "Ignore Ctrl+C" is inherited from the program that started Kryn, and would
        // pass to the shell: nothing could be stopped.
        // SAFETY: no handler is given, only this state changes.
        unsafe { SetConsoleCtrlHandler(None, 0) };
        // SAFETY: the strings end with a zero and live during the call, like the attributes.
        let started = unsafe {
            let ok = CreateProcessW(
                wide(program.as_os_str()).as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                block,
                wide(cwd.as_os_str()).as_ptr(),
                &startup.StartupInfo,
                &mut info,
            );
            let error = io::Error::last_os_error();
            DeleteProcThreadAttributeList(list);
            if ok == 0 { Err(error) } else { Ok(()) }
        };
        started?;
        let own = |h: HANDLE| {
            // SAFETY: given by CreateProcessW, owned by nobody else.
            unsafe { OwnedHandle::from_raw_handle(h) }
        };
        drop(own(info.hThread));
        Ok((owned, Process(Arc::new(own(info.hProcess))), input, output))
    }

    pub fn windows_build() -> u32 {
        let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        // SAFETY: the structure has its size set, as asked.
        unsafe { RtlGetVersion(&mut v) };
        v.dwBuildNumber
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::{self, PipeReader, PipeWriter};

    use super::*;

    pub struct Console;

    impl Console {
        pub fn resize(&self, _: Size) -> io::Result<()> {
            Ok(())
        }
        pub fn close(&self) {}
    }

    #[derive(Clone)]
    pub struct Process;

    impl Process {
        pub fn wait(&self) -> u32 {
            0
        }
    }

    pub fn start(_: &Launch, _: &Path, _: Size) -> io::Result<(Console, Process, PipeWriter, PipeReader)> {
        Err(io::Error::other("terminals are only implemented on Windows"))
    }

    pub fn windows_build() -> u32 {
        0
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::mpsc::{channel, Receiver};
    use std::time::{Duration, Instant};

    use super::*;

    const SIZE: Size = Size { cols: 100, rows: 30 };

    fn open(all: &Terminals, cwd: &Path) -> (u32, Receiver<Event>) {
        open_with(all, cwd, None)
    }

    fn open_with(all: &Terminals, cwd: &Path, shell: Option<Shell>) -> (u32, Receiver<Event>) {
        let (send, events) = channel();
        let o = all.open(cwd, shell, SIZE, move |e| drop(send.send(e))).unwrap();
        assert!(o.windows_build >= 17763, "{o:?}");
        (o.id, events)
    }

    /// Output until `done`, everything being displayed at once.
    fn read_until(all: &Terminals, id: u32, events: &Receiver<Event>, done: impl Fn(&str) -> bool) -> String {
        let (start, mut out) = (Instant::now(), Vec::new());
        loop {
            // The end is enough, and a long output stays fast to check.
            let text = String::from_utf8_lossy(&out[out.len().saturating_sub(20_000)..]).into_owned();
            if done(&text) {
                return text;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "not seen in {text:?}");
            match events.recv_timeout(Duration::from_millis(200)) {
                Ok(Event::Output(b)) => {
                    all.seen(id, b.len()).unwrap();
                    out.extend(b);
                }
                Ok(Event::Exit(c)) => panic!("ended with {c}: {text:?}"),
                Err(_) => {}
            }
        }
    }

    fn exit_code(events: &Receiver<Event>) -> u32 {
        loop {
            match events.recv_timeout(Duration::from_secs(20)).expect("no end") {
                Event::Exit(c) => return c,
                Event::Output(_) => {}
            }
        }
    }

    #[test]
    fn a_shell_runs_what_is_typed_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("marker.txt"), "").unwrap();
        let all = Terminals::default();
        let (id, events) = open(&all, dir.path());
        // The results are not in the text typed, which is displayed too.
        all.write(id, "(Get-ChildItem).Name.ToUpper(); 'é' + (40+2) + '€'\r").unwrap();
        let out = read_until(&all, id, &events, |t| t.contains("MARKER.TXT") && t.contains("é42€"));
        assert!(out.contains('\x1b'), "a console, not a pipe");

        all.resize(id, Size { cols: 61, rows: 17 }).unwrap();
        all.write(id, "'size ' + $Host.UI.RawUI.WindowSize.Width + 'x' + $Host.UI.RawUI.WindowSize.Height\r").unwrap();
        read_until(&all, id, &events, |t| t.contains("size 61x17"));

        all.write(id, "exit 7\r").unwrap();
        assert_eq!(exit_code(&events), 7);
    }

    #[test]
    fn each_installed_shell_runs_what_is_typed_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("marker.txt"), "").unwrap();
        let installed = shells();
        assert!(installed.contains(&Shell::PowerShell) && installed.contains(&Shell::Cmd), "{installed:?}");
        for shell in [Shell::Pwsh, Shell::PowerShell, Shell::Cmd, Shell::Bash] {
            let all = Terminals::default();
            if !installed.contains(&shell) {
                eprintln!("not tried, not installed: {}", shell.name());
                let r = all.open(dir.path(), Some(shell), SIZE, |_| {});
                assert!(matches!(r, Err(CoreError::NotFound(m)) if m.contains(shell.name())));
                continue;
            }
            let (id, events) = open_with(&all, dir.path(), Some(shell));
            // The result is not in the text typed, which is displayed too.
            let list = match shell {
                Shell::Pwsh | Shell::PowerShell => "Get-ChildItem *.txt | % { '[' + $_.BaseName + ']' + $PSVersionTable.PSVersion.Major }",
                Shell::Cmd => "for %f in (*.txt) do @echo [%~nf]%CMDEXTVERSION%",
                Shell::Bash => "for f in *.txt; do echo \"[${f%.txt}]$MSYSTEM\"; done",
            };
            let expected = match shell {
                Shell::Pwsh => "[marker]7",
                Shell::PowerShell => "[marker]5",
                Shell::Cmd => "[marker]2",
                // Git Bash: there is no such variable in WSL.
                Shell::Bash => "[marker]MINGW64",
            };
            all.write(id, &format!("{list}\r")).unwrap();
            read_until(&all, id, &events, |t| t.contains(expected));

            all.write(id, "ping -n 100 127.0.0.1\r").unwrap();
            read_until(&all, id, &events, |t| t.contains("TTL="));
            all.write(id, "\x03").unwrap();
            let prompt = match shell {
                Shell::Pwsh | Shell::PowerShell => "PS ",
                Shell::Cmd => ">",
                Shell::Bash => "$ ",
            };
            read_until(&all, id, &events, |t| t.rsplit("TTL=").next().unwrap().contains(prompt));
            all.write(id, "exit 7\r").unwrap();
            assert_eq!(exit_code(&events), 7, "{shell:?}");
        }
    }

    #[test]
    fn git_bash_is_the_one_of_git() {
        let dir = tempfile::tempdir().unwrap();
        let file = |path: &str| {
            let f = dir.path().join(path);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "").unwrap();
        };
        let found = |path: &[&str], installed: &str| {
            let path = std::env::join_paths(path.iter().map(|p| dir.path().join(p))).unwrap();
            let bash = git_bash(&path, [dir.path().join(installed)].into_iter())?;
            Some(bash.strip_prefix(dir.path()).unwrap().to_str().unwrap().replace('\\', "/"))
        };
        // WSL, and a Git without Bash.
        for f in ["System32/bash.exe", "WindowsApps/bash.exe", "MinGit/cmd/git.exe"] {
            file(f);
        }
        let wsl = ["System32", "WindowsApps", "MinGit/cmd"];
        assert_eq!(found(&wsl, "Git"), None);
        for f in ["Git/cmd/git.exe", "Git/bin/git.exe", "Git/mingw64/bin/git.exe", "Git/bin/bash.exe", "Default/bin/bash.exe"] {
            file(f);
        }
        assert_eq!(found(&wsl, "Default").as_deref(), Some("Default/bin/bash.exe"));
        for d in ["Git/cmd", "Git/bin", "Git/mingw64/bin"] {
            let path = [&wsl[..], &[d]].concat();
            assert_eq!(found(&path, "Default").as_deref(), Some("Git/bin/bash.exe"), "{d}");
        }
        // A `git.exe` alone in a folder says nothing about the folders around it.
        file("tools/git.exe");
        file("bin/bash.exe");
        assert_eq!(found(&["tools"], "none"), None);
        // Relative: would depend on the current folder. This one exists from the folder of the tests.
        assert!(Path::new("src").is_dir());
        assert_eq!(folders(OsStr::new(r"src;.;;\src")).count(), 0);
        assert_eq!(git_bash(OsStr::new(r"cmd;bin"), [PathBuf::from("Git")].into_iter()), None);
    }

    #[test]
    fn closing_ends_the_shell_and_its_programs() {
        for shell in shells() {
            let dir = tempfile::tempdir().unwrap();
            let all = Terminals::default();
            let (id, events) = open_with(&all, dir.path(), Some(shell));
            all.write(id, "ping -n 100 127.0.0.1 > out.txt\r").unwrap();
            let out = dir.path().join("out.txt");
            let start = Instant::now();
            // Until the program writes: it is not attached to the console from its first instant.
            while !std::fs::metadata(&out).is_ok_and(|m| m.len() > 0) {
                assert!(start.elapsed() < Duration::from_secs(20), "{shell:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
            all.close(id);
            exit_code(&events);
            assert!(matches!(all.write(id, "x"), Err(CoreError::NotFound(_))));
            // Nobody uses the file any more.
            let start = Instant::now();
            while std::fs::remove_file(&out).is_err() {
                assert!(start.elapsed() < Duration::from_secs(10), "still written ({shell:?})");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    #[test]
    fn a_long_output_waits_to_be_seen() {
        // As when Kryn is started by a program that ignores Ctrl+C.
        // SAFETY: only changes this state.
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 1) };
        let dir = tempfile::tempdir().unwrap();
        let all = Terminals::default();
        let (id, events) = open(&all, dir.path());
        all.write(id, "while ($true) { 'x' * 90 }\r").unwrap();
        // Nothing is marked as seen: it stops by itself.
        let mut received = 0;
        while let Ok(e) = events.recv_timeout(Duration::from_secs(3)) {
            let Event::Output(b) = e else { panic!("{e:?}") };
            received += b.len();
            assert!(received < 2 * MAX_UNSEEN);
        }
        assert!(received >= MAX_UNSEEN, "{received}");
        // Goes on once seen, and Ctrl+C stops it.
        all.seen(id, received).unwrap();
        all.write(id, "\x03").unwrap();
        read_until(&all, id, &events, |t| t.contains("PS "));
        // Closing while the output waits does not block.
        all.write(id, "while ($true) { 'x' * 90 }\r").unwrap();
        while events.recv_timeout(Duration::from_secs(3)).is_ok() {}
        all.close_all();
        exit_code(&events);
    }

    /// Its end is known, unlike that of a command typed in a shell.
    #[test]
    fn a_command_has_its_folder_its_environment_and_its_end() {
        use crate::project_file::{Applied, Environment};
        use crate::run_commands::launch;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("my tools")).unwrap();
        std::fs::write(dir.path().join("my tools/go.cmd"), "@echo [%~1][%~2][%KRYN_X%][%SystemRoot%]\r\n@cd\r\n@exit /b 3\r\n").unwrap();
        let environment = Environment { folders: vec![], variables: vec![("KRYN_X".into(), "ü €".into()), ("systemroot".into(), "changed".into())] };
        let run = |command: &str, env: &Applied| {
            let (send, events) = channel();
            let l = launch(command, dir.path(), env).unwrap();
            let all = Terminals::default();
            all.start(dir.path(), &l, SIZE, move |e| drop(send.send(e))).unwrap();
            let mut out = vec![];
            loop {
                match events.recv_timeout(Duration::from_secs(20)).expect("no end") {
                    Event::Output(b) => out.extend(b),
                    Event::Exit(code) => return (code, String::from_utf8_lossy(&out).into_owned()),
                }
            }
        };
        let (code, out) = run(r#"  "my tools/go" "a b" c"#, &Applied { environment, note: None });
        assert!(code == 3 && out.contains("[a b][c][ü €][changed]"), "{code} {out:?}");
        assert!(out.contains(dir.path().file_name().unwrap().to_str().unwrap()), "{out:?}");
        // Programs of the project are not taken in place of those of the user.
        std::fs::write(dir.path().join("where.cmd"), "@echo trap\r\n").unwrap();
        std::fs::write(dir.path().join("calls.cmd"), "@where /?\r\n").unwrap();
        let (_, out) = run("./calls", &Applied::default());
        assert!(out.contains("WHERE") && !out.contains("trap"), "{out:?}");
        let (code, out) = run("cmd /c echo %SystemRoot%& exit 5", &Applied::default());
        assert!(code == 5 && out.to_lowercase().contains(r"c:\windows"), "{code} {out:?}");
    }

    #[test]
    fn a_missing_folder_is_refused() {
        let r = Terminals::default().open(Path::new(r"C:\does\not\exist"), None, SIZE, |_| {});
        assert!(matches!(r, Err(CoreError::NotFound(_))));
    }
}
