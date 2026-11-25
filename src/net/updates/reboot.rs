//! The reboot that does not go through crownos-updated.

use std::process::Command;

use anyhow::{Context, Result, bail};

/// Asks logind to reboot. polkit lets the active session do it, and asks for
/// the password through the session's agent when other users are logged in.
pub(super) async fn reboot_computer() -> Result<()> {
    tokio::task::spawn_blocking(|| {
        let output = Command::new("systemctl")
            .arg("reboot")
            .output()
            .context("Could not run systemctl")?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    })
    .await
    .context("The reboot did not run")?
}
