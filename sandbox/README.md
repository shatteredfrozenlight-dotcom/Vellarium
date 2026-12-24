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

## System-call filter

`vellarium-seccomp` (built by `install.sh`, next to the program) writes the filter each time the
sandbox starts; the list and the reasons are at the top of `crates/vellarium-seccomp/src/main.rs`. If it
can't run, the sandbox starts without the filter and says so on the terminal.

## AppArmor (optional second layer)

`apparmor/vellarium` confines the program itself, so it holds even if someone runs
`target/release/wordcraft` directly. Install it with:

```sh
sandbox/apparmor/vellarium-apparmor            # complain mode: logs, blocks nothing
sandbox/apparmor/vellarium-apparmor --log      # after some normal use: anything it would have blocked
sandbox/apparmor/vellarium-apparmor --enforce  # when the log stays empty
```

Step-by-step testing, including what to send back: [apparmor/TESTING.md](apparmor/TESTING.md).

Run it again after editing your folder list. `--status` shows whether it's loaded; `--remove` takes it
away.
