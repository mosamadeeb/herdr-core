# herdr-core in Termux

Termux is an Android terminal app with its own packages. A herdr-core running in Termux gives a phone terminals of
its own, which an app on the phone reaches over SSH to `127.0.0.1` (Termux's `sshd`, port 8022, key login only).

## What does not work

* **The upstream release.** `releases.herdr.dev/core/<v>/herdr-core-linux-aarch64.tar.gz` is a static, non-PIE musl
  executable. On Android every program is started through the system linker, which only takes PIE files
  (`has unexpected e_type: 2`). `install.sh` then says the download "does not run on this machine".
* **Termux's package list** (`pkg search herdr`): there is no herdr package.

## Route 1: cross-compile with the Android NDK (used, works)

`sh build.sh` (see its header for the environment). The result is a bionic PIE `aarch64-linux-android` binary of
about 23.5 MB (thin LTO; 28.5 MB without LTO). The changes it needs are the commits on branch `ws/termux`:

1. `ghostty-vt`: libghostty-vt is built by Zig for `aarch64-linux-android.<api>`, with the NDK found through
   `ANDROID_NDK_HOME` (Ghostty's `pkg/android-ndk`). API 28 is the lowest Zig's runtime links at.
2. `target_os = "linux"` cfgs also match `android`.
3. `libc::AT_EACCESS` does not exist for Android in the libc crate: `0x200`.
4. The login-shell capture used `/usr/bin:/bin` and `/tmp`: on Android they are `$PREFIX/bin:/system/bin` and `$TMPDIR`.
5. `std::env::current_exe()` returns `/apex/com.android.runtime/bin/linker64` for every program (all are started by
   the linker), so the core ran `linker64 serve` to start itself. `platform::current_exe()` takes argv[0] instead.

Install: `cp herdr-core ~/.local/bin/herdr-core; chmod 755` inside Termux (the app's machine entry finds it there).

## Route 2: build inside Termux (`pkg install rust`; not tried)

`pkg install rust clang cmake` offers rust 1.100 and builds natively on the phone, but needs about a gigabyte of
packages plus a Zig 0.16 for libghostty-vt, which Termux does not package. Cross-compiling is the practical route.

## Running it

The core wants a runtime dir and a state dir it can write; over SSH from the app these are given in the machine's
environment (`XDG_RUNTIME_DIR=$PREFIX/tmp/hc-run`, `HOME`, `TMPDIR`, `SHELL`), and `LD_PRELOAD` set to the empty string.
Termux's sshd sessions preload its exec shim (`libtermux-exec-ld-preload.so`); with it the core and its terminal
holder disagree about which build they are ("no holder: holder build ... is not current") and `hc run` fails.
An empty `LD_PRELOAD` avoids it. Tested: start, `hc run --bg bash`, `hc ls`, `hc read` over SSH from outside the phone.
