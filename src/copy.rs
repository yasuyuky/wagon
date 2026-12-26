use crate::backup::{backup, get_backuppath};
use crate::list::list_items;
use crate::structs::display_path;
use anyhow::Result;
use colored::Colorize;
use std::fs;
use std::path::{Path, PathBuf};

fn copy(base: &Path, backupdir: &Path, dry_run: bool) -> Result<()> {
    let suffix = if dry_run { " (dry-run)" } else { "" };
    for link in list_items(base, true)? {
        if !dry_run {
            fs::create_dir_all(link.target.parent().unwrap_or_else(|| Path::new("/")))?;
        }
        if link.target.exists() {
            let content_src = fs::read(&link.source)?;
            if let Ok(content) = fs::read(&link.target)
                && content == content_src
            {
                eprintln!("{} {link} (exists)", "SKIP:".cyan());
                continue;
            }
            eprintln!(
                "{} {}{suffix}",
                "BACKUP:".yellow(),
                display_path(&link.target)
            );
            if !dry_run {
                backup(backupdir, &link.target)?;
            }
        }
        eprintln!("{} {}{suffix}", "COPY:".green(), link);
        if !dry_run {
            fs::copy(link.source, link.target)?;
        }
    }
    Ok(())
}

#[test]
fn test_copy() -> Result<()> {
    let test_base = PathBuf::from("test/repo/bash");
    let test_backupdir = &PathBuf::from("test/backup");
    copy(&test_base, test_backupdir, false)?;
    let copy_path = PathBuf::from("test/home/.bashrc");
    assert!(copy_path.exists());
    fs::remove_file(&copy_path)?;
    assert!(!copy_path.exists());
    Ok(())
}

#[test]
fn copy_dry_run_does_not_copy_files() -> Result<()> {
    let test_base = PathBuf::from("test/repo/bash");
    let test_backupdir = &PathBuf::from("test/backup");
    copy(&test_base, test_backupdir, true)?;
    assert!(!PathBuf::from("test/home/.bashrc").exists());
    Ok(())
}

pub fn copy_dirs(dirs: &[PathBuf], dry_run: bool) -> Result<()> {
    let backupdir = get_backuppath()?;
    for dir in dirs {
        copy(dir, &backupdir, dry_run)?
    }
    Ok(())
}
