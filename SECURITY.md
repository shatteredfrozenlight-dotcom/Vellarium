# Security

## Reporting a vulnerability

Please report security problems privately through GitHub:
**[Report a vulnerability](https://github.com/shatteredfrozenlight-dotcom/Vellarium/security/advisories/new)**
(Security tab › Advisories › Report a vulnerability).

Please don't open a public issue for a vulnerability until a fix is released. Useful to include: the
commit you built, your distribution, what an attacker can do and what they need (a crafted document,
access to your account…), and steps or a sample file that reproduce it.

If the problem is in WordCraft code Vellarium hasn't changed, please also tell the WordCraft project:
https://github.com/storytold/wordcraft/security.

## How Vellarium is built to be safe

- **Memory-safe language.** Vellarium is Rust, and the whole workspace forbids `unsafe` code
  (`unsafe_code = "forbid"`). Dependencies may contain unsafe code; C and C++ are used for text shaping
  (HarfBuzz) and a few system libraries.
- **No network code.** The updater, downloads, Zotero, the AI-agent link and the remote-control server
  are removed from the build. The font store is vendored without its HTTP client. `cargo deny check bans`
  fails if `ureq`, `rustls`, `reqwest`, `hyper`, `tokio`, `openssl` or similar come back. Vellarium can't
  open a web browser (eframe's `links` feature is off). Read Aloud uses Speech Dispatcher's Unix socket
  only, never TCP.
- **Encryption at rest** (`crates/vellarium-crypt`, `crates/engine/src/vault.rs`):
  - Argon2id (64 MiB, 3 passes; parameters are bounded when read back) derives a key that unwraps a
    random 256-bit master key. The passphrase is never stored.
  - Each `.vellarium` file has its own random key, sealed under the master key; the document is encrypted
    with XChaCha20-Poly1305. Any change to a file makes it fail to open.
  - Encryption happens in memory before the file is written; decryption happens in
    memory, and plaintext buffers are wiped when dropped.
  - Crash-recovery copies are sealed the same way.
  - Locking (by hand or after the idle time) wipes the key and covers the window.
  - The vault folder and its key file are owner-only (0700 / 0600).

- **Sandbox** (`sandbox/vellarium-sandbox`, bubblewrap): its own empty network; an empty home with only
  the vault, settings, fonts and the folders in `~/.config/vellarium/folders` (which the app can't change,
  and which refuses your whole home, folders above it and the settings folders); read-only system
  folders and program file; private `/tmp`; no capabilities, no new privileges, no other processes; a
  cleared environment; no D-Bus; no new user namespaces. Printing goes through the CUPS socket and Read Aloud through the speech
  service socket, when present. On Ubuntu 24.04-based systems that restrict user namespaces, the
  installer offers Ubuntu's own `bwrap-userns-restrict` AppArmor profile; without it the sandbox can't
  start and the installer says so.

- **System-call filter** (`crates/vellarium-seccomp`, installed by the sandbox): refuses debugging other
  processes, kernel modules, mounts and namespaces, keyrings, BPF, performance counters, io_uring, clock
  and host-name changes, terminal keystroke injection, unusual execution domains, and every socket but
  local Unix and netlink. Its test runs the filter in bubblewrap and checks both sides.
- **AppArmor profile** (`sandbox/apparmor/`, optional): no IP networking, files limited to the vault,
  settings, cache and shared folders, and only the printing and speech helpers may run. It applies
  however the program starts. It has been compiled but not yet run on a real AppArmor kernel, so it
  installs in complain mode (logging only) until you turn on blocking.

- **No stray readable copies** (checked by saving, exporting and printing in the sandbox, then searching
  every file left behind for the typed text): the log and settings hold no document names or text,
  crash-recovery copies are sealed, temporary files live in the sandbox's in-memory `/tmp`, and "Open
  with another app" for embedded files is off, since it wrote a readable copy for another program.
  Readable files appear only where you export them.

## Known limits

Be clear about what this does **not** protect against:

- **Malware running as you while Vellarium is unlocked** can read the screen, the keyboard and memory.
  Encryption at rest can't help there.
- **Exports are plain files.** `.docx`, `.odt`, PDF and the other share formats are unencrypted by design.
- **File names in the vault folder are visible**; only their contents are encrypted. Save suggests a
  plain name (Document1) for a vault document rather than its first words, and locking hides the
  document's name in the window title. Choose names that don't give anything away.
- **Printing** goes through the system's print service. CUPS keeps a copy of each printed document
  for a day by default (`/var/spool/cups`, readable only by the system). To have it delete them as soon
  as a job prints: `sudo cupsctl PreserveJobFiles=No`.
- **The clipboard** holds what you copy, like any app's. Locking Vellarium clears it if it still holds
  Vellarium's copy; a clipboard manager, if you run one, may already have kept its own.
- **Importers are the riskiest code.** Opening an untrusted Word, OpenDocument or RTF file exercises large
  parsers. Rust's memory safety removes whole classes of bugs, but not all. The sandbox limits what a bad
  document could reach; it can still read and change the vault and the folders you share, and use the
  display. The system-call filter narrows what it can ask the kernel for.
- **Screen readers don't work inside the sandbox.** They need the desktop message bus, which the
  sandbox leaves out. Letting it through safely needs a filtering proxy; the one Flatpak uses
  (`xdg-dbus-proxy`) can't handle Vellarium's D-Bus library in the version Ubuntu 24.04 and Mint 22
  ship, and has had filter-bypass advisories in 2026, so Vellarium doesn't use it. If you rely on a
  screen reader, run `bin/vellarium` directly: it's still offline and encrypted, and covered by the
  AppArmor profile if you install it, but without the sandbox.
- **Running the program directly** (`target/release/wordcraft`) skips the sandbox. The menu entry and the
  `vellarium` command use it.
- **No independent review yet.** The encryption design and its use haven't been audited by a third party.
- **There is no passphrase recovery.** A forgotten passphrase means the documents are gone.

## Checking it yourself

```sh
cargo deny check bans sources licenses                    # no network crates, allowed licences
cargo test -p wordcraft-engine --lib vault::              # vault tests (also: recovery::)
cargo test -p vellarium-crypt                                # the encryption crate's own tests
strace -f -e trace=socket,connect -o net.txt target/release/wordcraft   # then: grep AF_INET net.txt
```
