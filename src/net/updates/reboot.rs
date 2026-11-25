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

/// The message for a reboot that failed, with the reason when there is one.
pub(super) fn failure_message(reason: &str) -> String {
    match reason.trim() {
        "" => "The computer did not restart.".to_owned(),
        reason => format!("The computer did not restart: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_without_a_reason_has_no_dangling_colon() {
        assert_eq!(failure_message(""), "The computer did not restart.");
        assert_eq!(failure_message("\n"), "The computer did not restart.");
        assert_eq!(
            failure_message("Access denied"),
            "The computer did not restart: Access denied"
        );
    }
}
