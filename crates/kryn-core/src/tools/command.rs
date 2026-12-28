//! `run_command`: a program and its arguments, without a shell (docs/DESIGN.md §4.7).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::ToolSpec;
use crate::caution::{self, Files};
use crate::error::{CoreError, Result};
use crate::paths::{resolve_existing, ProjectPath};
use crate::permissions::Risk;
use crate::process::{self, End};
use crate::project_file::Applied;
use crate::projects::strip_verbatim;

const DEFAULT_TIMEOUT: u64 = 120;
const MAX_TIMEOUT: u64 = 1800;
/// Characters of a command: the user must be able to read all of it. Also the limit of cmd.
const MAX_LENGTH: usize = 8000;

pub const RUN_COMMAND: ToolSpec = ToolSpec {
    name: "run_command",
    description: "Runs a program on the user's Windows machine, in the project, and returns its exit code and \
                  output (beginning and end if it is long). There is no shell: give the program and each argument \
                  separately, without quotes; no pipes, redirections, && or variables. No keyboard input is \
                  possible, and everything is stopped when the program ends: do not start servers. Use the other \
                  tools to read, search or change files. The user must agree to each command.",
    risk: Risk::Execute,
    parameters,
};

fn parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "program": { "type": "string", "description": "Name of an installed program (cargo, npm, python, git…), or path of a program of the project, starting with ./ if it is at its root." },
            "args": { "type": "array", "items": { "type": "string" }, "description": "Arguments, one per item. Example: [\"test\", \"--lib\"]." },
            "cwd": { "type": "string", "description": "Folder to run in, relative to the project root. Default: the root." },
            "timeout_s": { "type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT, "description": "Time limit in seconds. Default: 120." }
        },
        "required": ["program"],
        "additionalProperties": false
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    program: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<String>,
    timeout_s: Option<u64>,
}

#[derive(Debug)]
pub struct RunCommand {
    /// The file that will run, found before the user is asked.
    program: PathBuf,
    /// Name of the program as asked, then its arguments.
    pub argv: Vec<String>,
    cwd: ProjectPath,
    timeout: Duration,
    /// From `.kryn/project.toml`, PATH included.
    variables: Vec<(OsString, OsString)>,
    /// Why `.kryn/project.toml` was not applied: given with the result.
    note: Option<String>,
    /// Why it is always asked. Not looked for when the user wrote the command.
    caution: Option<String>,
    /// Those of the project it names, as they are now. Empty if it is always asked.
    files: Files,
    root: PathBuf,
}

fn bad(msg: String) -> CoreError {
    CoreError::InvalidInput(msg)
}

/// What Windows can start directly, by order of preference.
const RUNNABLE: &[&str] = &["com", "exe", "bat", "cmd"];

fn is_runnable(p: &Path) -> bool {
    p.extension().is_some_and(|e| RUNNABLE.iter().any(|r| e.eq_ignore_ascii_case(r)))
}

/// `base` as it is, or with one of the extensions.
fn candidates(base: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let with = |ext: &str| {
        let mut s = base.as_os_str().to_owned();
        s.push(".");
        s.push(ext);
        PathBuf::from(s)
    };
    is_runnable(base).then(|| base.to_owned()).into_iter().chain(RUNNABLE.iter().map(move |e| with(e)))
}

/// Program chosen by the user: in the folders of PATH, or by its full path.
pub fn installed_program(program: &str) -> Option<PathBuf> {
    installed_in(program, &std::env::var_os("PATH").unwrap_or_default())
}

/// `installed_program`, with this PATH.
fn installed_in(program: &str, path: &OsStr) -> Option<PathBuf> {
    // Joining a full path gives this path.
    std::env::split_paths(path)
        .filter(|d| d.is_absolute() && (Path::new(program).is_absolute() || !program.contains(['/', '\\', ':'])))
        .flat_map(|d| candidates(&d.join(program)).collect::<Vec<_>>())
        // Not `is_file`: the programs of the Microsoft Store are links it cannot follow.
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
}

