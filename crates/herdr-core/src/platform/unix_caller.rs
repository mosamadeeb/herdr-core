//! Who is at the other end of a socket: whether the system confines that process.

use super::Caller;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};

pub(crate) fn caller(stream: &super::Stream) -> Caller {
    of(stream.as_fd())
}

pub(crate) fn reader_caller(read: &super::AsyncRead) -> Caller {
    of(read.as_ref().as_fd())
}

#[cfg(target_os = "macos")]
fn of(socket: BorrowedFd) -> Caller {
    /// One run of one process: a later one with the same number has another version.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Token([u32; 8]);
    unsafe extern "C" {
        fn sandbox_check_by_audit_token(
            token: Token,
            operation: *const libc::c_char,
            kind: libc::c_int,
            ...
        ) -> libc::c_int;
    }
    let mut token = Token::default();
    let mut size = size_of::<Token>() as libc::socklen_t;
    let got = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            (&raw mut token).cast(),
            &raw mut size,
        )
    };
    if got != 0 || size as usize != size_of::<Token>() {
        return Caller::Unknown;
    }
    match unsafe { sandbox_check_by_audit_token(token, std::ptr::null(), 0) } {
        0 => Caller::Free,
        1 => Caller::Sandboxed(token.0[5]),
        _ => Caller::Unknown,
    }
}

#[cfg(target_os = "linux")]
fn of(socket: BorrowedFd) -> Caller {
    let mut peer: libc::ucred = unsafe { std::mem::zeroed() };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    let got = unsafe {
        libc::getsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut peer).cast(), &raw mut size)
    };
    match u32::try_from(peer.pid) {
        Ok(pid) if got == 0 && pid > 0 && std::fs::exists(format!("/proc/{pid}/status")).unwrap_or(false) => {
            match super::sandboxed(pid) {
                true => Caller::Sandboxed(pid),
                false => Caller::Free,
            }
        }
        _ => Caller::Unknown,
    }
}
