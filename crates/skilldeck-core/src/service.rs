use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::paths;

const MAC_LABEL: &str = "local.skilldeck.sync";
const LINUX_UNIT: &str = "skilldeck-sync";

pub fn install(repo_dir: &Path, interval_secs: u64) -> Result<String> {
    let exe = std::env::current_exe().context("failed to resolve current skilldeck binary")?;
    if cfg!(target_os = "macos") {
        let plist_dir = paths::home_dir().join("Library/LaunchAgents");
        fs::create_dir_all(&plist_dir)?;
        let plist = plist_dir.join(format!("{MAC_LABEL}.plist"));
        let log_path = paths::home_dir().join("Library/Logs/skilldeck-sync.log");
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{MAC_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>--repo</string>
    <string>{repo}</string>
    <string>sync</string>
    <string>--pull</string>
    <string>--prune</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin</string>
  </dict>
  <key>StartInterval</key>
  <integer>{interval_secs}</integer>
  <key>RunAtLoad</key>
  <true/>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
            exe = exe.display(),
            repo = repo_dir.display(),
            log = log_path.display(),
        );
        fs::write(&plist, xml)?;
        let uid = Command::new("id").arg("-u").output()?;
        let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
        let _ = Command::new("launchctl")
            .args(["bootout", &format!("gui/{uid}/{MAC_LABEL}")])
            .status();
        let st = Command::new("launchctl")
            .args(["bootstrap", &format!("gui/{uid}"), &plist.to_string_lossy()])
            .status()?;
        if !st.success() {
            bail!("launchctl bootstrap failed");
        }
        Ok(format!(
            "installed launchd agent {} (every {}s)",
            plist.display(),
            interval_secs
        ))
    } else {
        let unit_dir = paths::home_dir().join(".config/systemd/user");
        fs::create_dir_all(&unit_dir)?;
        let svc = unit_dir.join(format!("{LINUX_UNIT}.service"));
        let timer = unit_dir.join(format!("{LINUX_UNIT}.timer"));
        fs::write(
            &svc,
            format!(
                "[Unit]\nDescription=Pull and sync skills via skilldeck\nAfter=network-online.target\n\n[Service]\nType=oneshot\nExecStart={} --repo {} sync --pull --prune\n",
                exe.display(),
                repo_dir.display()
            ),
        )?;
        fs::write(
            &timer,
            format!(
                "[Unit]\nDescription=Periodic skilldeck sync\n\n[Timer]\nOnBootSec=2min\nOnUnitActiveSec={}s\nRandomizedDelaySec=60s\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
                interval_secs
            ),
        )?;
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        let st = Command::new("systemctl")
            .args(["--user", "enable", "--now", &format!("{LINUX_UNIT}.timer")])
            .status()?;
        if !st.success() {
            bail!("systemctl enable --now failed");
        }
        Ok(format!(
            "installed systemd timer {} (every {}s)",
            timer.display(),
            interval_secs
        ))
    }
}

pub fn uninstall() -> Result<String> {
    if cfg!(target_os = "macos") {
        let plist = paths::home_dir().join(format!("Library/LaunchAgents/{MAC_LABEL}.plist"));
        let uid = Command::new("id").arg("-u").output()?;
        let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
        let _ = Command::new("launchctl")
            .args(["bootout", &format!("gui/{uid}/{MAC_LABEL}")])
            .status();
        if plist.exists() {
            fs::remove_file(&plist)?;
        }
        Ok(format!("removed {}", plist.display()))
    } else {
        let unit_dir = paths::home_dir().join(".config/systemd/user");
        let _ = Command::new("systemctl")
            .args(["--user", "disable", "--now", &format!("{LINUX_UNIT}.timer")])
            .status();
        let _ = fs::remove_file(unit_dir.join(format!("{LINUX_UNIT}.timer")));
        let _ = fs::remove_file(unit_dir.join(format!("{LINUX_UNIT}.service")));
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        Ok(format!("removed {LINUX_UNIT}.{{service,timer}}"))
    }
}
