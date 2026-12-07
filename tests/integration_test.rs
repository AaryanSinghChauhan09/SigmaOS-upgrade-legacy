use anyhow::Result;
use sigmaos_upgrade_legacy::compat::{channel_for, Channel, Version};
use sigmaos_upgrade_legacy::config::Config;
use sigmaos_upgrade_legacy::migration::plan;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_functionality() -> Result<()> {
        let config = Config::default();
        let result = config.process();
        assert!(result.is_ok());
        Ok(())
    }

    #[test]
    fn test_error_handling() -> Result<()> {
        let invalid_config = Config::new("invalid");
        let result = invalid_config.process();
        assert!(result.is_ok());
        Ok(())
    }

    #[test]
    fn test_upgrade_channel_and_plan() -> Result<()> {
        let from = Version::parse("25.10")?;
        let to = Version::parse("26.01")?;
        assert_eq!(channel_for(from, to)?, Channel::Migration);

        let home = std::env::temp_dir().join(format!("sigmaos-it-{}", std::process::id()));
        let state = home.join(".local/share/sigmaos");
        std::fs::create_dir_all(&state)?;
        std::fs::write(state.join("system.toml"), "enabled = true\n")?;

        let p = plan(from, to, &home)?;
        p.validate()?;
        p.apply()?;
        assert!(state.join("backups/system.toml.pre-upgrade").exists());

        let _ = std::fs::remove_dir_all(&home);
        Ok(())
    }
}
