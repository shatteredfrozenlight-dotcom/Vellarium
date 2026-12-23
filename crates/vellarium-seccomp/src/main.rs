//! Writes the system-call filter for Vellarium's sandbox to standard output, as the classic BPF
//! program that bubblewrap's `--seccomp FD` installs on the app.
//!
//! The filter is a deny list, in the spirit of Flatpak's: everything a word processor needs keeps
//! working, and the calls answer "not permitted" (EPERM) for kernel features it never uses but that
//! an attacker inside a compromised app would reach for: debugging other processes, kernel modules,
//! mounts and namespaces, kernel keyrings, BPF, performance counters, io_uring, swap, the clock and
//! host name, terminal keystroke injection, and network sockets (only local Unix sockets and the
//! kernel's netlink device events stay open).
//!
//! Run by `sandbox/vellarium-sandbox` each time Vellarium starts, so the filter always matches the
//! computer's architecture (x86-64 or 64-bit ARM).

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen as Len, SeccompCmpOp as Op, SeccompCondition as Cond, SeccompFilter, SeccompRule, TargetArch,
};
use std::collections::BTreeMap;
use std::io::Write;

/// Calls that are refused whatever their arguments.
fn refused() -> Vec<i64> {
    let mut calls = vec![
        // Reading or controlling other processes.
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_kcmp,
        // Kernel code and the running kernel.
        libc::SYS_kexec_load,
        libc::SYS_kexec_file_load,
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_reboot,
        libc::SYS_syslog,
        libc::SYS_acct,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        libc::SYS_quotactl,
        // Mounts, root changes and namespaces (the sandbox is already set up when the app starts).
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_pivot_root,
        libc::SYS_chroot,
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_open_tree,
        libc::SYS_move_mount,
        libc::SYS_fsopen,
        libc::SYS_fsconfig,
        libc::SYS_fsmount,
        libc::SYS_fspick,
        libc::SYS_mount_setattr,
        libc::SYS_open_by_handle_at,
        // Kernel features with a long record of privilege-escalation bugs.
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_userfaultfd,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        // System settings.
        libc::SYS_settimeofday,
        libc::SYS_clock_settime,
        libc::SYS_clock_adjtime,
        libc::SYS_adjtimex,
        libc::SYS_sethostname,
        libc::SYS_setdomainname,
        libc::SYS_vhangup,
    ];
    #[cfg(target_arch = "x86_64")]
    calls.extend([libc::SYS_iopl, libc::SYS_ioperm, libc::SYS_uselib, libc::SYS_lookup_dcookie]);
    calls
}

const AF_UNIX: u64 = libc::AF_UNIX as u64;
const AF_NETLINK: u64 = libc::AF_NETLINK as u64;
/// The terminal ioctls that type into a terminal and control a virtual console (same on x86-64 and ARM).
const TIOCSTI: u64 = 0x5412;
const TIOCLINUX: u64 = 0x541C;
/// `personality` values that are harmless: the normal Linux one, 32-bit Linux, and a query.
const PERSONALITY_OK: [u64; 3] = [0, 8, 0xffff_ffff];

fn cond(arg: u8, op: Op, value: u64) -> Result<Cond, seccompiler::BackendError> {
    Cond::new(arg, Len::Dword, op, value)
}

/// The filter's rules: a call (with its conditions) listed here is refused.
fn rules() -> Result<BTreeMap<i64, Vec<SeccompRule>>, seccompiler::BackendError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = refused().into_iter().map(|call| (call, Vec::new())).collect();
    // Sockets other than local Unix sockets and netlink (device events): no network of any kind.
    rules.insert(libc::SYS_socket, vec![SeccompRule::new(vec![cond(0, Op::Ne, AF_UNIX)?, cond(0, Op::Ne, AF_NETLINK)?])?]);
    // Typing into the terminal that started the app, or controlling a virtual console.
    rules.insert(libc::SYS_ioctl, vec![SeccompRule::new(vec![cond(1, Op::Eq, TIOCSTI)?])?, SeccompRule::new(vec![cond(1, Op::Eq, TIOCLINUX)?])?]);
    // Execution domains other than the normal ones (some turn off address-space randomisation).
    rules.insert(libc::SYS_personality, vec![SeccompRule::new(PERSONALITY_OK.iter().map(|&v| cond(0, Op::Ne, v)).collect::<Result<_, _>>()?)?]);
    Ok(rules)
}

/// The compiled filter for this computer's architecture.
fn program() -> Result<BpfProgram, String> {
    let arch = TargetArch::try_from(std::env::consts::ARCH).map_err(|e| format!("unsupported architecture: {e}"))?;
    let rules = rules().map_err(|e| e.to_string())?;
    let filter = SeccompFilter::new(rules, SeccompAction::Allow, SeccompAction::Errno(libc::EPERM as u32), arch).map_err(|e| e.to_string())?;
    filter.try_into().map_err(|e: seccompiler::BackendError| e.to_string())
}

