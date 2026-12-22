// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Looks for numbers in a PDF that drive memory, time, or a panic.
//!
//! The numbers in the synthetic fixtures are replaced by extreme values, one at a time (see
//! `tests/fixture_suite/hostile.rs`). A child process scans each file, so that a crash or a hang
//! only costs one case. Run it under a memory limit. For example, on Linux:
//!
//! ```text
//! (ulimit -v 2000000; cargo run --release -p pave-core --example hostile_numbers)
//! ```
//!
//! `--all` tries every number of every fixture, not one of each kind. Any other argument limits the
//! run to the cases whose name contains it.

#[path = "../tests/fixture_suite/mod.rs"]
mod fixture_suite;

use fixture_suite::hostile::cases;
use pave_core::Scanner;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// A case that takes longer than this counts as a hang.
const LIMIT: Duration = Duration::from_secs(10);

/// Scans the cases from `start` on. Names each one first, so that the parent knows where it died.
fn child(start: usize, all: bool, filter: &str) {
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
        println!("panic\t{}", at.unwrap_or_default());
    }));
    let mut index = 0;
    cases(all, &mut |name, build| {
        if index >= start && name.contains(filter) {
            println!("case\t{index}\t{name}");
            std::io::stdout().flush().expect("the parent reads");
            let bytes = build();
            // The hook has reported a panic. An error is a correct answer to a damaged file.
            let _ = std::panic::catch_unwind(|| Scanner::scan_bytes(&bytes, "case.pdf", None));
        }
        index += 1;
    });
    println!("end");
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.iter().any(|arg| arg == "--all");
    args.retain(|arg| arg != "--all");
    if let [flag, start, filter] = args.as_slice() {
        if flag == "--child" {
            child(start.parse().expect("a case number"), all, filter);
            return ExitCode::SUCCESS;
        }
    }
    let filter = args.first().cloned().unwrap_or_default();
    let mut total = 0;
    cases(all, &mut |name, _| {
        total += usize::from(name.contains(&filter))
    });
    println!("{total} cases");

    let (mut start, mut done, mut findings) = (0, 0, 0);
    let (began, mut shown) = (Instant::now(), Instant::now());
    loop {
        let mut process = Command::new(std::env::current_exe().expect("this program has a path"))
            .args(["--child", &start.to_string(), &filter])
            .args(all.then_some("--all"))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the child starts");
        let output = BufReader::new(process.stdout.take().expect("stdout is piped"));
        let (send, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut current = String::new();
        let problem = loop {
            // Building the list of cases comes first, so the first line may take longer.
            let limit = if current.is_empty() { LIMIT * 6 } else { LIMIT };
            match lines.recv_timeout(limit) {
                Ok(line) if line == "end" => break None,
                Ok(line) => match line.split_once('\t') {
                    Some(("case", rest)) => {
                        let (index, name) = rest.split_once('\t').expect("an index and a name");
                        start = index.parse::<usize>().expect("a case number") + 1;
                        current = name.to_string();
                        done += 1;
                        if shown.elapsed() > Duration::from_secs(10) {
                            shown = Instant::now();
                            let rate = done as f64 / began.elapsed().as_secs_f64();
                            let left = (total - done.min(total)) as f64 / rate;
                            println!("  {done}/{total}, {rate:.0}/s, {left:.0} s left");
                        }
                    }
                    Some(("panic", at)) => {
                        findings += 1;
                        println!("PANIC {at}\n      {current}");
                    }
                    _ => {}
                },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break Some("HANG "),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Some("CRASH"),
            }
        };
        let _ = process.kill();
        let _ = process.wait();
        let Some(problem) = problem else { break };
        findings += 1;
        println!("{problem} {current}");
        if current.is_empty() {
            println!("the child stopped before its first case");
            break;
        }
    }
    println!(
        "{done} cases in {:.0?}, {findings} findings",
        began.elapsed()
    );
    ExitCode::from(u8::from(findings > 0))
}
