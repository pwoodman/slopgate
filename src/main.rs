#![cfg_attr(not(test), deny(clippy::unwrap_used))]
use std::env;
use std::process::{Command, ExitCode};
use std::thread;
use std::time::Duration;

fn main() -> ExitCode {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "slopgate".into());
    let first = args.next();
    if first.as_deref() == Some("__worker") {
        return worker(args.collect());
    }
    let mut full = vec![program];
    if let Some(first) = first {
        full.push(first);
    }
    full.extend(args);
    slopgate::cli::run_from(full)
}

fn worker(args: Vec<String>) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("sleep") => {
            let secs: u64 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(30);
            thread::sleep(Duration::from_secs(secs));
            ExitCode::SUCCESS
        }
        Some("tree") => {
            let pid_file = args.get(1).cloned().unwrap_or_else(|| "child.pid".into());
            thread::sleep(Duration::from_millis(50));
            match env::current_exe() {
                Ok(exe) => match Command::new(&exe).args(["__worker", "sleep", "60"]).spawn() {
                    Ok(child) => {
                        let _ = std::fs::write(&pid_file, child.id().to_string());
                    }
                    Err(err) => {
                        let _ = std::fs::write(
                            format!("{pid_file}.err"),
                            format!("spawn {exe:?}: {err}"),
                        );
                    }
                },
                Err(err) => {
                    let _ =
                        std::fs::write(format!("{pid_file}.err"), format!("current_exe: {err}"));
                }
            }
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        Some("echo") => {
            println!(
                "{}",
                args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")
            );
            ExitCode::SUCCESS
        }
        Some("env") => {
            for (key, value) in env::vars() {
                if key.contains("TOKEN")
                    || key.contains("SECRET")
                    || key == "SLOPGATE_RUN"
                    || key == "PATH"
                {
                    println!("{key}={value}");
                }
            }
            ExitCode::SUCCESS
        }
        Some("flood") => {
            let n: usize = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(100_000);
            let chunk = vec![b'x'; 1024];
            use std::io::Write;
            let mut out = std::io::stdout();
            for _ in 0..(n / 1024).max(1) {
                if out.write_all(&chunk).is_err() || out.flush().is_err() {
                    break;
                }
            }
            ExitCode::SUCCESS
        }
        _ => ExitCode::from(2),
    }
}
