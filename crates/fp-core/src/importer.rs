use crate::models::UserDataCandidate;
use std::collections::HashSet;
use std::path::Path;

fn is_userdata(dir: &Path) -> bool {
    dir.join("Local State").is_file() || dir.join("Default").join("Preferences").is_file()
}

fn profile_count(dir: &Path) -> i64 {
    let mut count = 0;
    if dir.join("Default").is_dir() {
        count += 1;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("Profile ") && e.path().is_dir() {
                count += 1;
            }
        }
    }
    count
}

pub(crate) fn dir_size(dir: &Path) -> i64 {
    let mut total: i64 = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&d) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    // Don't follow symlinks into other trees.
                    if e.file_type().map(|t| !t.is_symlink()).unwrap_or(false) {
                        stack.push(p);
                    }
                } else if let Ok(meta) = e.metadata() {
                    total += meta.len() as i64;
                }
            }
        }
    }
    total
}

/// Scan a parent directory: immediate children that look like Chrome
/// user-data-dirs, plus the parent itself if it is one.
pub fn scan_userdata(parent: &Path, already_added: &HashSet<String>) -> Vec<UserDataCandidate> {
    let mut out = Vec::new();
    let mut consider = |dir: &Path| {
        if is_userdata(dir) {
            let path = dir.to_string_lossy().to_string();
            out.push(UserDataCandidate {
                name: dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone()),
                profile_count: profile_count(dir),
                size_bytes: dir_size(dir),
                already_added: already_added.contains(&path),
                path,
            });
        }
    };
    consider(parent);
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut dirs: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for d in dirs {
            consider(&d);
        }
    }
    out
}
