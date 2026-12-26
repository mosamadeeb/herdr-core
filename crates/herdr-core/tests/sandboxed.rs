#![cfg(unix)]
//! A program in a sandbox that reaches our socket gets nothing that lies outside of its sandbox.

mod common;

use common::*;
use std::process::Command;

/// Whether the tests run in a sandbox themselves: then no other one can be begun, and none is needed.
fn in_sandbox() -> bool {
    match cfg!(target_os = "macos") {
        true => !Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success()),
        false => std::fs::read_to_string("/proc/self/status").is_ok_and(|s| s.contains("NoNewPrivs:\t1")),
    }
}

fn quoted(script: &str) -> String {
    format!("'{}'", script.replace('\'', "'\\''"))
}

/// `hc` as a program in a sandbox calls it.
fn boxed(s: &Session, args: &[&str]) -> (i32, serde_json::Value) {
    let mut cmd = match (in_sandbox(), cfg!(target_os = "macos")) {
        (true, _) => s.cmd(),
        (_, true) => {
            let mut cmd = s.program("/usr/bin/sandbox-exec");
            cmd.args(["-p", "(version 1)(allow default)"]).arg(&s.bin);
            cmd
        }
        _ => {
            let mut cmd = s.program("setpriv");
            cmd.arg("--no-new-privs").arg(&s.bin);
            cmd
        }
    };
    let out = cmd.arg("--json").args(args).stdin(std::process::Stdio::null()).output().unwrap();
    let text = if out.status.success() { &out.stdout } else { &out.stderr };
    (out.status.code().unwrap_or(-1), serde_json::from_slice(text).unwrap_or_default())
}

fn config(s: &Session, toml: &str) {
    let path = s.root.join("config/herdr-core/config.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, toml).unwrap();
}

/// A core that guards itself, though the tests may have put it into a sandbox.
fn guarded() -> Session {
    let mut s = Session::new();
    s.env.push(("HC_SANDBOX_GUARD".into(), "on".into()));
    config(&s, "sandboxed_programs = \"allow\"\n");
    s
}

#[test]
fn a_program_in_a_sandbox_starts_types_reads_and_ends_nothing() {
    let s = guarded();
    let t = run(&s, &["sh", "-c", "echo moonlight; exec cat"]);
    wait_until("output", || s.json(&["read", &t])["text"].as_str().unwrap().contains("moonlight"));
    config(&s, "");
    let file = s.root.join("made").display().to_string();
    for args in [
        &["run", "--bg", "touch", &file][..],
        &["exec", "touch", &file],
        &["file", "write", &file],
        &["send", &t, "ebb"],
        &["keys", &t, "enter"],
        &["interrupt", &t],
        &["read", &t],
        &["label", &t, "a=b"],
        &["wait", &t, "--output", "moon"],
        &["kill", &t],
        &["server", "stop"],
        &["machine", "rm", "box"],
    ] {
        let (code, said) = boxed(&s, args);
        assert_eq!(said["error"]["kind"], "sandboxed", "{args:?}: {code} {said}");
        assert!(!said.to_string().contains("moonlight"), "{args:?}: {said}");
    }
    assert!(!s.root.join("made").exists());
    assert_eq!(boxed(&s, &["ls"]).0, 0);
    let features = || {
        let mut stream = std::os::unix::net::UnixStream::connect(s.socket()).unwrap();
        std::io::Write::write_all(&mut stream, b"{\"id\":1,\"method\":\"hello\",\"params\":{}}\n").unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(stream), &mut line).unwrap();
        line
    };
    assert!(features().contains("refuses_sandboxed"));
    assert_eq!(boxed(&s, &["get", &t]).1["state"], "live");
    config(&s, "sandboxed_programs = \"allow\"\n");
    assert!(!features().contains("refuses_sandboxed"));
    assert!(boxed(&s, &["read", &t]).1["text"].as_str().unwrap().contains("moonlight"));
}

#[test]
fn its_own_terminal_it_reads_and_labels() {
    let s = guarded();
    let other = run(&s, &["sleep", "100"]);
    let (hc, out) = (s.bin.display().to_string(), s.root.join("out").display().to_string());
    // The program waits for its config: until then it could do everything.
    let script = format!(
        "while [ ! -e '{out}.go' ]; do sleep 0.05; done; '{hc}' label \"$HC_TERMINAL_ID\" tide=high >'{out}.own' 2>&1; '{hc}' label {other} tide=high >'{out}.other' 2>&1; \
         '{hc}' send \"$HC_TERMINAL_ID\" x >'{out}.send' 2>&1; touch '{out}.done'; exec sleep 100"
    );
    let script = match cfg!(target_os = "macos") && !in_sandbox() {
        true => format!("exec /usr/bin/sandbox-exec -p '(version 1)(allow default)' sh -c {}", quoted(&script)),
        false if in_sandbox() => script,
        false => format!("exec setpriv --no-new-privs sh -c {}", quoted(&script)),
    };
    let t = run(&s, &["sh", "-c", &script]);
    config(&s, "");
    std::fs::write(format!("{out}.go"), "").unwrap();
    wait_until("its calls", || std::path::Path::new(&format!("{out}.done")).exists());
    let said = |of: &str| std::fs::read_to_string(format!("{out}.{of}")).unwrap();
    assert!(!said("own").contains("sandboxed"), "{}", said("own"));
    assert!(
        said("other").contains("sandboxed") && said("send").contains("sandboxed"),
        "{} {}",
        said("other"),
        said("send")
    );
    config(&s, "sandboxed_programs = \"allow\"\n");
    assert_eq!(s.json(&["get", &t])["labels"]["tide"], "high");
    assert!(s.json(&["get", &other])["labels"]["tide"].is_null());
}
