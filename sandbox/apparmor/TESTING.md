# Testing the AppArmor profile

The profile compiles, but it has only been tested on a computer without AppArmor. These steps try it on
a real system without risk: it starts in **complain mode**, which logs what it would block and blocks
nothing. Run every command from your Vellarium folder (the one with `install.sh`), as yourself (not
with `sudo` in front; the helper asks for your password when it needs it).

## 1. Check AppArmor is running

```sh
sudo aa-status | head -3
```

The first line should say something like `apparmor module is loaded.` Linux Mint and Ubuntu have it on
by default. If you get "command not found": `sudo apt install apparmor-utils`.

## 2. Install the profile in complain mode

```sh
sandbox/apparmor/vellarium-apparmor
```

It prints the folders it allows (your vault and the ones in `~/.config/vellarium/folders`) and ends with
"loaded in complain mode".

## 3. Check it applies to Vellarium

Start Vellarium from the menu and unlock it. Then, in a terminal:

```sh
ps -eo label,cmd | grep -i vellarium | grep -v grep
```

Copy what that prints. Each line starts with the AppArmor label of a process: `vellarium (complain)` means
the profile is attached. Something like `unconfined` or `unpriv_bwrap` on the program's line means it
isn't attaching inside the sandbox; that's worth knowing too.

Also try the program on its own, outside the sandbox: run `bin/vellarium` (or
`target/release/wordcraft` in a source folder that kept its build), then run the `ps` command again.

## 4. Use Vellarium normally for a few days

Do the things you'd normally do, plus each of these at least once:

- open a document from Documents, and one from Downloads
- save to the vault, then **Save As** a `.docx` into Documents
- export a PDF
- print something to a real printer, if you have one
- Lock Vellarium and unlock it again; change the passphrase
- Read Aloud (Review tab), if you use it
- change the theme in File › Options

## 5. Read the log

```sh
sandbox/apparmor/vellarium-apparmor --log
```

Paste the output back to Claude, or into an issue on the repository. Every line is something the
profile would have blocked: either something the profile needs to allow, or something Vellarium
shouldn't be doing.

## 6. Turn on blocking

Only once the log stays empty through normal use:

```sh
sandbox/apparmor/vellarium-apparmor --enforce
```

Try the list in step 4 again. If something stops working, go back to complain mode with
`sandbox/apparmor/vellarium-apparmor` (no options), or take the profile away entirely with `--remove`.

## Later

After changing `~/.config/vellarium/folders`, run `sandbox/apparmor/vellarium-apparmor` again (or with
`--enforce`), so the profile allows the same folders as the sandbox.
