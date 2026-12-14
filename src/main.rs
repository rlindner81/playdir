use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const VLC_PATH: &str = "vlc";
const STATE_FILE: &str = ".playdir_state.yaml";

#[derive(Default, Serialize, Deserialize)]
struct State {
    /// Video filename (relative to cwd) -> UTC ISO 8601 timestamp when started.
    /// Only watched files are stored; unwatched files are omitted.
    #[serde(default, deserialize_with = "deserialize_watched")]
    watched: BTreeMap<String, String>,
}

fn deserialize_watched<'de, D>(deserializer: D) -> Result<BTreeMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Timestamp(String),
        LegacyBool(bool),
        Empty,
    }

    let raw = BTreeMap::<String, Entry>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .filter_map(|(file, entry)| match entry {
            Entry::Timestamp(s) if !s.trim().is_empty() => Some((file, s)),
            Entry::LegacyBool(true) => Some((file, "true".to_string())),
            Entry::Timestamp(_) | Entry::LegacyBool(false) | Entry::Empty => None,
        })
        .collect())
}

fn format_utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let time_of_day = secs % 86_400;
    let hour = time_of_day / 3_600;
    let minute = (time_of_day % 3_600) / 60;
    let second = time_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn now_utc_iso() -> Result<String, Box<dyn Error>> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(format_utc_timestamp(secs))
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

fn sync_with_dir(state: &mut State) -> Result<BTreeSet<String>, Box<dyn Error>> {
    // BTreeSet keeps plain sorted filename order, which is the play order.
    let mut video_files = BTreeSet::new();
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
    Ok(video_files)
}

fn pick_next_video(
    state: &mut State,
    video_files: &BTreeSet<String>,
    timestamp: &str,
) -> Option<String> {
    let next = video_files
        .iter()
        .find(|file| !state.watched.contains_key(file.as_str()))?
        .clone();
    state.watched.insert(next.clone(), timestamp.to_string());
    Some(next)
}

fn main() -> Result<(), Box<dyn Error>> {
    let state_path = Path::new(STATE_FILE);
    let mut state = read_state(state_path)?;
    let video_files = sync_with_dir(&mut state)?;

    let timestamp = now_utc_iso()?;
    let next = pick_next_video(&mut state, &video_files, &timestamp);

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

#[cfg(test)]
mod tests {
    use super::*;

    fn video_set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn formats_utc_timestamps() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(format_utc_timestamp(1_709_251_200), "2024-03-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_797_279_527), "2026-12-14T20:18:47Z");
    }

    #[test]
    fn deserializes_timestamps_and_omits_empty_entries() {
        let yaml = "\
watched:
  ep01.mkv: '2026-12-14T20:18:47Z'
  ep02.mkv: 2026-12-14T21:00:00Z
  ep03.mkv: ''
  ep04.mkv:
";
        let state: State = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(state.watched.len(), 2);
        assert_eq!(state.watched["ep01.mkv"], "2026-12-14T20:18:47Z");
        assert_eq!(state.watched["ep02.mkv"], "2026-12-14T21:00:00Z");
    }

    #[test]
    fn migrates_legacy_booleans_and_picks_unwatched() {
        let yaml = "\
watched:
  ep01.mkv: true
  ep02.mkv: false
";
        let videos = video_set(&["ep01.mkv", "ep02.mkv", "ep03.mkv"]);
        let mut state: State = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(state.watched.len(), 1);
        assert_eq!(state.watched["ep01.mkv"], "true");

        let next = pick_next_video(&mut state, &videos, "2026-12-14T20:18:47Z");
        assert_eq!(next.as_deref(), Some("ep02.mkv"));
        assert_eq!(state.watched.len(), 2);
        assert_eq!(state.watched["ep01.mkv"], "true");
        assert_eq!(state.watched["ep02.mkv"], "2026-12-14T20:18:47Z");
        assert!(!state.watched.contains_key("ep03.mkv"));

        // Round-trip serialized state preserves watched entries and keeps unwatched omitted.
        let serialized = serde_yaml_ng::to_string(&state).unwrap();
        assert!(!serialized.contains("ep03.mkv"));
        let mut reloaded: State = serde_yaml_ng::from_str(&serialized).unwrap();
        assert_eq!(
            pick_next_video(&mut reloaded, &videos, "2026-12-14T21:00:00Z").as_deref(),
            Some("ep03.mkv")
        );
        assert_eq!(
            pick_next_video(&mut reloaded, &videos, "2026-12-14T22:00:00Z"),
            None
        );
    }

    #[test]
    fn rejects_corrupt_state() {
        assert!(serde_yaml_ng::from_str::<State>("watched:\n  ep01.mkv: 123\n").is_err());
        assert!(serde_yaml_ng::from_str::<State>("watched:\n  ep01.mkv: [a, b]\n").is_err());
        assert!(serde_yaml_ng::from_str::<State>("watched: not_a_map\n").is_err());
    }
}
