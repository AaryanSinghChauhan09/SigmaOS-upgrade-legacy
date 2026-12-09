//! Upgrade path logic and data migration helpers.
//!
//! Given a source and target [`Version`], builds an ordered
//! [`MigrationPlan`] of concrete filesystem steps. Execution is explicit:
//! [`MigrationPlan::apply`] performs the steps and records what it did so a
//! failed run can be inspected. Steps are idempotent where the filesystem
//! allows it.

use crate::compat::{channel_for, Channel, Version};
use crate::error::{ComponentError, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// A single migration step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationStep {
    /// Copy `from` to `to` (never overwrites an existing `to`).
    Copy { from: PathBuf, to: PathBuf },
    /// Rename `from` to `to` (fails if `to` exists).
    Rename { from: PathBuf, to: PathBuf },
    /// Create directory `path` (and parents).
    Mkdir { path: PathBuf },
    /// Write `contents` to `path`, creating parents. Refuses to overwrite.
    WriteFile { path: PathBuf, contents: String },
}

impl MigrationStep {
    pub fn describe(&self) -> String {
        match self {
            Self::Copy { from, to } => format!("copy {} -> {}", from.display(), to.display()),
            Self::Rename { from, to } => format!("rename {} -> {}", from.display(), to.display()),
            Self::Mkdir { path } => format!("mkdir {}", path.display()),
            Self::WriteFile { path, .. } => format!("write {}", path.display()),
        }
    }
}

/// Ordered migration plan for one upgrade.
#[derive(Debug, Clone)]
pub struct MigrationPlan {
    pub from: Version,
    pub to: Version,
    pub steps: Vec<MigrationStep>,
}

impl MigrationPlan {
    /// Number of steps.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// True when the plan has no steps (direct upgrade).
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Execute the plan against the real filesystem.
    ///
    /// Returns the list of step descriptions completed before any error.
    /// On failure the error names the step that failed; earlier steps are
    /// NOT rolled back automatically (inspect the returned log to recover).
    pub fn apply(&self) -> Result<Vec<String>> {
        let mut done = Vec::new();
        for step in &self.steps {
            step.apply()?;
            done.push(step.describe());
        }
        Ok(done)
    }

    /// Dry-run: validate every step without touching the filesystem.
    /// Reports the first problem found, if any.
    pub fn validate(&self) -> Result<()> {
        for step in &self.steps {
            step.validate()?;
        }
        Ok(())
    }
}

impl MigrationStep {
    fn apply(&self) -> Result<()> {
        match self {
            Self::Copy { from, to } => {
                if to.exists() {
                    return Err(ComponentError::RuntimeError(format!(
                        "refusing to overwrite {}",
                        to.display()
                    )));
                }
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(from, to)?;
            }
            Self::Rename { from, to } => {
                if to.exists() {
                    return Err(ComponentError::RuntimeError(format!(
                        "refusing to overwrite {}",
                        to.display()
                    )));
                }
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::rename(from, to)?;
            }
            Self::Mkdir { path } => {
                fs::create_dir_all(path)?;
            }
            Self::WriteFile { path, contents } => {
                if path.exists() {
                    return Err(ComponentError::RuntimeError(format!(
                        "refusing to overwrite {}",
                        path.display()
                    )));
                }
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(path, contents)?;
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        match self {
            Self::Copy { from, .. } | Self::Rename { from, .. } => {
                if !from.exists() {
                    return Err(ComponentError::RuntimeError(format!(
                        "source does not exist: {}",
                        from.display()
                    )));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// Build the migration plan for `from -> to` under `home` (the user's
/// home directory — state lives in `home/.local/share/sigmaos`).
///
/// `Direct` channel upgrades produce an empty plan. `CleanInstall`
/// produces an error — callers should route those to the installer.
pub fn plan(from: Version, to: Version, home: &Path) -> Result<MigrationPlan> {
    match channel_for(from, to)? {
        Channel::Direct => Ok(MigrationPlan {
            from,
            to,
            steps: Vec::new(),
        }),
        Channel::CleanInstall => Err(ComponentError::RuntimeError(
            "version too old for migration; clean install required".to_string(),
        )),
        Channel::Migration => {
            let state = home.join(".local/share/sigmaos");
            let steps = vec![
                MigrationStep::Mkdir {
                    path: state.join("backups"),
                },
                MigrationStep::Copy {
                    from: state.join("system.toml"),
                    to: state.join("backups/system.toml.pre-upgrade"),
                },
                MigrationStep::WriteFile {
                    path: state.join(format!("upgrade-{}.done", to)),
                    contents: format!("upgraded {from} -> {to}\n"),
                },
            ];
            Ok(MigrationPlan { from, to, steps })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sigmaos-mig-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn direct_upgrade_has_empty_plan() {
        let home = tmpdir("direct");
        let p = plan(
            Version {
                year: 26,
                month: 11,
            },
            Version {
                year: 26,
                month: 12,
            },
            &home,
        )
        .unwrap();
        assert!(p.is_empty());
    }

    #[test]
    fn clean_install_rejected() {
        let home = tmpdir("clean");
        assert!(plan(
            Version { year: 23, month: 1 },
            Version { year: 26, month: 1 },
            &home
        )
        .is_err());
    }

    #[test]
    fn migration_plan_applies_steps() {
        let home = tmpdir("apply");
        let state = home.join(".local/share/sigmaos");
        fs::create_dir_all(&state).unwrap();
        fs::write(
            state.join("system.toml"),
            "[package_manager]\nformat = \"arch-pkg\"\n",
        )
        .unwrap();

        let p = plan(
            Version { year: 25, month: 1 },
            Version { year: 26, month: 6 },
            &home,
        )
        .unwrap();
        assert!(!p.is_empty());
        p.validate().unwrap();
        let done = p.apply().unwrap();
        assert_eq!(done.len(), p.steps.len());
        assert!(state.join("backups/system.toml.pre-upgrade").exists());
        assert!(state.join("upgrade-26.06.done").exists());
    }

    #[test]
    fn write_file_refuses_overwrite() {
        let home = tmpdir("overwrite");
        let f = home.join("x.txt");
        fs::write(&f, "one").unwrap();
        let step = MigrationStep::WriteFile {
            path: f.clone(),
            contents: "two".into(),
        };
        assert!(step.apply().is_err());
        assert_eq!(fs::read_to_string(&f).unwrap(), "one");
    }
}
