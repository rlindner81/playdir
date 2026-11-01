# AGENTS.md

This file provides guidance to coding agents working with code in this repository.

## What this is

`playdir` is a small macOS-only Rust CLI. Run it from inside a directory of videos and it opens the next unfinished video in VLC. It is meant for working through a TV season in order.

## Commands

- Build: `cargo build`
- Run: `cd <video dir> && cargo run --manifest-path /path/to/playdir/Cargo.toml`. The binary works on the **current working directory**, so the cwd matters.
- Lint / format: `cargo clippy`, `cargo fmt`
- There are no tests yet.

## How it works (all in `src/main.rs`)

Each run goes through these steps in order:

1. **Load state** from `.playdir_state.yaml` in the cwd. It has one key, `watched:`, a `BTreeMap<String, bool>` that maps each video's filename (relative to the cwd) to whether playdir has started it before. Because it is a `BTreeMap`, files are kept in plain sorted filename order, and that order is the play order. This is intentional: it matches the file order in the folder, so don't switch to natural sorting.
2. **Sync with the directory** (`sync_with_dir`): only top-level `.mkv`/`.mp4` files in the cwd are scanned, with no recursion. Entries for files that no longer exist are removed, and new files are added as `false`. Renamed files lose their watched flag this way.
3. **Pick the next file**: the first file in sorted order whose flag is `false`. It is marked `true` right away.
4. **Write state** back to disk *before* launching VLC, so the next run moves on to the following file. The write is atomic: the state goes to `.playdir_state.yaml.tmp`, is synced, then renamed over the real file.
5. **Launch** `vlc --no-fullscreen --playlist-autostart --start-paused <file>`. The `vlc` binary must be on `PATH`.

VLC progress and video durations are deliberately not read. VLC's reported playtime was unreliable. To rewatch a file, set its flag back to `false` by hand.

## Gotchas

- Filenames are converted with `to_string_lossy`. Non-UTF-8 filenames are not otherwise supported.
- Only a *missing* state file means "start fresh". A corrupt one makes the program exit with an error and is never silently overwritten.
- Old `.playdir_state.json` files from the VLC-based version are ignored. `temp/state.json` (gitignored) is an even older format with absolute-path keys.
