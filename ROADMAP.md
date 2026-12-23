# Vellarium roadmap

Done: offline build (no network code), encrypted vault with `.vellarium` documents, sealed crash recovery,
lock and auto-lock, passphrase change, glass themes, Print Preview pane, export to the common formats.

Next, roughly in order:

1. **Confinement.** An AppArmor profile and a bubblewrap launcher, so that even a bug in a document
   importer can't reach the network or files outside your documents.
2. **Plaintext leaks.** Check printing, the clipboard and temporary files for unencrypted copies.
3. **Unlocking.** Optional security key (FIDO2) unlock.
4. **Spell check** languages bundled, since Vellarium can't download them.
5. **Packaging.** A prebuilt release, so you don't need to build from source.
6. **Independent review** of the encryption and its use.

WordCraft's own roadmap is kept in [docs/wordcraft-roadmap.md](docs/wordcraft-roadmap.md) for reference.
