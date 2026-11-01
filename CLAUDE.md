# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

`playdir` is a small macOS-only Rust CLI. Run it from inside a directory of videos and it opens the next unfinished video in VLC. It is meant for working through a TV season in order.

## Commands

- Build: `cargo build`
- Run: `cd <video dir> && cargo run --manifest-path /path/to/playdir/Cargo.toml`. The binary works on the **current working directory**, so the cwd matters.
- Lint / format: `cargo clippy`, `cargo fmt`
- There are no tests yet.

## How it works (all in `src/main.rs`)

Each run goes through these steps in order:

1. **Load state** from `.playdir_state.json` in the cwd. This is a `BTreeMap<String, f64>` that maps each video's path, relative to the cwd, to the furthest playtime in seconds. `-1.0` (`UNKNOWN_DURATION`) means "never seen". Because it is a `BTreeMap`, files are kept in sorted filename order, and that order is the play order.
2. **Sync with the directory** (`fill_video_times_from_dir`): only the top-level `.mkv`/`.mp4` files in the cwd are scanned, with no recursion. Entries for files that no longer exist are removed, and new files are added as `-1.0`. Renamed files lose their progress this way.
3. **Merge VLC progress** (`fill_video_times_from_vlc`): reads `recentlyPlayedMedia` from `~/Library/Preferences/org.videolan.vlc.plist`. Keys are `file://` absolute paths, which are turned into cwd-relative paths. The stored playtime only ever goes up (max of state and VLC).
4. **Write state** back to disk.
5. **Pick the next file** (`determine_next_video_file`): the first file in sorted order whose playtime is `-1.0`, or whose `playtime / duration <= 0.75` (`PLAYTIME_THRESHOLD`).
6. **Launch** `vlc --no-fullscreen --playlist-autostart --start-paused <file>`. The `vlc` binary must be on `PATH`.

## Gotchas

- Durations are read with the `matroska` crate, which can only parse `.mkv` files. A `.mp4` that has a recorded playtime fails the duration read and gets skipped silently, so it is never picked as "next".
- Errors are handled with `.unwrap()` in `main`. A missing VLC plist or an unreadable directory makes the program panic.
- `temp/state.json` (gitignored) is an old state file from before the switch to relative paths. Its keys are absolute paths, so it does not match the current format.
