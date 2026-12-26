use crate::CONFFILE_NAME;
use anyhow::Result;
use glob::glob;
use serde::Deserialize;
use std::env::consts;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const XDG_CONFIG_HOME: &str = "XDG_CONFIG_HOME";

#[derive(Deserialize, Debug, Default)]
pub struct GlobalConfig {
    pub src: PathBuf,
}

impl GlobalConfig {
    pub fn new() -> Self {
        let path = Self::get_path();
        if let Ok(mut file) = fs::File::open(path) {
            let mut buf = String::default();
            file.read_to_string(&mut buf).unwrap_or_default();
            toml::from_str::<GlobalConfig>(&buf).unwrap_or_default()
        } else {
            Self {
                src: PathBuf::from("src"),
            }
        }
    }

    fn get_path() -> PathBuf {
        let mut default_home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        default_home.push(".config");
        let mut path = std::env::var(XDG_CONFIG_HOME).map_or_else(|_| default_home, PathBuf::from);
        path.push("wagon");
        path.push("config.toml");
        path
    }
}

#[derive(Deserialize, Debug)]
pub struct Config {
    pub dest: Option<PathBuf>,
    pub init: Option<Vec<Command>>,
    pub update: Option<Vec<Command>>,
    pub dirs: Option<Vec<PathBuf>>,
    pub os: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct Command {
    pub command: String,
    pub args: Vec<String>,
    pub os: Option<String>,
}

impl Config {
    pub fn from_path(confpath: &Path) -> Result<Self> {
        let mut file = fs::File::open(confpath)?;
        let mut buf = String::default();
        file.read_to_string(&mut buf)?;
        Ok(toml::from_str::<Config>(&buf)?)
    }
}

pub fn get_config(base: &Path) -> Result<Option<Config>> {
    let longest = base.join(Path::new(CONFFILE_NAME));
    let mut components = longest.components();
    while components.next_back().is_some() {
        let compstr = components.as_path().to_str().unwrap_or_default();
        let confpat = format!("{compstr}/{CONFFILE_NAME}*");
        for confpath in glob(&confpat)?.flatten() {
            if let Ok(config) = Config::from_path(&confpath) {
                if let Some(os) = &config.os {
                    if os == consts::OS {
                        return Ok(Some(config));
                    }
                } else {
                    return Ok(Some(config));
                }
            }
        }
    }
    Ok(None)
}

pub fn ensure_config(dirs: &[PathBuf], force: bool) -> Result<()> {
    for dir in dirs {
        if get_config(dir)?.is_some() {
            continue;
        }
        if force {
            tracing::warn!(
                "no usable {CONFFILE_NAME} for {}; continuing due to --force",
                dir.display()
            );
        } else {
            anyhow::bail!(
                "no usable {CONFFILE_NAME} in {} or its parents (missing, invalid, or for another OS); \
                 use --force to proceed anyway",
                dir.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wagon-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn ensure_config_accepts_dirs_with_config() -> Result<()> {
    ensure_config(&[PathBuf::from("test/repo/bash")], false)
}

#[test]
fn ensure_config_rejects_dirs_without_config() -> Result<()> {
    let dir = temp_dir("noconf");
    assert!(ensure_config(std::slice::from_ref(&dir), false).is_err());
    assert!(ensure_config(std::slice::from_ref(&dir), true).is_ok());
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn ensure_config_finds_config_in_parent() -> Result<()> {
    let dir = temp_dir("parentconf");
    fs::write(dir.join(CONFFILE_NAME), "")?;
    let sub = dir.join("sub");
    fs::create_dir_all(&sub)?;
    ensure_config(&[sub], false)?;
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn ensure_config_rejects_invalid_config() -> Result<()> {
    let dir = temp_dir("invalidconf");
    fs::write(dir.join(CONFFILE_NAME), "dest = [")?;
    assert!(ensure_config(std::slice::from_ref(&dir), false).is_err());
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn ensure_config_rejects_config_for_another_os() -> Result<()> {
    let dir = temp_dir("otherosconf");
    fs::write(dir.join(CONFFILE_NAME), "os = \"not-a-real-os\"\n")?;
    assert!(ensure_config(std::slice::from_ref(&dir), false).is_err());
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn test_get_config() -> Result<()> {
    let test_base = PathBuf::from("test/repo/bash");
    let config = get_config(&test_base)?;
    tracing::info!("config: {config:?}");
    assert!(config.is_some());
    Ok(())
}
