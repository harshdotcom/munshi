use anyhow::{Context, Result};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

pub fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("HOME").context("HOME is not set")?,
    ))
}

/// Private folder for the database and logs. It is outside Documents because
/// macOS can block background jobs from reading that folder.
pub fn data_dir() -> Result<PathBuf> {
    let dir = match std::env::var_os("MUNSHI_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => home()?.join("Library/Application Support/munshi"),
    };
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// The Kite CLI. Background jobs have a minimal PATH, so use its full path.
pub fn kite_bin() -> Result<PathBuf> {
    match std::env::var_os("MUNSHI_KITE_BIN") {
        Some(path) => Ok(PathBuf::from(path)),
        None => Ok(home()?.join(".local/bin/kite")),
    }
}