/// The program as the bytes the kernel reads: each instruction is code (u16), jt (u8), jf (u8), k (u32),
/// in the machine's byte order.
fn bytes(program: &BpfProgram) -> Vec<u8> {
    let mut out = Vec::with_capacity(program.len() * 8);
    for ins in program {
        out.extend_from_slice(&ins.code.to_ne_bytes());
        out.push(ins.jt);
        out.push(ins.jf);
        out.extend_from_slice(&ins.k.to_ne_bytes());
    }
    out
}

fn main() -> std::process::ExitCode {
    match program() {
        Ok(program) => {
            let mut stdout = std::io::stdout().lock();
            if stdout.write_all(&bytes(&program)).and_then(|()| stdout.flush()).is_err() {
                eprintln!("vellarium-seccomp: couldn't write the filter");
                return std::process::ExitCode::FAILURE;
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("vellarium-seccomp: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Runs `script` with sh inside bubblewrap with this filter installed. `None` only when bubblewrap
    /// can't start here at all (not installed, or user namespaces are restricted); a probe that starts and
    /// then fails is a test failure, not a skip.
    fn sandboxed(script: &str) -> Option<String> {
        let starts = Command::new("bwrap").args(["--unshare-user", "--ro-bind", "/", "/", "true"]).status();
        if !starts.is_ok_and(|s| s.success()) || !Command::new("python3").arg("-c").arg("1").status().is_ok_and(|s| s.success()) {
            return None;
        }
        let filter = std::env::temp_dir().join(format!("vellarium-seccomp-test-{}", std::process::id()));
        std::fs::write(&filter, bytes(&program().expect("the filter compiles"))).ok()?;
        // The shell opens the filter as descriptor 3 for bwrap, then removes the file.
        let out = Command::new("sh")
            .args([
                "-c",
                "exec 3<\"$1\"; rm -f \"$1\"; exec bwrap --unshare-all --unshare-user --disable-userns --die-with-parent \
                 --ro-bind / / --dev /dev --proc /proc --seccomp 3 sh -c \"$2\"",
                "sh",
            ])
            .arg(&filter)
            .arg(script)
            .output()
            .ok()?;
        let _ = std::fs::remove_file(&filter);
        assert!(out.status.success(), "the sandboxed probe failed: {}", String::from_utf8_lossy(&out.stderr));
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    #[test]
    fn compiles_for_both_supported_architectures() {
        for arch in [TargetArch::x86_64, TargetArch::aarch64] {
            let rules = rules().expect("the rules build");
            let filter = SeccompFilter::new(rules, SeccompAction::Allow, SeccompAction::Errno(libc::EPERM as u32), arch);
            let program: Result<BpfProgram, _> = filter.expect("the filter builds").try_into();
            assert!(program.is_ok_and(|p| !p.is_empty()), "{arch:?}");
        }
    }

    /// The filter refuses what it lists and leaves ordinary work alone. Needs bubblewrap and Python;
    /// skipped (with a note) where they can't run.
    #[test]
    fn refuses_escape_tools_and_keeps_ordinary_work() {
        let probe = r#"
python3 - <<'PY'
import socket, os, ctypes
libc = ctypes.CDLL(None, use_errno=True)
def ok(f):
    try: f(); return "allowed"
    except OSError as e: return "refused" if e.errno == 1 else "other:%d" % e.errno
print("inet", ok(lambda: socket.socket(socket.AF_INET, socket.SOCK_STREAM)))
print("inet6", ok(lambda: socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)))
print("unix", ok(lambda: socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)))
print("ptrace", "refused" if libc.ptrace(0, 0, 0, 0) == -1 and ctypes.get_errno() == 1 else "allowed")
print("unshare", "refused" if libc.unshare(0x10000000) == -1 and ctypes.get_errno() == 1 else "allowed")
print("keyctl", "refused" if libc.syscall(250 if os.uname().machine == "x86_64" else 219, 0, 0, 0, 0) == -1 and ctypes.get_errno() == 1 else "allowed")
print("personality-query", "allowed" if libc.personality(0xffffffff) != -1 else "refused")
print("personality-norandom", "refused" if libc.personality(0x0040000) == -1 and ctypes.get_errno() == 1 else "allowed")
f = open("/tmp/x", "w"); f.write("ok"); f.close(); print("file", open("/tmp/x").read() == "ok" and "allowed")
print("thread", __import__("threading").Thread(target=lambda: None).start() or "allowed")
PY
"#;
        let probe = probe.replace("/tmp/x", "/dev/shm/vellarium-seccomp-probe");
        let Some(out) = sandboxed(&probe) else {
            eprintln!("bubblewrap or python3 can't run here; skipping");
            return;
        };
        let get = |name: &str| out.lines().find_map(|l| l.strip_prefix(&format!("{name} "))).unwrap_or("missing").to_string();
        for refused in ["inet", "inet6", "ptrace", "unshare", "keyctl", "personality-norandom"] {
            assert_eq!(get(refused), "refused", "{refused}\n{out}");
        }
        for allowed in ["unix", "personality-query", "file", "thread"] {
            assert_eq!(get(allowed), "allowed", "{allowed}\n{out}");
        }
    }
}