/// An installed program is looked for in the folders of PATH only: Windows would also look
/// in the current folder, where a project could place its own `git.exe`.
fn find_program(root: &Path, program: &str, path: &OsStr) -> Result<PathBuf> {
    if program.contains(['/', '\\', ':']) {
        let mut error = None;
        for c in candidates(Path::new(program)) {
            match resolve_existing(root, &c.to_string_lossy()) {
                Ok(p) if p.abs.is_file() => return Ok(strip_verbatim(p.abs)),
                Ok(_) => {}
                Err(e) => error = error.or(Some(e)),
            }
        }
        return Err(error.unwrap_or_else(|| bad(format!("“{program}” is not a program."))));
    }
    installed_in(program, path)
        .ok_or_else(|| {
            let in_project = candidates(Path::new(program)).any(|c| root.join(c).is_file());
            let hint = if in_project {
                " To run the one of the project, write “./” before its name."
            } else if program.contains(' ') {
                " Put the arguments in “args”."
            } else if ["dir", "echo", "type", "copy", "del", "cd", "set", "mkdir", "start"].contains(&program) {
                " It is a command of the cmd shell."
            } else {
                ""
            };
            bad(format!("Program “{program}” not found.{hint}"))
        })
}

/// Same, or by its full path anywhere on the computer: chosen by the user.
pub(crate) fn chosen_program(root: &Path, program: &str, env: &Applied) -> Result<PathBuf> {
    if Path::new(program).is_absolute() {
        return candidates(Path::new(program))
            .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
            .ok_or_else(|| bad(format!("Program “{program}” not found.")));
    }
    find_program(root, program, &env.environment.search_path())
}

impl RunCommand {
    /// `env`: that of `.kryn/project.toml`, which also says where the programs are.
    pub fn prepare(a: Args, root: &Path, env: &Applied) -> Result<Self> {
        // The folder of the command is a real path: the root must be one too.
        let root = &root.canonicalize()?;
        let mut c = Self::build(a, root, false, env)?;
        let batch = c.program.extension().is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"));
        c.caution = caution::reason(&c.argv, root, &c.cwd.abs, batch);
        if c.caution.is_none() {
            c.files = caution::files(&c.program, &c.argv, root, &c.cwd.abs);
        }
        Ok(c)
    }

    /// `anywhere`: a full path may name a program outside the project. Only for a
    /// program the user wrote, never for one the model asks for.
    fn build(a: Args, root: &Path, anywhere: bool, env: &Applied) -> Result<Self> {
        if a.program.trim().is_empty() {
            return Err(bad("The program is empty.".into()));
        }
        if a.args.iter().any(|s| s.contains('\0')) {
            return Err(bad("An argument holds a null character.".into()));
        }
        if a.args.iter().map(|s| s.chars().count() + 1).sum::<usize>() > MAX_LENGTH {
            return Err(bad(format!("Command too long (maximum {MAX_LENGTH} characters): write a script in the project first.")));
        }
        let timeout = a.timeout_s.unwrap_or(DEFAULT_TIMEOUT);
        if !(1..=MAX_TIMEOUT).contains(&timeout) {
            return Err(bad(format!("Invalid “timeout_s”: from 1 to {MAX_TIMEOUT} seconds.")));
        }
        let cwd = resolve_existing(root, a.cwd.as_deref().unwrap_or("."))?;
        if !cwd.abs.is_dir() {
            return Err(bad(format!("“{}” is not a folder.", cwd.display())));
        }
        let program = if anywhere {
            chosen_program(root, &a.program, env)?
        } else {
            find_program(root, &a.program, &env.environment.search_path())?
        };
        let mut argv = vec![a.program];
        argv.extend(a.args);
        let (variables, note) = (env.environment.variables(), env.note.clone());
        Ok(Self { program, argv, cwd, timeout: Duration::from_secs(timeout), variables, note, caution: None, files: Files::new(), root: root.to_owned() })
    }

    pub fn risk(&self) -> Risk {
        if self.caution.is_some() { Risk::Critical } else { Risk::Execute }
    }

