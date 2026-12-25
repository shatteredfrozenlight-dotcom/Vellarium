# Vellarium

*Secure documents and spreadsheets for Linux*

**An offline, encrypted word processor and spreadsheet.** Nothing leaves your computer, and every
document and workbook you keep is sealed with your passphrase.

One passphrase opens both. Start Vellarium, unlock it, and File › Home offers **Blank document** or
**Blank spreadsheet**. A spreadsheet opens in Vellarium Sheets, already unlocked, and when you lock either
one, the other locks too. Documents are saved as `.vellarium` files and workbooks as `.vsheet` files, in the
same vault and with the same encryption.

**Voice typing.** Press **Dictate** (Home tab) and talk: your words are typed at the cursor. Say **"done"**
and Vellarium makes the small grammar and spacing fixes it's sure of (a repeated word, a or an, a
missing capital, extra spaces), underlines words to check, and listens for format commands: "title
Spring plans", "heading two Costs", "make the first line a heading", "font Garamond", "size 14", "bold
that", "center that", "bullet list", "new paragraph", "undo that", "save". Say **"dictate"** to type
again, or **"stop"**. Speech is recognised on your computer by OpenAI's Whisper base model, which the
installer downloads once (about 290 MB, checked against pinned SHA-256 fingerprints); nothing is sent
anywhere, and in the sandbox the microphone is only reachable when you turned voice typing on.

Vellarium is a hardened fork of [WordCraft](https://github.com/storytold/wordcraft), the open-source word
processor written in Rust by the ArtCraft team. It keeps WordCraft's editor (Word, OpenDocument, PDF and more,
with real page layout), removes every path to the network, and adds an encrypted document vault and a dark
glass interface. The spreadsheet, Vellarium Sheets, is a fork of
[GridCraft](https://github.com/storytold/gridcraft) from the same team, hardened the same way (it lives in
`sheets/`).

![The editor with the Print Preview pane](docs/screenshots/editor-print-preview.png)

