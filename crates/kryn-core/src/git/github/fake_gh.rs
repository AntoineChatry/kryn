//! Stands for `gh` in the tests, which compile it themselves: it is not part of Kryn. It writes
//! down what it is asked in `calls.log`, next to it, and answers with the file named after the
//! command: "pr-list" ("pr-list-head" for one branch), or "pr-list.err" (exit code, then text).

use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("calls.log")).unwrap();
    write!(log, "{}\n<<\n{input}\0", args.join("\n")).unwrap();

    let words = if args[0] == "api" { 1 } else { 2 };
    let mut name = args[..words].join("-");
    if args.iter().any(|a| a.starts_with("--head=")) && name == "pr-list" {
        name += "-head";
    }
    if let Ok(e) = std::fs::read_to_string(dir.join(format!("{name}.err"))) {
        let (code, text) = e.split_once('\n').unwrap();
        eprintln!("{text}");
        std::process::exit(code.parse().unwrap());
    }
    let answer = std::fs::read(dir.join(&name)).unwrap_or_else(|_| panic!("no answer for {name}"));
    let _ = std::io::stdout().write_all(&answer);
}
