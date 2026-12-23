# Privacy

Vellum collects nothing and sends nothing. It has no network code: no telemetry, no crash reports, no update
checks, no downloads, no accounts.

## What Vellum keeps on your computer

- **Your documents**, where you save them. `.vellum` files in the vault folder
  (`~/.local/share/vellum/vault`) are encrypted; exports (`.docx`, PDF and others) are not.
- **The vault's key file** (`vault.meta`): a salt, the key-derivation settings and the master key
  encrypted under your passphrase. Never the passphrase itself.
- **Crash-recovery copies** of open documents (`~/.config/wordcraft/recovery`), encrypted by the vault.
- **Settings** (`~/.config/wordcraft`): your preferences, theme, the author name and initials you enter,
  your custom dictionary, and recently opened files. Vault documents are never added to the recent list.
- **Diagnostic logs**, kept locally and never sent anywhere.

Deleting those folders removes everything Vellum has stored.