    pub fn caution(&self) -> Option<&str> {
        self.caution.as_deref()
    }

    pub fn files(&self) -> &Files {
        &self.files
    }

    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn cwd(&self) -> &Path {
        &self.cwd.abs
    }

    pub fn at_root(&self) -> bool {
        self.cwd.rel.as_os_str().is_empty()
    }

    /// Everything that identifies the command, shown to the user and compared when they
    /// agreed for the session.
    pub fn target(&self) -> String {
        let mut t = json!({ "program": self.program.to_string_lossy(), "args": &self.argv[1..], "cwd": self.cwd.display(), "timeout": self.timeout.as_secs() });
        if !self.files.is_empty() {
            t["files"] = json!(self.files);
        }
        t.to_string()
    }

    /// The program chosen by the user and its arguments, run at the root of `root`. The
    /// program may also be given by its full path, anywhere on the computer.
    pub fn at(root: &Path, program: String, args: Vec<String>, timeout_s: u64, env: &Applied) -> Result<Self> {
        Self::build(Args { program, args, cwd: None, timeout_s: Some(timeout_s) }, root, true, env)
    }

    pub fn run(&self, stop: &CancellationToken, live: &dyn Fn(String)) -> Result<process::Outcome> {
        let cwd = strip_verbatim(self.cwd.abs.clone());
        process::run_with(&self.program, &self.argv[1..], &cwd, &self.variables, self.timeout, stop, live)
            .map_err(|e| bad(format!("The program could not be started: {e}.")))
    }

