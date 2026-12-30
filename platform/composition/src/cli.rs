use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "Usage: erpx [--help|--version] [status|doctor]\n\nCommands:\n  status  Report local workspace inputs found from the current directory upward\n  doctor  Verify required local workspace files are readable\n\nOptions:\n  --help     Show this help\n  --version  Show version\n\nScope: offline local files only; not runtime health.\n";
const USAGE: &str = "error: invalid arguments\nUsage: erpx [--help|--version] [status|doctor]\n";
const SCOPE: &str = "scope: offline local files only; not runtime health\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmd {
    Help,
    Version,
    Status,
    Doctor,
}

struct Report {
    found: bool,
    manifest: bool,
    manifest_valid: bool,
    lock: bool,
    toolchain: bool,
    toolchain_valid: bool,
    target: bool,
}

fn parse(args: &[String]) -> Option<Cmd> {
    match args {
        [arg] if arg == "--help" => Some(Cmd::Help),
        [arg] if arg == "--version" => Some(Cmd::Version),
        [arg] if arg == "status" => Some(Cmd::Status),
        [arg] if arg == "doctor" => Some(Cmd::Doctor),
        _ => None,
    }
}

fn has_marker(path: &Path, marker: &str) -> bool {
    fs::read_to_string(path).is_ok_and(|text| text.contains(marker))
}

fn readable(path: &Path) -> bool {
    path.is_file() && fs::File::open(path).is_ok()
}

fn inspect(cwd: &Path) -> Report {
    let root = cwd
        .ancestors()
        .find(|dir| has_marker(&dir.join("Cargo.toml"), "[workspace]"));
    let Some(root) = root else {
        return Report {
            found: false,
            manifest: false,
            manifest_valid: false,
            lock: false,
            toolchain: false,
            toolchain_valid: false,
            target: false,
        };
    };
    let manifest = root.join("Cargo.toml");
    let toolchain_file = root.join("rust-toolchain.toml");
    Report {
        found: true,
        manifest: readable(&manifest),
        manifest_valid: has_marker(&manifest, "[workspace]"),
        lock: readable(&root.join("Cargo.lock")),
        toolchain: readable(&toolchain_file),
        toolchain_valid: has_marker(&toolchain_file, "[toolchain]"),
        target: root.join("target").is_dir(),
    }
}

fn word(present: bool) -> &'static str {
    if present { "present" } else { "missing" }
}

fn render_status(report: &Report) -> String {
    format!(
        "workspace: {}\nCargo.toml: {}\nCargo.lock: {}\nrust-toolchain.toml: {}\ntarget: {}\n{SCOPE}",
        if report.found { "found" } else { "missing" },
        word(report.manifest),
        word(report.lock),
        word(report.toolchain),
        word(report.target),
    )
}

fn render_doctor(report: &Report) -> (bool, String) {
    let mut problems: Vec<&str> = Vec::new();
    if !report.found {
        problems.push("missing: workspace");
    }
    if !report.manifest {
        problems.push("missing: Cargo.toml");
    } else if !report.manifest_valid {
        problems.push("invalid: Cargo.toml");
    }
    if !report.lock {
        problems.push("missing: Cargo.lock");
    }
    if !report.toolchain {
        problems.push("missing: rust-toolchain.toml");
    } else if !report.toolchain_valid {
        problems.push("invalid: rust-toolchain.toml");
    }
    if problems.is_empty() {
        (
            true,
            format!(
                "doctor: ok\nworkspace: found\nCargo.toml: readable\nCargo.lock: readable\nrust-toolchain.toml: readable\n{SCOPE}"
            ),
        )
    } else {
        let mut text = String::from("doctor: failed\n");
        for problem in problems {
            text.push_str(problem);
            text.push('\n');
        }
        text.push_str(SCOPE);
        (false, text)
    }
}

fn execute(args: &[String], cwd: &Path) -> (u8, String, String) {
    match parse(args) {
        None => (2, String::new(), USAGE.to_owned()),
        Some(Cmd::Help) => (0, HELP.to_owned(), String::new()),
        Some(Cmd::Version) => (
            0,
            format!("erpx {}\n", env!("CARGO_PKG_VERSION")),
            String::new(),
        ),
        Some(Cmd::Status) => {
            let report = inspect(cwd);
            let code = if report.found { 0 } else { 1 };
            (code, render_status(&report), String::new())
        }
        Some(Cmd::Doctor) => {
            let (ok, text) = render_doctor(&inspect(cwd));
            if ok {
                (0, text, String::new())
            } else {
                (1, String::new(), text)
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let (code, out, err) = execute(&args, &cwd);
    print!("{out}");
    eprint!("{err}");
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn workspace(name: &str, lock: bool) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("erpx-cli-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
        if lock {
            fs::write(root.join("Cargo.lock"), "").unwrap();
        }
        fs::write(root.join("rust-toolchain.toml"), "[toolchain]\n").unwrap();
        root
    }

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn help_and_version() {
        let cwd = Path::new(".");
        let (code, out, err) = execute(&args(&["--help"]), cwd);
        assert_eq!(code, 0);
        assert_eq!(out, HELP);
        assert!(err.is_empty());
        let (code, out, err) = execute(&args(&["--version"]), cwd);
        assert_eq!(code, 0);
        assert_eq!(out, format!("erpx {}\n", env!("CARGO_PKG_VERSION")));
        assert!(err.is_empty());
    }

    #[test]
    fn invalid_args_never_echoed() {
        let cwd = Path::new(".");
        for values in [
            args(&[]),
            args(&["-h"]),
            args(&["help"]),
            args(&["status", "extra"]),
            args(&["--help", "extra"]),
            args(&["start"]),
            args(&["doctor", "--bogus-secret-arg"]),
        ] {
            let (code, out, err) = execute(&values, cwd);
            assert_eq!(code, 2);
            assert!(out.is_empty());
            assert_eq!(err, USAGE);
            assert!(!err.contains("bogus-secret-arg"));
            assert!(!err.contains("extra"));
        }
    }

    #[test]
    fn status_and_doctor_find_workspace_upward() {
        let root = workspace("ok", true);
        let nested = root.join("nested");
        let (code, out, err) = execute(&args(&["status"]), &nested);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert!(out.contains("workspace: found\n"));
        assert!(out.contains("Cargo.lock: present\n"));
        assert!(out.contains("target: missing\n"));
        assert!(out.contains(SCOPE));
        assert!(!out.contains(&root.display().to_string()));
        let (code, out, err) = execute(&args(&["doctor"]), &nested);
        assert_eq!(code, 0);
        assert!(err.is_empty());
        assert!(out.contains("doctor: ok\n"));
        assert!(out.contains(SCOPE));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn doctor_fails_without_lock_and_status_without_workspace() {
        let root = workspace("nolock", false);
        let (code, out, err) = execute(&args(&["doctor"]), &root);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert!(err.contains("doctor: failed\n"));
        assert!(err.contains("missing: Cargo.lock\n"));
        assert!(err.contains(SCOPE));
        assert!(!err.contains(&root.display().to_string()));
        fs::remove_dir_all(&root).unwrap();
        let empty =
            std::env::temp_dir().join(format!("erpx-cli-test-{}-empty", std::process::id()));
        let _ = fs::remove_dir_all(&empty);
        fs::create_dir_all(&empty).unwrap();
        let (code, out, _) = execute(&args(&["status"]), &empty);
        assert_eq!(code, 1);
        assert!(out.contains("workspace: missing\n"));
        fs::remove_dir_all(&empty).unwrap();
    }
}
