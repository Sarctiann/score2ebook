//! Opens a URL in the user's default browser.

use std::process::Command;

use anyhow::{bail, Context, Result};

pub fn browser(url: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(url);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    let status = command
        .status()
        .with_context(|| format!("launching the browser for {url}"))?;
    if !status.success() {
        bail!("browser exited with {status} for {url}");
    }
    Ok(())
}
