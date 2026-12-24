# Vellarium Sheets (in progress)

The spreadsheet for [Vellarium](../README.md): **work in progress, not ready to use.**

It starts as an unmodified copy of [GridCraft](https://github.com/storytold/gridcraft) by the ArtCraft
team (MIT OR Apache-2.0), at commit `75bd528a`, with its history kept. The plan is the same as for the
word processor: remove every path to the network (updater, web links, the agent control server), turn
keep Python cells from running, add the encrypted vault and the glass theme, and run it in the same sandbox.

**Done so far:** no network (a trace of the app opens no IP socket; the updater, web links, the agent
control server and the agent link are gone, and `deny.toml` keeps HTTP and TLS out), nothing handed
to other apps, and no code from workbooks (Python cells never run, and the helper launcher is out).
The vault: workbooks saved as `.vsheet` are sealed with the same vault and passphrase as the word
processor's documents (the same `vellarium-crypt` crate), with the unlock screen at start, File ›
Lock Vellarium, File › Passphrase, the idle lock (File › Options), vault workbooks kept off the
recent list, and exports starting in Documents.

It builds as its own Cargo workspace because it uses a newer craft-libs and egui than the word
processor: `cd sheets && cargo build --release -p gridcraft`.

Vellarium Sheets is based on GridCraft by the ArtCraft team and is not affiliated with or endorsed by
them. GridCraft's own README is kept in [docs/gridcraft-README.md](docs/gridcraft-README.md).
