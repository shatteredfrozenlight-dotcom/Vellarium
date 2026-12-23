# The sandbox

`vellarium-sandbox` starts Vellarium inside [bubblewrap](https://github.com/containers/bubblewrap).
`install.sh` makes it the menu entry and the `vellarium` command. What it allows and why is written at
the top of the script; [SECURITY.md](../SECURITY.md) has the summary.

- **Choose folders** in `~/.config/vellarium/folders` (made on first start): one per line, `rw` or `ro`
  first, then the folder. Restart Vellarium after a change.
- **Check** whether the sandbox can start on this computer: `sandbox/vellarium-sandbox --check`
  (exit code 0 means yes).
- **See the exact sandbox** it builds: `VELLARIUM_SANDBOX_DEBUG=1 vellarium`.
- **Another program file**: `VELLARIUM_BIN=/path/to/wordcraft vellarium`.

Files opened from the file manager must be in the vault or a shared folder; anything else isn't visible
inside the sandbox.
