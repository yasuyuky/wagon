use anyhow::{Context, Result};
use clap::{CommandFactory, Parser};
use clap_complete::{generate, shells};
use std::path::{Component, Path, PathBuf};

mod backup;
mod config;
mod copy;
mod dest;
mod init;
mod link;
mod list;
mod pull;
mod repo;
mod show;
mod structs;
mod update;
mod wget;

use structs::{Content, Link};

const CONFFILE_NAME: &str = ".wagon.toml";
const IGNOREFILE_NAME: &str = ".wagonignore";
const CLICOLOR_FORCE: &str = "CLICOLOR_FORCE";
/// Manage dotfiles and project configs with symlinks and copies.
///
/// wagon scans a repository-like directory tree for files and directories,
/// links or copies them into a destination (defaults to your home), and
/// provides utilities to preview differences and run init/update hooks.
#[derive(Parser)]
#[clap(name = "wagon", version)]
struct Opt {
    /// Force colorized output even if not a TTY.
    ///
    /// Sets the CLICOLOR_FORCE=1 environment variable for this process.
    #[clap(long)]
    color: bool,

    /// Base directory containing managed files (repo root).
    ///
    /// Defaults to the current working directory. Be explicit when operating outside your home using --base to avoid unintended writes.
    #[clap(long, value_name = "PATH")]
    base: Option<PathBuf>,

    #[clap(subcommand)]
    cmd: Command,
}

#[derive(Debug, Parser)]
#[clap(rename_all = "kebab-case")]
enum Command {
    /// Copy files into destination instead of symlinking.
    ///
    /// For each file in the repo, copy to the destination (from config.dest in
    /// .wagon.toml or your home directory by default). Existing files are backed
    /// up into .backups/uid<uid>/YYYY/MM/DD/HH:MM:SS before being overwritten.
    #[clap(alias = "cp")]
    Copy {
        /// One or more subdirectories under the base to process.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,

        #[clap(flatten)]
        apply: ApplyArgs,
    },

    /// Create symlinks in the destination to files in the repo.
    ///
    /// Safely backs up pre-existing files before linking. Skips items that are
    /// already linked to the correct source.
    #[clap(alias = "ln")]
    Link {
        /// One or more subdirectories under the base to process.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,

        #[clap(flatten)]
        apply: ApplyArgs,
    },

    /// Remove symlinks previously created by `link`.
    ///
    /// Only removes links that point to the repo; leaves regular files intact
    /// and cleans up now-empty parent directories.
    #[clap(alias = "rm")]
    Unlink {
        /// One or more subdirectories under the base to process.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,
    },

    /// Show current status for each managed item.
    ///
    /// Prints LINKING (already linked), EXISTS (regular file exists and differs),
    /// NOLINK (missing), and a unified diff for text files when content differs.
    #[clap(alias = "ls")]
    List {
        /// One or more subdirectories under the base to inspect.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,
    },

    /// Run init hooks from .wagon.toml.
    ///
    /// Executes commands defined in the `init` section for the current OS.
    /// Useful for one-time setup steps after cloning the repo.
    Init {
        /// One or more subdirectories under the base that contain .wagon.toml.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,
    },

    /// Run update hooks from .wagon.toml.
    ///
    /// Executes commands defined in the `update` section for the current OS.
    /// Useful for routine updates of generated configs.
    Update {
        /// One or more subdirectories under the base that contain .wagon.toml.
        /// Defaults to base when omitted.
        dir: Vec<PathBuf>,
    },

    /// Pull existing files from destination back into the repo.
    ///
    /// Copies files from the destination (from config.dest or $HOME) into the
    /// current directory, preserving structure.
    Pull {
        /// One or more absolute paths in the destination to pull from.
        #[clap(required = true, value_parser = pull::absolute_path)]
        target: Vec<PathBuf>,
    },

    /// Clone a repository to the configured src directory.
    ///
    /// Accepts full https URLs (https://<site>/<owner>/<repo>[.git]) or shorthands
    /// like gh:owner/repo, gl:group/project, bb:team/repo. Repos are placed under
    /// ~/<src>/<site>/<owner>/<repo> and the path is printed.
    Repo {
        /// One or more repository identifiers (URL or shorthand).
        pathlikes: Vec<String>,
    },

    /// Mirror a website subtree into the configured src directory using wget.
    ///
    /// Requires `wget` to be installed. Runs `wget -r <url>` with current dir set
    /// to the configured GlobalConfig.src path.
    Wget {
        /// The URL to mirror recursively.
        url: String,
    },

    /// Generate shell completion scripts for your shell.
    ///
    /// Prints completion to stdout. Example: `wagon completion zsh > _wagon`.
    Completion {
        #[clap(subcommand)]
        shell: Shell,
    },
}

/// Options shared by commands that write into the destination.
#[derive(Debug, clap::Args)]
struct ApplyArgs {
    /// Proceed even if no .wagon.toml is found in the target directory or its parents.
    #[clap(long)]
    force: bool,

    /// Show what would be done without changing any files.
    #[clap(long, short = 'n')]
    dry_run: bool,
}

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Parser)]
#[clap(rename_all = "kebab-case")]
enum Shell {
    Bash,
    Fish,
    Zsh,
    PowerShell,
    Elvish,
}

