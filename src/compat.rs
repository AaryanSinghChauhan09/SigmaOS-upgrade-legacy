//! Compatibility checks for legacy SigmaOS versions.
//!
//! Determines whether a source (legacy) version can be upgraded to a
//! target version, and which upgrade channels apply. Versions follow the
//! SigmaOS `YY.MM` release scheme (e.g. `25.11`); plain `major.minor`
//! tuples are also accepted.

use crate::error::{ComponentError, Result};

/// A parsed SigmaOS version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// Two-digit year (e.g. 25 for 2025).
    pub year: u32,
    /// Month, 1-12.
    pub month: u32,
}

impl Version {
    /// Parse `YY.MM` or `YYYY.MM`.
    pub fn parse(s: &str) -> Result<Self> {
        let s = s
            .trim()
            .trim_start_matches('v')
            .trim_start_matches("sigmaos-");
        let (y, m) = s
            .split_once('.')
            .ok_or_else(|| ComponentError::ConfigError(format!("bad version: {s}")))?;
        let mut year: u32 = y
            .parse()
            .map_err(|_| ComponentError::ConfigError(format!("bad year: {y}")))?;
        if year > 99 {
            year %= 100; // 2025 -> 25
        }
        if year == 0 {
            return Err(ComponentError::ConfigError(format!("bad year: {y}")));
        }
        let month: u32 = m
            .parse()
            .map_err(|_| ComponentError::ConfigError(format!("bad month: {m}")))?;
        if !(1..=12).contains(&month) {
            return Err(ComponentError::ConfigError(format!(
                "month out of range: {month}"
            )));
        }
        Ok(Self { year, month })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}.{:02}", self.year, self.month)
    }
}

/// Upgrade channel a legacy version maps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Direct in-place upgrade supported.
    Direct,
    /// Requires migration steps (see `migration` module).
    Migration,
    /// Too old — clean install required.
    CleanInstall,
}

/// Legacy versions SigmaOS still accepts upgrade requests from, oldest first.
/// Anything older than the floor is rejected with `CleanInstall`.
pub const LEGACY_FLOOR: Version = Version { year: 24, month: 6 };
pub const CURRENT: Version = Version {
    year: 26,
    month: 12,
};

/// Decide the upgrade channel for `from -> to`.
///
/// Rules:
/// - `from >= to`: rejected (`AlreadyCurrent` handled by caller; here it is
///   an error because downgrades are not supported).
/// - `from < LEGACY_FLOOR`: `CleanInstall`.
/// - `from` within two release cycles of `to`: `Direct`.
/// - otherwise: `Migration`.
pub fn channel_for(from: Version, to: Version) -> Result<Channel> {
    if from >= to {
        return Err(ComponentError::RuntimeError(format!(
            "downgrade or same-version upgrade not supported: {from} -> {to}"
        )));
    }
    if from < LEGACY_FLOOR {
        return Ok(Channel::CleanInstall);
    }
    // "Within two cycles": at most 2 months older than target, same year or
    // previous year December->January boundary handled by month arithmetic.
    let age_months = (to.year * 12 + to.month).saturating_sub(from.year * 12 + from.month);
    Ok(if age_months <= 2 {
        Channel::Direct
    } else {
        Channel::Migration
    })
}

/// True when `from` is new enough that a direct upgrade is possible at all
/// (i.e. not `CleanInstall`).
pub fn is_upgradeable(from: Version) -> bool {
    from >= LEGACY_FLOOR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sigmaos_versions() {
        assert_eq!(
            Version::parse("25.11").unwrap(),
            Version {
                year: 25,
                month: 11
            }
        );
        assert_eq!(
            Version::parse("v2025.06").unwrap(),
            Version { year: 25, month: 6 }
        );
        assert_eq!(
            Version::parse("sigmaos-24.12").unwrap(),
            Version {
                year: 24,
                month: 12
            }
        );
    }

    #[test]
    fn rejects_bad_versions() {
        assert!(Version::parse("25").is_err());
        assert!(Version::parse("25.13").is_err());
        assert!(Version::parse("abc.def").is_err());
        assert!(Version::parse("2100.01").is_err()); // year wraps to 0
    }

    #[test]
    fn channel_rules() {
        let to = Version { year: 26, month: 1 };
        assert_eq!(
            channel_for(
                Version {
                    year: 25,
                    month: 12
                },
                to
            )
            .unwrap(),
            Channel::Direct
        );
        assert_eq!(
            channel_for(
                Version {
                    year: 25,
                    month: 10
                },
                to
            )
            .unwrap(),
            Channel::Migration
        );
        assert_eq!(
            channel_for(Version { year: 23, month: 1 }, to).unwrap(),
            Channel::CleanInstall
        );
        assert!(channel_for(to, to).is_err()); // no same-version "upgrade"
        assert!(channel_for(Version { year: 26, month: 6 }, to).is_err()); // downgrade
    }

    #[test]
    fn upgradeable_floor() {
        assert!(is_upgradeable(LEGACY_FLOOR));
        assert!(!is_upgradeable(Version { year: 24, month: 5 }));
    }
}
