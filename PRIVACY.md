# Privacy

Vellarium collects nothing and sends nothing. It has no network code: no telemetry, no crash reports, no update
checks, no downloads, no accounts.

## What Vellarium keeps on your computer

- **Your documents**, where you save them. `.vellarium` files in the vault folder
  (`~/.local/share/vellarium/vault`) are encrypted; exports (`.docx`, PDF and others) are not.
- **The vault's key file** (`vault.meta`): a salt, the key-derivation settings and the master key
  encrypted under your passphrase. Never the passphrase itself.
- **Crash-recovery copies** of open documents (`~/.config/wordcraft/recovery`), encrypted by the vault.
- **Settings** (`~/.config/wordcraft`): your preferences, theme, the author name and initials you enter,
  your custom dictionary, and recently opened files. Vault documents are never added to the recent list.
- **Diagnostic logs**, kept locally and never sent anywhere. They record what the app did (errors,
  graphics, timings), not your document names or text.

Deleting those folders removes everything Vellarium has stored.
