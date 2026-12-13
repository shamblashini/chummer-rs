//! The app's name and release channel, in one place.
//!
//! The channel is chosen when the app is built, from the
//! `CHUMMER_CHANNEL` environment variable: `stable` (releases from
//! `master`), `delta` (pre-releases from the `delta` branch) or `dev`
//! (anything else, including a plain `cargo build`). The three install
//! side by side: each has its own program names, folders, launcher and
//! update feed, so a dev or delta build never touches a stable install's
//! files.
//!
//! Everything that names the app (folders, programs, the launcher, the
//! window, the release repository) comes from here, so a rename of the
//! project is a change in this file plus the packaging files.

/// A release channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Releases from `master` (tags `vX.Y.Z`).
    Stable,
    /// Pre-releases from the `delta` branch (tags `vX.Y.Z-delta.N`).
    Delta,
    /// Local builds; never updated by the app.
    Dev,
}

const fn eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

impl Channel {
    /// The channel named `s` (`stable`, `delta`; anything else is dev).
    pub const fn parse(s: Option<&str>) -> Channel {
        match s {
            Some(s) if eq(s, "stable") => Channel::Stable,
            Some(s) if eq(s, "delta") => Channel::Delta,
            _ => Channel::Dev,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Delta => "delta",
            Channel::Dev => "dev",
        }
    }

    /// Added to program and folder names ("", "-delta", "-dev").
    pub const fn suffix(self) -> &'static str {
        match self {
            Channel::Stable => "",
            Channel::Delta => "-delta",
            Channel::Dev => "-dev",
        }
    }

    /// The folder name inside the per-user roots, and the main program's
    /// name.
    pub const fn app(self) -> &'static str {
        match self {
            Channel::Stable => "chummer-rs",
            Channel::Delta => "chummer-rs-delta",
            Channel::Dev => "chummer-rs-dev",
        }
    }

    /// The name people see: window title, launcher, installer.
    pub const fn display(self) -> &'static str {
        match self {
            Channel::Stable => "chummer-rs",
            Channel::Delta => "chummer-rs (delta)",
            Channel::Dev => "chummer-rs (dev)",
        }
    }

    /// Whether the app checks for and installs updates of its channel.
    pub const fn updates(self) -> bool {
        !matches!(self, Channel::Dev)
    }

    /// Whether a release tag belongs to this channel: delta tags have a
    /// `-delta.N` pre-release part, stable ones none.
    pub fn owns_tag(self, tag: &str) -> bool {
        match self {
            Channel::Stable => !tag.contains('-'),
            Channel::Delta => tag.contains("-delta"),
            Channel::Dev => false,
        }
    }
}

/// The channel this app was built for.
pub const CHANNEL: Channel = Channel::parse(option_env!("CHUMMER_CHANNEL"));

/// The project's name, as in the repository and the file formats.
pub const PROJECT: &str = "chummer-rs";

/// [`Channel::app`] of this build: the per-user folder name and the main
/// program's name.
pub const APP: &str = CHANNEL.app();

/// [`Channel::display`] of this build.
pub const DISPLAY: &str = CHANNEL.display();

/// The GitHub repository releases come from.
pub const REPO: &str = "shamblashini/chummer-rs";

/// A program of this channel: `chummer-cli` -> `chummer-cli-dev`.
pub fn program(base: &str) -> String {
    format!("{base}{}", CHANNEL.suffix())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels() {
        assert_eq!(Channel::parse(Some("stable")), Channel::Stable);
        assert_eq!(Channel::parse(Some("delta")), Channel::Delta);
        assert_eq!(Channel::parse(Some("nightly")), Channel::Dev);
        assert_eq!(Channel::parse(None), Channel::Dev);
        assert_eq!(Channel::Delta.app(), "chummer-rs-delta");
        assert!(Channel::Stable.owns_tag("v0.7.0") && !Channel::Stable.owns_tag("v0.8.0-delta.1"));
        assert!(Channel::Delta.owns_tag("v0.8.0-delta.1") && !Channel::Delta.owns_tag("v0.7.0"));
        assert!(!Channel::Dev.updates());
        assert_eq!(APP, CHANNEL.app());
    }
}
