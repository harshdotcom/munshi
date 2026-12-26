//! Weekday background jobs, run by macOS `launchd` in the Mac's local time.

use crate::paths;
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path, path::PathBuf, process::Command};

struct Job {
    label: &'static str,
    args: &'static [&'static str],
    hour: u8,
    minute: u8,
}

const JOBS: [Job; 5] = [
    Job {
        label: "local.munshi.reminder",
        args: &["remind"],
        hour: 8,
        minute: 45,
    },
    Job {
        label: "local.munshi.swing",
        args: &["swing", "run"],
        hour: 9,
        minute: 20,
    },
    Job {
        label: "local.munshi.propose",
        args: &["propose"],
        hour: 10,
        minute: 0,
    },
    Job {
        label: "local.munshi.summary",
        args: &["summary", "--send"],
        hour: 16,
        minute: 15,
    },
    Job {
        label: "local.munshi.email",
        args: &["email", "send"],
        hour: 18,
        minute: 30,
    },
];

fn plist_path(job: &Job) -> Result<PathBuf> {
    Ok(paths::home()?
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", job.label)))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist(job: &Job, exe: &Path, log: &Path) -> String {
    let args: String = std::iter::once(exe.display().to_string())
        .chain(job.args.iter().map(|a| (*a).to_owned()))
        .map(|a| format!("    <string>{}</string>\n", escape(&a)))
        .collect();
    let days: String = (1..=5)
        .map(|d| {
            format!(
                "    <dict><key>Weekday</key><integer>{d}</integer>\
                 <key>Hour</key><integer>{}</integer>\
                 <key>Minute</key><integer>{}</integer></dict>\n",
                job.hour, job.minute
            )
        })
        .collect();
    let log = escape(&log.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{}</string>
  <key>ProgramArguments</key>
  <array>
{args}  </array>
  <key>StartCalendarInterval</key>
  <array>
{days}  </array>
  <key>StandardOutPath</key><string>/dev/null</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#,
        job.label
    )
}

fn domain() -> Result<String> {
    let out = Command::new("/usr/bin/id").arg("-u").output()?;
    Ok(format!("gui/{}", String::from_utf8(out.stdout)?.trim()))
}

/// Stops a job if it is loaded. It is normal for it not to be.
fn unload(job: &Job) -> Result<()> {
    Command::new("/bin/launchctl")
        .args(["bootout", &format!("{}/{}", domain()?, job.label)])
        .output()?;
    Ok(())
}

pub fn install() -> Result<()> {
    let exe = std::env::current_exe()?;
    ensure!(
        !exe.components().any(|c| c.as_os_str() == "target"),
        "install the program first: cargo install --path . --locked"
    );
    let log = paths::data_dir()?.join("errors.log");
    for job in &JOBS {
        let path = plist_path(job)?;
        fs::create_dir_all(path.parent().context("no LaunchAgents folder")?)?;
        unload(job)?;
        fs::write(&path, plist(job, &exe, &log))?;
        let out = Command::new("/bin/launchctl")
            .args(["bootstrap", &domain()?])
            .arg(&path)
            .output()?;
        ensure!(
            out.status.success(),
            "launchd refused {}: {}",
            job.label,
            String::from_utf8_lossy(&out.stderr).trim()
        );
        println!(
            "{:02}:{:02} on weekdays: {}",
            job.hour,
            job.minute,
            job.args.join(" ")
        );
    }
    Ok(())
}

pub fn remove() -> Result<()> {
    for job in &JOBS {
        unload(job)?;
        let path = plist_path(job)?;
        if path.exists() {
            fs::remove_file(&path)?;
            println!("removed {}", job.label);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plists_are_valid() {
        let dir = tempfile::tempdir().unwrap();
        for job in &JOBS {
            let path = dir.path().join("job.plist");
            fs::write(
                &path,
                plist(job, Path::new("/a & b/munshi"), Path::new("/l")),
            )
            .unwrap();
            let out = Command::new("/usr/bin/plutil")
                .arg("-lint")
                .arg(&path)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        }
    }
}