fn init_tracing() {
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::INFO)
        .with_level(false)
        .with_target(false)
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("setting default subscriber failed");
}

fn generate_completion(shell: Shell) {
    let shell = match shell {
        Shell::Bash => shells::Shell::Bash,
        Shell::Fish => shells::Shell::Fish,
        Shell::Zsh => shells::Shell::Zsh,
        Shell::PowerShell => shells::Shell::PowerShell,
        Shell::Elvish => shells::Shell::Elvish,
    };
    let mut cmd = Opt::command();
    generate(shell, &mut cmd, "wagon", &mut std::io::stdout());
}

fn clean_dir(dir: PathBuf) -> PathBuf {
    dir.components()
        .filter(|component| !matches!(component, Component::CurDir))
        .fold(PathBuf::default(), |mut clean, component| {
            clean.push(component.as_os_str());
            clean
        })
}

fn resolve_dirs(base: &Path, dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    if dirs.is_empty() {
        vec![base.to_path_buf()]
    } else {
        dirs.into_iter()
            .map(|dir| {
                let dir = clean_dir(dir);
                if dir.is_absolute() {
                    dir
                } else if dir.as_os_str().is_empty() {
                    base.to_path_buf()
                } else {
                    base.join(dir)
                }
            })
            .collect()
    }
}

fn canonicalize_dirs(dirs: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    dirs.into_iter()
        .map(|dir| {
            let canonical = dir
                .canonicalize()
                .with_context(|| format!("failed to resolve {}", dir.display()))?;
            anyhow::ensure!(canonical.is_dir(), "{} is not a directory", dir.display());
            Ok(canonical)
        })
        .collect()
}

fn apply_dirs(
    base: &Path,
    dir: Vec<PathBuf>,
    apply: ApplyArgs,
    run: fn(&[PathBuf], bool) -> Result<()>,
) -> Result<()> {
    let dirs = canonicalize_dirs(resolve_dirs(base, dir))?;
    config::ensure_config(&dirs, apply.force)?;
    run(&dirs, apply.dry_run)
}

fn main() -> Result<()> {
    init_tracing();
    let opt = Opt::parse();
    let command = opt.cmd;
    if opt.color {
        unsafe { std::env::set_var(CLICOLOR_FORCE, "1") }
    }
    let current_dir = std::env::current_dir().expect("current dir");
    let base = opt.base.unwrap_or_else(|| current_dir.clone());
    match command {
        Command::Copy { dir, apply } => apply_dirs(&base, dir, apply, copy::copy_dirs)?,
        Command::Link { dir, apply } => apply_dirs(&base, dir, apply, link::link_dirs)?,
        Command::Unlink { dir } => link::unlink_dirs(&resolve_dirs(&base, dir))?,
        Command::List { dir } => show::show_list(&resolve_dirs(&base, dir))?,
        Command::Init { dir } => init::run_inits(&resolve_dirs(&base, dir))?,
        Command::Update { dir } => update::run_updates(&resolve_dirs(&base, dir))?,
        Command::Pull { target } => pull::pull_files(&base, &current_dir, &target)?,
        Command::Repo { pathlikes } => {
            for pathlike in pathlikes {
                if pathlike == "checkout" {
                    continue;
                }
                repo::load_repo(&pathlike)?;
            }
        }
        Command::Wget { url } => wget::wget(&url)?,
        Command::Completion { shell } => generate_completion(shell),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_dirs_defaults_to_base() {
        let base = PathBuf::from("/repo");

        assert_eq!(resolve_dirs(&base, vec![]), vec![base]);
    }

    #[test]
    fn resolve_dirs_joins_relative_dirs_to_base() {
        assert_eq!(
            resolve_dirs(
                Path::new("/repo"),
                vec![PathBuf::from("."), PathBuf::from("./zsh")]
            ),
            vec![PathBuf::from("/repo"), PathBuf::from("/repo/zsh")]
        );
    }

    #[test]
    fn resolve_dirs_keeps_absolute_dirs() {
        assert_eq!(
            resolve_dirs(Path::new("/repo"), vec![PathBuf::from("/other/./dir")]),
            vec![PathBuf::from("/other/dir")]
        );
    }

    #[test]
    fn canonicalized_parent_escape_is_not_covered_by_base_config() -> Result<()> {
        let root = std::env::temp_dir().join(format!("wagon-escape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("repo"))?;
        std::fs::create_dir_all(root.join("unrelated"))?;
        std::fs::write(root.join("repo").join(CONFFILE_NAME), "")?;

        let dirs = canonicalize_dirs(resolve_dirs(
            &root.join("repo"),
            vec![PathBuf::from("../unrelated")],
        ))?;
        assert_eq!(dirs, vec![root.join("unrelated").canonicalize()?]);
        assert!(config::ensure_config(&dirs, false).is_err());

        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn canonicalize_dirs_rejects_files() {
        assert!(canonicalize_dirs(vec![PathBuf::from("test/repo/bash/.bashrc")]).is_err());
    }

    #[test]
    fn canonicalize_dirs_fails_for_missing_dirs() {
        assert!(canonicalize_dirs(vec![PathBuf::from("test/repo/does-not-exist")]).is_err());
    }
}
