use percent_encoding::percent_decode_str;
use plist::Value;
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, process};

const VLC_PATH: &str = "vlc";
const STATE_JSON_FILE: &str = ".playdir_state.json";
const UNKNOWN_DURATION: f64 = -1.0;
const PLAYTIME_THRESHOLD: f64 = 0.75;

type VideoTimes = BTreeMap<String, f64>;

fn read_video_times_from_file<P: AsRef<Path>>(path: P) -> Result<VideoTimes, Box<dyn Error>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(VideoTimes::new()),
        Err(e) => return Err(e.into()),
    };
    let reader = BufReader::new(file);
    let result = serde_json::from_reader(reader)?;
    Ok(result)
}

fn write_video_times_to_file<P: AsRef<Path>>(
    path: P,
    data: &VideoTimes,
) -> Result<(), Box<dyn Error>> {
    // Write to a temp file and rename it over the target, so a crash mid-write
    // never leaves a truncated state file behind.
    let path = path.as_ref();
    let mut tmp_path = path.as_os_str().to_owned();
    tmp_path.push(".tmp");
    let tmp_path = PathBuf::from(tmp_path);

    let file = File::create(&tmp_path)?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, data)?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

fn read_duration_from_video_file<P: AsRef<Path>>(path: P) -> Result<f64, Box<dyn Error>> {
    let path = path.as_ref();
    match path.extension().and_then(|e| e.to_str()) {
        Some("mkv") => read_duration_from_mkv(path),
        Some("mp4") => read_duration_from_mp4(path),
        _ => Err(format!("unsupported video format: {}", path.display()).into()),
    }
}

fn read_duration_from_mkv(path: &Path) -> Result<f64, Box<dyn Error>> {
    let container = matroska::open(path)?;
    let duration = match container.info.duration {
        Some(duration) => duration.as_secs() as f64,
        _ => UNKNOWN_DURATION,
    };
    Ok(duration)
}

fn read_duration_from_mp4(path: &Path) -> Result<f64, Box<dyn Error>> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let mp4 = mp4::Mp4Reader::read_header(BufReader::new(file), size)?;
    Ok(mp4.duration().as_secs() as f64)
}

fn fill_video_times_from_dir(video_times: &mut VideoTimes) -> Result<(), Box<dyn Error>> {
    let cwd = env::current_dir()?;
    let mut video_files: HashSet<String> = HashSet::new();

    for entry in fs::read_dir(&cwd)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension() == Some("mkv".as_ref()) || path.extension() == Some("mp4".as_ref()) {
            let rel_path = entry.file_name().to_string_lossy().into_owned();
            video_files.insert(rel_path);
        }
    }

    // Remove missing files
    video_times.retain(|file, _| video_files.contains(file));

    // Add new files
    let mut video_files_ordered: Vec<String> = video_files.into_iter().collect();
    video_files_ordered.sort();
    for file in video_files_ordered {
        video_times.entry(file).or_insert(UNKNOWN_DURATION);
    }

    Ok(())
}

fn fill_video_times_from_vlc(video_times: &mut VideoTimes) -> Result<(), Box<dyn Error>> {
    let home = env::var("HOME")?;
    let plist_path = Path::new(&home).join("Library/Preferences/org.videolan.vlc.plist");
    let vlc_prefs = Value::from_file(plist_path)?;
    let cwd = env::current_dir()?;

    if let Some(recent_dict) = vlc_prefs
        .as_dictionary()
        .and_then(|d| d.get("recentlyPlayedMedia"))
        .and_then(|v| v.as_dictionary())
    {
        for (key, val) in recent_dict {
            if let Some(path_str) = key.strip_prefix("file://") {
                // VLC stores keys as URLs, e.g. "My%20Show/S01E01.mkv".
                let decoded = percent_decode_str(path_str).decode_utf8_lossy();
                let abs_path = PathBuf::from(decoded.as_ref());
                if let Ok(rel_path) = abs_path.strip_prefix(&cwd) {
                    let rel_str = rel_path.to_string_lossy().into_owned();
                    if video_times.contains_key(&rel_str) {
                        if let Some(playtime) = val.as_signed_integer() {
                            let current = video_times.get_mut(&rel_str).unwrap();
                            if playtime as f64 > *current {
                                *current = playtime as f64;
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn determine_next_video_file(video_times: &VideoTimes) -> Option<String> {
    for (file, playtime) in video_times {
        let path = Path::new(file);
        if *playtime == UNKNOWN_DURATION {
            return Some(file.clone());
        }
        if let Ok(duration) = read_duration_from_video_file(&path) {
            let progress = *playtime / duration;
            println!("{:?} has progress {:?}", file, progress);
            if progress <= PLAYTIME_THRESHOLD {
                return Some(file.clone());
            }
        }
    }
    None
}

fn main() {
    let state_path = Path::new(STATE_JSON_FILE);
    let mut video_times = read_video_times_from_file(state_path).unwrap();

    fill_video_times_from_dir(&mut video_times).unwrap();
    fill_video_times_from_vlc(&mut video_times).unwrap();

    write_video_times_to_file(state_path, &video_times).unwrap();

    let video_file = match determine_next_video_file(&video_times) {
        Some(f) => f,
        None => {
            println!("All videos watched.");
            process::exit(0);
        }
    };

    Command::new(VLC_PATH)
        .arg("--no-fullscreen")
        .arg("--playlist-autostart")
        .arg("--start-paused")
        .arg(&video_file)
        .status()
        .unwrap();
}
