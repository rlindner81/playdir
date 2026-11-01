use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const VLC_PATH: &str = "vlc";
const STATE_FILE: &str = ".playdir_state.yaml";

#[derive(Default, Serialize, Deserialize)]
struct State {
    /// Video filename (relative to cwd) -> started with playdir before.
    /// BTreeMap keeps plain sorted filename order, which is the play order.
    #[serde(default)]
    watched: BTreeMap<String, bool>,
}

fn read_state(path: &Path) -> Result<State, Box<dyn Error>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(serde_yaml_ng::from_str(&text)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e.into()),
    }
}

fn write_state(path: &Path, state: &State) -> Result<(), Box<dyn Error>> {
    // Write to a temp file and rename it over the target, so a crash mid-write
    // never leaves a truncated state file behind.
    let mut tmp_path = path.as_os_str().to_owned();
    tmp_path.push(".tmp");
    let tmp_path = PathBuf::from(tmp_path);

    let mut writer = BufWriter::new(File::create(&tmp_path)?);
    serde_yaml_ng::to_writer(&mut writer, state)?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

fn sync_with_dir(state: &mut State) -> Result<(), Box<dyn Error>> {
    let mut video_files = HashSet::new();
    for entry in fs::read_dir(".")? {
        let entry = entry?;
        let path = entry.path();
        let is_video = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("mkv" | "mp4")
        );
        if is_video && path.is_file() {
            video_files.insert(entry.file_name().to_string_lossy().into_owned());
        }
    }

    state.watched.retain(|file, _| video_files.contains(file));
    for file in video_files {
        state.watched.entry(file).or_insert(false);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let state_path = Path::new(STATE_FILE);
    let mut state = read_state(state_path)?;
    sync_with_dir(&mut state)?;

    let next = state
        .watched
        .iter_mut()
        .find(|(_, watched)| !**watched)
        .map(|(file, watched)| {
            *watched = true;
            file.clone()
        });

    // Persist before launching, so the file counts as watched once started.
    write_state(state_path, &state)?;

    let Some(video_file) = next else {
        println!("All videos watched.");
        return Ok(());
    };

    println!("Playing {video_file}");
    Command::new(VLC_PATH)
        .arg("--no-fullscreen")
        .arg("--playlist-autostart")
        .arg("--start-paused")
        .arg(&video_file)
        .status()?;
    Ok(())
}
