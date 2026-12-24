# Vellarium roadmap

Done: offline build (no network code), the sandbox, encrypted vault with `.vellarium` documents, sealed crash recovery,
lock and auto-lock, passphrase change, glass themes, Print Preview pane, export to the common formats.

Next, roughly in order:

1. **Confinement.** Done: the bubblewrap sandbox (no network; only the vault and the folders you list)
   with a system-call filter. The AppArmor profile is written and compiles; next it needs a run on a
   real AppArmor system in complain mode before blocking is turned on.
2. **Plaintext leaks.** Done: checked logs, settings, temporary files, recovery copies and printing;
   clipboard cleared on lock; vault documents get plain names; "Open with" for embedded files is off.
3. **Unlocking.** Optional security key (FIDO2) unlock.
4. **Spell check.** Done: the installer builds in craft-i18n's dictionaries, hyphenation and
   translations. More languages need dictionaries with licences that allow bundling.
5. **Packaging.** The release workflow builds an archive for each version tag; the first release is
   next.
6. **Independent review** of the encryption and its use.

WordCraft's own roadmap is kept in [docs/wordcraft-roadmap.md](docs/wordcraft-roadmap.md) for reference.