> **Status: early.** Vellarium works and is tested, but it hasn't had an independent security review yet.
> Read [What Vellarium protects against](#what-vellarium-protects-against) before you trust it with anything
> that matters, and keep backups.

## What's different from WordCraft

**Offline, by construction**

- The updater, font and language-pack downloads, Zotero, the AI-agent link and the remote-control port
  are removed from the build, not just switched off. A dependency policy (`deny.toml`) fails the
  dependency check if any HTTP or TLS library comes back.
- Vellarium can't open a web browser: that part isn't compiled in. Clicking a web link in a document copies
  it to the clipboard instead, so you decide where it goes.
- Read Aloud talks to the speech service only over a local socket, never TCP.
- Saved Word files name the app as "Vellarium".

**Sandboxed**

The menu entry and the `vellarium` command start Vellarium inside a sandbox (bubblewrap), so even a bug
in the app can't reach much:

- No network at all, not even to other programs on your own computer.
- Your home folder is replaced by an empty one. The app sees its vault, its settings, your fonts and only
  the folders you list in `~/.config/vellarium/folders`: at first `~/Documents` (read and write) and
  `~/Downloads` (read only). Add a line such as `rw ~/Writing` to share another folder, then restart.
- The app can't change that list or its own program file, gains no privileges, and can't see other
  programs. A system-call filter (seccomp) also shuts off kernel features a word processor never uses.
- Optional second layer: an AppArmor profile, which the kernel enforces however the app is started
  (`sandbox/apparmor/vellarium-apparmor`; see [sandbox/README.md](sandbox/README.md)).
- The file dialog is Vellarium's own, showing only those folders. Screen readers don't work inside the
  sandbox; if you use one, see [SECURITY.md](SECURITY.md) for running without it.

**The vault**

- On first start you create a passphrase; after that Vellarium opens only once it is unlocked.
- New documents are saved as `.vellarium` files in your vault folder (`~/.local/share/vellarium/vault`).
  A `.vellarium` file is a normal Word document sealed in memory before anything touches the disk:
  Argon2id unwraps a random master key, and each file gets its own key (XChaCha20-Poly1305).
  A changed or damaged file is refused.
- **Lock Vellarium** (File menu) wipes the key from memory and covers the window; it also locks itself
  after 15 idle minutes (File › Options › General).
- **Passphrase** (File menu) changes the passphrase without re-encrypting your documents.
- Crash-recovery copies are sealed too, and vault documents are kept off the recent-files list.
- There is no reset. If you forget the passphrase, nobody can open your documents, including you.

**Spelling and languages**

`install.sh` builds in the spelling dictionaries (English: US, UK, Canada, Australia), hyphenation
(English, German, Polish, Portuguese, Italian) and the interface translations from
[craft-i18n](https://github.com/storytold/craft-i18n), at the version in `craft-i18n.rev`. They're part
of the program, so nothing is ever downloaded later. Other languages' spelling dictionaries are
copyleft-licensed and aren't included.

**Sharing**

Export to `.docx`, `.odt`, `.rtf`, PDF, HTML, Markdown, plain text or LaTeX whenever you want a copy
someone else can read. Those copies are ordinary, unencrypted files.

**The look**

Eight dark glass themes (Graphite · Ember, Obsidian · Aurora, Onyx · Gold and more) with adjustable
transparency, glow and accent colour, a live **Print Preview** pane (the Preview button, top right),
and a text-contrast check that keeps every theme readable.

| Unlock | File menu |
|---|---|
| ![Unlock screen](docs/screenshots/unlock.png) | ![File menu with Lock Vellarium](docs/screenshots/file-menu.png) |

## Install from a release

Each release on the [Releases page](https://github.com/shatteredfrozenlight-dotcom/Vellarium/releases)
has a ready-built archive for 64-bit PCs (Ubuntu 22.04 / Linux Mint 21 or newer):

```sh
sha256sum -c vellarium-*-linux-x86_64.tar.xz.sha256     # check the download
tar xf vellarium-*-linux-x86_64.tar.xz && cd vellarium-*-linux-x86_64
sh install.sh
```

The installer sets up the sandbox, the menu entry and the `vellarium` command, and offers the fonts.

## Install (build from source)

Tested on Linux Mint 22 / Ubuntu 24.04.

1. Install Rust 1.95 or newer from [rustup.rs](https://rustup.rs).
2. Clone and run the installer:

   ```sh
   git clone https://github.com/shatteredfrozenlight-dotcom/Vellarium.git
   cd Vellarium
   sh install.sh --with-deps
   ```

   `--with-deps` installs the build libraries with `apt` (it asks for your password). The installer builds
   Vellarium, sets up the sandbox, adds it to your applications menu and a `vellarium` command, and offers a set of about 50 free fonts
   (including look-alikes for Times New Roman, Arial, Calibri and Cambria, so shared Word files keep their
   layout).

The first build takes a while. Some C++ parts need about 1.8 GB of memory per job; the installer picks the
job count from your free memory and retries one job at a time if it runs out.

**Disk space:** the build needs about 4 GB while it runs. Afterwards the installer keeps just the program
(about 200 MB) in `bin/` and offers to delete the build folder. Rust also keeps about 2 GB of downloaded
library sources in `~/.cargo`, shared with any other Rust project; if you don't build other Rust programs,
`rm -rf ~/.cargo/registry/cache ~/.cargo/git/db` frees most of it (the next build downloads them again).

## What Vellarium protects against

**It protects:** documents at rest on your disk; a lost or stolen laptop (with Vellarium closed or locked);
someone reading your files or recovery copies while Vellarium is locked; documents leaking over the network
from inside Vellarium.

**It doesn't (yet) protect against:**

- Malware already running as your user while Vellarium is unlocked: it can read the screen and memory.
- Copies you export. `.docx`, PDF and other exports are readable files by design.
- File *names* in the vault folder, which aren't encrypted (their contents are).
- Printing and the clipboard, which go through the system as usual.
- Bugs in the document importers. Opening an untrusted Word file is the riskiest thing a word processor does.
  The sandbox limits what a bad file could reach to the vault and the folders you share.

See [SECURITY.md](SECURITY.md) for details and how to report a problem.

## Building and testing

```sh
cargo build --release -p wordcraft        # the app (the binary is still called `wordcraft`)
cargo test -p wordcraft-engine            # document engine, vault and export tests
cargo test -p wordcraft-ui-egui --lib     # interface tests
cargo deny check bans sources licenses    # no network crates, allowed licenses only
```

The install script builds with the language data (`CRAFT_I18N_DIR`). Running the interface tests with
it also needs the fonts those tests draw with: a checkout of
[craft-fonts](https://github.com/storytold/craft-fonts) in `CRAFT_FONTS_DIR`.

`vendor/` holds two framework crates patched for Vellarium: the font store without its HTTP client, and the
dock panes on the glass surface. `crates/vellarium-crypt` is the vault's encryption.

## Credits and licence

Vellarium is based on **WordCraft** by the ArtCraft team and the WordCraft contributors, and uses their
craft-libs framework. Vellarium is not affiliated with or endorsed by the ArtCraft team.

Like WordCraft, Vellarium is licensed under either of

- the [MIT License](LICENSE-MIT), or
- the [Apache License, Version 2.0](LICENSE-APACHE),

at your option. Bundled third-party material (fonts and more) keeps its own licence; see [NOTICE](NOTICE)
and [ATTRIBUTION.md](ATTRIBUTION.md). The ArtCraft name and logos are trademarks of the ArtCraft team and
are not part of this repository.

Unless you say otherwise, any contribution you submit for inclusion in Vellarium is licensed as above,
without any additional terms or conditions.
