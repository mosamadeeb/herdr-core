//! A program that ran inside a sandbox comes back inside it, or not at all.
//!
//! The command to resume is the program's own word. A program in a sandbox knows nothing of the wrapper around it
//! (`nono run --profile work -- pi` reports `pi --session …`), and it could name any command at all. So nothing about the
//! sandbox comes from the report: the wrapper's command line and folder are read from the system, from the wrapper's own
//! process, and the reported command only takes the place of what stood after its `--`.
use super::Identity;
use crate::platform::{self, ProcessState};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Programs that run another one in a sandbox and stay as its parent.
const WRAPPERS: &[&str] = &["nono", "bwrap", "firejail", "sandbox-exec"];
const INTERPRETERS: &[&str] = &["sh", "bash", "zsh", "dash", "fish"];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(super) enum Inside {
    /// Saved by a core that didn't look.
    #[default]
    Unknown,
    Nothing,
    /// Up to and including its `--`, and the folder it was started in (which may be what it grants access to).
    Wrapper {
        argv: Vec<String>,
        cwd: String,
    },
    /// A sandbox we can't set up again.
    Sandbox,
}

/// A name as people type it: without folders, and without what Nix makes of a wrapped program (`.nono-wrapped`).
fn name(word: &str) -> &str {
    let name = Path::new(word).file_name().and_then(|s| s.to_str()).unwrap_or(word);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    name.strip_prefix('.').and_then(|s| s.strip_suffix("-wrapped")).unwrap_or(name)
}

/// None: not a wrapper. Some(None): one whose command can't be told from its options.
fn prefix(argv: &[String]) -> Option<Option<Vec<String>>> {
    let is =
        |list: &[&str], word: Option<&String>| word.is_some_and(|w| list.contains(&name(w.trim_start_matches('-'))));
    // A wrapper that is a script: its interpreter comes first.
    let argv = if is(INTERPRETERS, argv.first()) && is(WRAPPERS, argv.get(1)) { &argv[1..] } else { argv };
    is(WRAPPERS, argv.first()).then(|| argv.iter().position(|arg| arg == "--").map(|end| argv[..=end].to_vec()))
}

/// What `owner` runs in. `ancestors` go from its parent to the terminal's first process.
pub(super) fn around(owner: Identity, ancestors: &[Identity]) -> Inside {
    // The outermost one holds everything inside it.
    for process in ancestors.iter().rev() {
        let command = crate::foreground::command(process.pid as i32);
        // The process read is still the one the family was made of.
        let same = matches!(platform::resume_process(process.pid), ProcessState::Alive(p) if p.identity == *process);
        let Some((argv, cwd)) = command.filter(|_| same) else { return Inside::Sandbox };
        match prefix(&argv) {
            Some(Some(argv)) => return Inside::Wrapper { argv, cwd },
            Some(None) => return Inside::Sandbox,
            None => {}
        }
    }
    // Wrappers that replace themselves with the program leave no process to read.
    if platform::sandboxed(owner.pid) && !platform::sandboxed(std::process::id()) {
        Inside::Sandbox
    } else {
        Inside::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(Into::into).collect()
    }

    #[test]
    fn a_wrapper_is_known_by_its_name_and_ends_at_its_dashes() {
        let kept = |line: &str| prefix(&words(line)).map(|p| p.map(|p| p.join(" ")));
        let nono = "nono run --profile work --allow-cwd --";
        assert_eq!(kept(&format!("{nono} pi --session x -- y")).unwrap().as_deref(), Some(nono));
        assert_eq!(
            kept("/nix/store/x/bin/.nono-wrapped run -- pi").unwrap().unwrap(),
            "/nix/store/x/bin/.nono-wrapped run --"
        );
        assert_eq!(kept("/bin/sh /home/me/bin/nono run -- pi").unwrap().unwrap(), "/home/me/bin/nono run --");
        assert_eq!(kept("nono run --profile work pi"), Some(None));
        assert_eq!(kept("sandbox-exec -f rules.sb pi"), Some(None));
        for other in ["zsh -il", "-zsh", "node /opt/pi/cli.js -- nono run", "sh -c nono", "env nono run -- pi"] {
            assert_eq!(kept(other), None, "{other}");
        }
    }

    #[test]
    fn a_record_of_an_older_core_says_nothing_about_a_sandbox() {
        assert_eq!(Inside::default(), Inside::Unknown);
    }
}
