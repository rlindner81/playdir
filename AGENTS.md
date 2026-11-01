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

1. **Load state** from `.playdir_state.json` in the cwd. This is a `BTreeMap<String, f64>` that maps each video's filename, relative to the cwd, to the furthest playtime in seconds. `-1.0` (`UNKNOWN_DURATION`) means "never seen". Because it is a `BTreeMap`, files are kept in plain sorted filename order, and that order is the play order. This is intentional: it matches the file order in the folder, so don't switch to natural sorting.
2. **Sync with the directory** (`fill_video_times_from_dir`): only the top-level `.mkv`/`.mp4` files in the cwd are scanned, with no recursion. Entries for files that no longer exist are removed, and new files are added as `-1.0`. Renamed files lose their progress this way.
3. **Merge VLC progress** (`fill_video_times_from_vlc`): reads `recentlyPlayedMedia` from `~/Library/Preferences/org.videolan.vlc.plist`. Keys are percent-encoded `file://` URLs (e.g. `%20` for spaces). They are decoded, then turned into cwd-relative paths. The stored playtime only ever goes up (max of state and VLC).
4. **Write state** back to disk. The write is atomic: the state goes to `.playdir_state.json.tmp`, is synced, then renamed over the real file.
5. **Pick the next file** (`determine_next_video_file`): the first file in sorted order whose playtime is `-1.0`, or whose `playtime / duration <= 0.75` (`PLAYTIME_THRESHOLD`). Durations come from `read_duration_from_video_file`, which picks a reader by file extension: the `matroska` crate for `.mkv` and the `mp4` crate for `.mp4`.
6. **Launch** `vlc --no-fullscreen --playlist-autostart --start-paused <file>`. The `vlc` binary must be on `PATH`.

## Gotchas

- If a file's duration can't be read (an unsupported format or a broken file), that file is skipped silently and is never picked as "next".
- Filenames are converted with `to_string_lossy` both in the directory scan and in the VLC merge, so the two always produce the same key. Non-UTF-8 filenames are not otherwise supported.
- Errors are handled with `.unwrap()` in `main`. A missing VLC plist, an unreadable directory, or a corrupt state file makes the program panic. Only a *missing* state file means "start fresh". A corrupt one is never silently overwritten.
- `temp/state.json` (gitignored) is an old state file from before the switch to relative paths. Its keys are absolute paths, so it does not match the current format.
