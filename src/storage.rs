//! Mod path resolution and non-blocking atomic top-3 high-score persistence.

use std::env::current_dir;
use std::fs::{create_dir_all, read_to_string, rename, write};
use std::path::{Path, PathBuf};
use std::thread::spawn;

use nams_sdk::abi::{ModInfo, mod_info};
use nams_sdk::tracing::warn;
use nams_sdk::{CCharArrayExt, game_globals};

const HIGH_SCORES_FILE: &str = "high_scores.txt";
const HIGH_SCORES_TMP: &str = "high_scores.txt.tmp";

pub(crate) fn merge_high_scores(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    let mut all = [
        a[0].max(0),
        a[1].max(0),
        a[2].max(0),
        b[0].max(0),
        b[1].max(0),
        b[2].max(0),
    ];
    all.sort_unstable_by(|lhs, rhs| rhs.cmp(lhs));
    [all[0], all[1], all[2]]
}

pub(crate) fn high_scores_path() -> PathBuf {
    mod_info()
        .and_then(ModInfo::config_dir)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| nams_root().join("config").join("score_fight"))
        .join(HIGH_SCORES_FILE)
}

pub(crate) fn mod_dir() -> PathBuf {
    mod_info()
        .and_then(ModInfo::mod_dir)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| nams_root().join("mods").join("score_fight"))
}

fn nams_root() -> PathBuf {
    let data = game_globals().game_data_dir.to_string_acp();
    let root = Path::new(&data)
        .parent()
        .filter(|_| !data.is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| {
            let cwd = current_dir().unwrap_or_default();
            if cwd
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("data"))
            {
                cwd.parent().map(Path::to_path_buf).unwrap_or(cwd)
            } else {
                cwd
            }
        });
    root.join("nams")
}

pub(crate) fn load_high_scores() -> [i32; 3] {
    let Ok(text) = read_to_string(high_scores_path()) else {
        return [0; 3];
    };
    let mut values: Vec<i32> = text
        .split_whitespace()
        .filter_map(|token| token.parse::<i32>().ok())
        .filter(|&score| score >= 0)
        .collect();
    values.sort_unstable_by(|lhs, rhs| rhs.cmp(lhs));
    [
        values.first().copied().unwrap_or(0),
        values.get(1).copied().unwrap_or(0),
        values.get(2).copied().unwrap_or(0),
    ]
}

pub(crate) fn save_high_scores_async(scores: [i32; 3]) {
    let path = high_scores_path();
    let content = format!("{}\n{}\n{}\n", scores[0].max(0), scores[1].max(0), scores[2].max(0));
    spawn(move || {
        if let Some(parent) = path.parent()
            && let Err(err) = create_dir_all(parent)
        {
            warn!("score_fight failed to create config dir: {err}");
            return;
        }
        let tmp = path.with_file_name(HIGH_SCORES_TMP);
        if write(&tmp, &content).is_ok() && rename(&tmp, &path).is_ok() {
            return;
        }
        if let Err(err) = write(&path, &content) {
            warn!("score_fight failed to persist high scores: {err}");
        }
    });
}
