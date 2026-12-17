//! On-demand checks for the application itself, separate from system package updates.
use crate::{commands, demo};
use semver::Version;

#[derive(Default, Debug, PartialEq)]
pub enum Check {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Version),
    Failed(&'static str),
}

fn compare(body: &str, installed: &str) -> Option<Check> {
    let release: serde_json::Value = serde_json::from_str(body).ok()?;
    if release["draft"] != false || release["prerelease"] != false {
        return None;
    }
    let tag = release["tag_name"].as_str()?.strip_prefix('v')?;
    let latest = Version::parse(tag).ok()?;
    if !latest.pre.is_empty() || !latest.build.is_empty() {
        return None;
    }
    let current = Version::parse(installed).ok()?;
    Some(if latest.cmp_precedence(&current).is_gt() { Check::Available(latest) } else { Check::Current })
}

pub fn check() -> Check {
    if demo::enabled() {
        return Check::Idle;
    }
    if !std::path::Path::new("/usr/bin/curl").is_file() {
        return Check::Failed("Install curl to check for updates.");
    }
    let args = [
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--max-time",
        "12",
        "--max-filesize",
        "524288",
        "--user-agent",
        "linux-task-manager",
        "https://api.github.com/repos/damgru/linux-task-manager/releases/latest",
    ];
    match commands::inventory("/usr/bin/curl", &args, 524288).and_then(commands::success) {
        Ok(body) => compare(&body, env!("CARGO_PKG_VERSION")).unwrap_or(Check::Failed("Unexpected GitHub release data.")),
        Err(_) => Check::Failed("Could not check GitHub for updates. Try again later."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_stable_release_tags_numerically() {
        let body = r#"{"tag_name":"v0.0.10","draft":false,"prerelease":false}"#;
        assert_eq!(compare(body, "0.0.9"), Some(Check::Available(Version::new(0, 0, 10))));
        assert_eq!(compare(body, "0.0.10"), Some(Check::Current));
        assert_eq!(compare(body, "0.1.0"), Some(Check::Current));
        for invalid in [body.replace("false", "true"), body.replace("v0.0.10", "v1.0.0-rc.1"), body.replace("v0.0.10", "../x"), "{}".into()] {
            assert_eq!(compare(&invalid, "0.0.3"), None);
        }
    }
}
