//! Helpers for user-selected import sources. Read only bounded, regular files.
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path},
};

pub fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

pub fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

pub fn text(root: &Path, relative: &str, limit: u64) -> Result<String> {
    let text = String::from_utf8(bytes(root, relative, limit)?)?;
    ensure!(!text.contains('\0'), "Invalid text in {relative}.");
    Ok(text)
}

pub fn bytes(root: &Path, relative: &str, limit: u64) -> Result<Vec<u8>> {
    let mut path = root.to_path_buf();
    for piece in Path::new(relative).components() {
        let Component::Normal(name) = piece else {
            anyhow::bail!("Expected a relative path inside the selected folder.");
        };
        path.push(name);
        ensure!(!path.is_symlink(), "Symbolic links are not supported.");
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .with_context(|| format!("Cannot open {relative}"))?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.len() <= limit,
        "Invalid or oversized {relative}."
    );
    let mut body = Vec::new();
    file.take(limit + 1).read_to_end(&mut body)?;
    ensure!(
        body.len() as u64 <= limit,
        "Invalid or oversized {relative}."
    );
    Ok(body)
}

pub fn subdirs(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
    ensure!(directory(dir), "Select a folder, not a link.");
    let mut paths: Vec<_> = fs::read_dir(dir)?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();
    Ok(paths)
}

pub fn clean(value: &str, len: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(len)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
pub fn fixture(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bomby-{name}-{}", glib::uuid_string_random()));
    fs::create_dir(&dir).unwrap();
    dir
}