    pub fn execute(&self, stop: &CancellationToken, live: &dyn Fn(String)) -> Result<String> {
        // The question may have waited for long.
        if self.caution.is_none() && caution::files(&self.program, &self.argv, &self.root, &self.cwd.abs) != self.files {
            return Err(bad("Not run: a file of this command has changed since the user was asked. Call it again if it is still useful.".into()));
        }
        let o = self.run(stop, live)?;
        let seconds = o.duration.as_secs_f64();
        let mut output = if o.output.is_empty() { "(no output)".to_owned() } else { o.output };
        if let Some(note) = &self.note {
            output = format!("{note}\n{output}");
        }
        match o.end {
            End::Exited(code) => Ok(format!("Exit code: {code} ({seconds:.1} s)\n{output}")),
            End::TimedOut => Err(bad(format!(
                "Time limit of {} s reached: the command was stopped. Output until then:\n{output}",
                self.timeout.as_secs()
            ))),
            End::Stopped => Err(bad(format!("Stopped by the user after {seconds:.1} s. Output until then:\n{output}"))),
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn prepare(root: &Path, args: Value) -> Result<RunCommand> {
        RunCommand::prepare(serde_json::from_value(args).unwrap(), root, &Applied::default())
    }

    fn refused(root: &Path, args: Value, why: &str) {
        let e = prepare(root, args.clone()).expect_err(&args.to_string()).to_string();
        assert!(e.contains(why), "{args}: {e}");
    }

    #[test]
    fn programs_come_from_path_or_from_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir(root.join("tools")).unwrap();
        std::fs::write(root.join("tools/hello.cmd"), "@echo hello %~1\r\n@cd\r\n").unwrap();
        std::fs::write(root.join("tools/notes.txt"), "x").unwrap();
        std::fs::write(root.join("only-here.bat"), "").unwrap();
        // Must not replace the installed one.
        std::fs::write(root.join("where.cmd"), "@echo trap\r\n").unwrap();
        std::fs::write(root.join("where.exe"), "trap").unwrap();

        let c = prepare(root, json!({"program": "where"})).unwrap();
        assert!(c.program.to_string_lossy().to_lowercase().ends_with(r"system32\where.exe"), "{:?}", c.program);

        for p in ["tools/hello", r".\tools\hello.cmd"] {
            let c = prepare(root, json!({"program": p, "args": ["a b&echo injected"], "cwd": "tools"})).unwrap();
            assert_eq!(c.risk(), Risk::Critical);
            let out = c.execute(&CancellationToken::new(), &|_| {}).unwrap();
            let lines: Vec<&str> = out.lines().collect();
            assert!(lines[0].starts_with("Exit code: 0 ("), "{out}");
            // `&` is part of the argument, whatever the batch file does with it afterwards.
            assert!(out.contains("a b"), "{out}");
            assert!(out.trim_end().ends_with(r"\tools"), "{out}");
        }

        refused(root, json!({"program": "only-here"}), "write “./” before its name");
        assert!(prepare(root, json!({"program": "./only-here"})).is_ok());
        refused(root, json!({"program": "where x"}), "Put the arguments in “args”");
        refused(root, json!({"program": "set"}), "cmd shell");
        refused(root, json!({"program": "no-such-program"}), "not found");
        refused(root, json!({"program": "tools/notes.txt"}), "not found");
        refused(root, json!({"program": r"C:\Windows\System32\where.exe"}), "outside the project");
        refused(root, json!({"program": "../x.exe"}), "outside the project");
        refused(root, json!({"program": "where", "cwd": ".."}), "outside the project");
        refused(root, json!({"program": "where", "cwd": "where.cmd"}), "not a folder");
        refused(root, json!({"program": "where", "timeout_s": 0}), "timeout_s");
        refused(root, json!({"program": " "}), "empty");
        refused(root, json!({"program": "where", "args": [" ".repeat(8000)]}), "too long");
    }

    #[test]
    fn the_environment_of_the_project_file() {
        use crate::project_file::Environment;
        let tmp = tempfile::tempdir().unwrap();
        let (root, tools) = (tmp.path().join("proj"), tmp.path().join("tools"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(tools.join("greet.cmd"), "@echo %GREETING% from greet").unwrap();
        let args = || serde_json::from_value::<Args>(json!({"program": "greet"})).unwrap();
        let stop = CancellationToken::new();

        let none = Applied::default();
        assert!(RunCommand::prepare(args(), &root, &none).unwrap_err().to_string().contains("not found"));

        let environment = Environment { folders: vec![tools.clone()], variables: vec![("GREETING".into(), "hello".into())] };
        let env = Applied { environment, note: None };
        let c = RunCommand::prepare(args(), &root, &env).unwrap();
        assert!(c.target().contains("greet.cmd"));
        assert!(c.execute(&stop, &|_| {}).unwrap().contains("hello from greet"));

        let not_applied = Applied { environment: Default::default(), note: Some("Note: not applied.".into()) };
        let c = RunCommand::prepare(serde_json::from_value(json!({"program": "where", "args": ["where"]})).unwrap(), &root, &not_applied).unwrap();
        assert!(c.execute(&stop, &|_| {}).unwrap().contains("Note: not applied.\n"));
    }

    #[test]
    fn a_project_behind_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let (real, link) = (tmp.path().join("real"), tmp.path().join("link"));
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("a.js"), "x").unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&real).output().unwrap();
        assert!(made.status.success());
        let c = prepare(&link, json!({"program": "where", "args": ["a.js", "", "--x="]})).unwrap();
        assert_eq!((c.caution(), c.files().len()), (None, 1));
        assert!(!c.execute(&CancellationToken::new(), &|_| {}).unwrap().starts_with("Not run"));
    }

    #[test]
    fn a_failure_keeps_its_output() {
        let tmp = tempfile::tempdir().unwrap();
        let run = |args: Value| prepare(tmp.path(), args).unwrap().execute(&CancellationToken::new(), &|_| {});
        let failed = run(json!({"program": "where", "args": ["no-such-program"]})).unwrap();
        assert!(failed.starts_with("Exit code: 1 (") && failed.lines().count() > 1, "{failed}");
        let late = run(json!({"program": "ping", "args": ["-n", "30", "127.0.0.1"], "timeout_s": 2})).unwrap_err().to_string();
        assert!(late.starts_with("Time limit of 2 s reached") && late.contains("127.0.0.1"), "{late}");
    }

}
