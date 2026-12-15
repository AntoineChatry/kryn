//! Terminals of the user: a shell in a Windows pseudo console (docs/DESIGN.md §4.7).
//!
//! The agent has no access to them. They have the rights and the environment of the user,
//! like any terminal. The shell and the programs attached to its console end with the
//! terminal, or with LocalPilot.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Bytes sent and not yet displayed. Beyond, reading stops, and the program that writes
/// waits: otherwise a long output would fill the memory and Ctrl+C would come too late.
const MAX_UNSEEN: usize = 256 * 1024;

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

    /// Starts the shell of the user in `cwd`. `on_event` is called from a thread of the terminal.
    pub fn open(&self, cwd: &Path, size: Size, on_event: impl Fn(Event) + Send + 'static) -> Result<Opened> {
        if !cwd.is_dir() {
            return Err(CoreError::NotFound(format!("Folder not found: {}", cwd.display())));
        }
        let (shell, args) = shell()?;
        let (console, process, input, mut output) = imp::start(&shell, args, cwd, size.clamped())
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

/// PowerShell 7 if installed, otherwise the one of Windows.
fn shell() -> Result<(PathBuf, &'static str)> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    std::env::split_paths(&path)
        // Never the current folder, which may be a cloned project.
        .filter(|d| d.is_absolute())
        .map(|d| d.join("pwsh.exe"))
        .chain([system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")])
        .find(|p| p.is_file())
        .map(|p| (p, "-NoLogo"))
        .ok_or_else(|| CoreError::NotFound("PowerShell was not found.".into()))
}

#[cfg(windows)]
mod imp {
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

    pub fn start(program: &Path, args: &str, cwd: &Path, size: Size) -> io::Result<(Console, Process, PipeWriter, PipeReader)> {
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
        // Otherwise the shell gets the redirected outputs of LocalPilot, if any.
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
        let mut info = PROCESS_INFORMATION::default();
        // "Ignore Ctrl+C" is inherited from the program that started LocalPilot, and would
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
                EXTENDED_STARTUPINFO_PRESENT,
                std::ptr::null(),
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

    pub fn start(_: &Path, _: &str, _: &Path, _: Size) -> io::Result<(Console, Process, PipeWriter, PipeReader)> {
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
        let (send, events) = channel();
        let o = all.open(cwd, SIZE, move |e| drop(send.send(e))).unwrap();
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
    fn closing_ends_the_shell_and_its_programs() {
        let dir = tempfile::tempdir().unwrap();
        let all = Terminals::default();
        let (id, events) = open(&all, dir.path());
        all.write(id, "ping -n 100 127.0.0.1 > out.txt; 'never'\r").unwrap();
        let out = dir.path().join("out.txt");
        let start = Instant::now();
        while !out.is_file() {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(50));
        }
        all.close(id);
        exit_code(&events);
        assert!(matches!(all.write(id, "x"), Err(CoreError::NotFound(_))));
        // Nobody uses the file any more.
        let start = Instant::now();
        while std::fs::remove_file(&out).is_err() {
            assert!(start.elapsed() < Duration::from_secs(10), "still written");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_long_output_waits_to_be_seen() {
        // As when LocalPilot is started by a program that ignores Ctrl+C.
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

    #[test]
    fn a_missing_folder_is_refused() {
        let r = Terminals::default().open(Path::new(r"C:\does\not\exist"), SIZE, |_| {});
        assert!(matches!(r, Err(CoreError::NotFound(_))));
    }
}
