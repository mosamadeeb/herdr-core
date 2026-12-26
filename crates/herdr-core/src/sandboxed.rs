//! What a program in a sandbox may ask for. The core runs outside of it, so a program that a sandbox lets talk to our
//! socket could run, type and read anything here. On a Mac every sandbox with a network lets it: there a connection to a
//! socket counts as network. `sandboxed_programs = "allow"` in config.toml lifts it; a core that is in a sandbox itself has
//! nothing to give that its callers lack.

use crate::platform::{self, Caller, ProcessState};
use crate::rpc::RpcError;
use crate::runtime::Core;
use serde_json::Value;

/// The process that connected; 0 when it was gone before it could be looked at.
pub struct Boxed(u32);

/// `None`: it may do everything.
pub fn boxed(core: &Core, caller: Caller) -> Option<Boxed> {
    let pid = match caller {
        Caller::Free => return None,
        Caller::Sandboxed(pid) => pid,
        Caller::Unknown => 0,
    };
    refused(core).then_some(Boxed(pid))
}

/// Whether programs in a sandbox are refused; `hello` says so as a feature.
pub fn refused(core: &Core) -> bool {
    guarded() && core.settings().sandboxed_programs.as_deref() != Some("allow")
}

/// Whether we are outside. `HC_SANDBOX_GUARD=on` is for tests, which may run in a sandbox themselves.
fn guarded() -> bool {
    std::env::var_os("HC_SANDBOX_GUARD").is_some_and(|v| v == "on") || !platform::sandboxed(std::process::id())
}

impl Boxed {
    pub fn check(&self, core: &Core, method: &str, params: &Value) -> Result<(), RpcError> {
        let may = match method {
            "hello" => params["framed"] != true,
            "server.status" | "templates.list" | "terminal.list" | "terminal.get" | "machine.list" | "rpc.discover" => {
                true
            }
            "terminal.wait" => params["output"].is_null() || self.own(core, &params["terminal"]),
            "terminal.read" | "terminal.label" | "terminal.keep" => self.own(core, &params["terminal"]),
            _ => false,
        };
        may.then_some(()).ok_or_else(|| {
            RpcError::new(
                "sandboxed",
                format!("{method} is not open to a program in a sandbox"),
                "it can list and wait for terminals, and read and label its own; `sandboxed_programs = \"allow\"` in ~/.config/herdr-core/config.toml opens the rest",
            )
        })
    }

    /// Whether the terminal named is the one this program runs in, by the system's word and not by its own.
    fn own(&self, core: &Core, terminal: &Value) -> bool {
        let Some(first) = terminal
            .as_str()
            .and_then(|address| crate::addr::local(address, &core.info.id, &core.info.name).ok())
            .and_then(|local| {
                let st = core.lock();
                st.reg.terminals.get(&st.reg.resolve(local).ok()?)?.pid
            })
        else {
            return false;
        };
        let mut pid = self.0;
        for _ in 0..64 {
            if pid == first {
                return true;
            }
            pid = match platform::resume_process(pid) {
                ProcessState::Alive(p) if p.parent > 1 => p.parent,
                _ => return false,
            };
        }
        false
    }
}
