//! The reports ("avisos"): pure decisions from facts that `system.rs` gathers, so they can be
//! tested without a NixOS machine. Each report has a fixed `id` that the UI turns into Spanish
//! or English text, a `detail` the text fills in, and a `key` used to remember "Ignorar".

/// Free space under this share of the /nix/store disk is low.
pub const LOW_SPACE_PERCENT: u64 = 10;
/// ...and so is less than this, whatever the share (5 GiB).
pub const LOW_SPACE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// More system generations than this fill the boot menu and the disk.
pub const MAX_GENERATIONS: usize = 30;
/// Days without a rebuild before the system counts as out of date.
pub const STALE_DAYS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub id: &'static str,
    pub detail: String,
    /// What "Ignorar" stores. Reports about one release carry it, so a newer one shows again.
    pub key: String,
}

impl Report {
    fn new(id: &'static str, detail: impl Into<String>) -> Self {
        Report {
            id,
            detail: detail.into(),
            key: id.to_owned(),
        }
    }

    fn keyed(id: &'static str, detail: impl Into<String>, extra: &str) -> Self {
        Report {
            id,
            detail: detail.into(),
            key: format!("{id}:{extra}"),
        }
    }
}

/// Everything the checks look at. Missing facts are `None` and skip their check.
#[derive(Debug, Default, Clone)]
pub struct Facts {
    /// Seconds since the epoch, now.
    pub now: u64,
    /// When the current system generation was made (mtime of /nix/var/nix/profiles/system).
    pub last_rebuild: Option<u64>,
    /// Newest change to the configuration (/etc/nixos, the yetinanny list).
    pub config_changed: Option<u64>,
    /// The running kernel, initrd and modules differ from the ones the last switch installed.
    pub reboot_needed: bool,
    /// (size, available) in bytes of the disk that holds /nix/store.
    pub store_disk: Option<(u64, u64)>,
    pub generations: Option<usize>,
    /// `ID`, `VERSION_ID` and `VERSION` from /etc/os-release.
    pub os_id: String,
    pub version_id: String,
    pub version: String,
    pub failed_units: Vec<String>,
}

/// The reports that apply, most urgent first.
pub fn reports(f: &Facts) -> Vec<Report> {
    let mut out = Vec::new();

    if !f.failed_units.is_empty() {
        out.push(Report::keyed(
            "failed-units",
            f.failed_units.join(", "),
            &f.failed_units.join(","),
        ));
    }

    if let Some((size, avail)) = f.store_disk
        && low_space(size, avail)
    {
        out.push(Report::new(
            "low-space",
            format!("{}|{}", gigabytes(avail), gigabytes(size)),
        ));
    }

    if let (Some(changed), Some(built)) = (f.config_changed, f.last_rebuild)
        && changed > built
    {
        out.push(Report::new("rebuild-pending", ""));
    }

    if f.reboot_needed {
        out.push(Report::new("reboot-pending", ""));
    }

    if f.os_id == "nixos"
        && !f.version.contains("pre")
        && let Some(release) = Release::parse(&f.version_id)
    {
        let (year, month) = year_month(f.now);
        let latest = Release::latest_at(year, month);
        if release.end_of_life() < (year, month) {
            out.push(Report::keyed(
                "release-eol",
                format!("{release}|{latest}"),
                &release.to_string(),
            ));
        } else if latest > release {
            out.push(Report::keyed(
                "new-release",
                format!("{release}|{latest}"),
                &latest.to_string(),
            ));
        }
    }

    if let Some(built) = f.last_rebuild {
        let days = f.now.saturating_sub(built) / 86_400;
        if days > STALE_DAYS {
            out.push(Report::new("out-of-date", days.to_string()));
        }
    }

    if let Some(n) = f.generations
        && n > MAX_GENERATIONS
    {
        out.push(Report::new("many-generations", n.to_string()));
    }

    out
}

pub fn low_space(size: u64, avail: u64) -> bool {
    size > 0 && (avail < LOW_SPACE_BYTES || avail * 100 < size * LOW_SPACE_PERCENT)
}

/// Bytes as "12.3 GB" (GiB, one decimal), the way Dolphin shows sizes.
pub fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

/// A NixOS release such as 25.11: two digits of the year and the month (05 or 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Release {
    pub year: u32,
    pub month: u32,
}

impl Release {
    pub fn parse(version_id: &str) -> Option<Self> {
        let (y, m) = version_id.trim().split_once('.')?;
        if y.len() != 2 || m.len() != 2 {
            return None;
        }
        let (year, month) = (2000 + y.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
        matches!(month, 5 | 11).then_some(Release { year, month })
    }

    /// NixOS keeps a release up to date for seven months: YY.05 to the end of December,
    /// YY.11 to the end of June of the next year. Returns that last (year, month).
    pub fn end_of_life(self) -> (u32, u32) {
        if self.month == 5 {
            (self.year, 12)
        } else {
            (self.year + 1, 6)
        }
    }

    /// The newest release out in (year, month). Releases land near the end of May and
    /// November, so count them from the month after.
    pub fn latest_at(year: u32, month: u32) -> Self {
        match month {
            12 => Release { year, month: 11 },
            6..=11 => Release { year, month: 5 },
            _ => Release {
                year: year - 1,
                month: 11,
            },
        }
    }
}

impl std::fmt::Display for Release {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:02}.{:02}", self.year % 100, self.month)
    }
}

/// (year, month) in UTC of a time in seconds since the epoch.
pub fn year_month(secs: u64) -> (u32, u32) {
    let (y, m, _) = civil_date(secs);
    (y, m)
}

/// (year, month, day) in UTC. Howard Hinnant's days-to-civil algorithm.
pub fn civil_date(secs: u64) -> (u32, u32, u32) {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as u32;
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    // 2026-12-13 00:00 UTC
    const NOW: u64 = 1_797_120_000;

    fn ids(f: &Facts) -> Vec<&'static str> {
        reports(f).iter().map(|r| r.id).collect()
    }

    #[test]
    fn dates() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(NOW), (2026, 12, 13));
        assert_eq!(civil_date(951_782_400), (2000, 2, 29));
        assert_eq!(year_month(NOW + 19 * DAY), (2027, 1));
    }

    #[test]
    fn releases() {
        let r = |s| Release::parse(s).unwrap();
        assert_eq!(
            r("25.11"),
            Release {
                year: 2025,
                month: 11
            }
        );
        assert_eq!(r("25.11").to_string(), "25.11");
        assert_eq!(Release::parse("25.10"), None);
        assert_eq!(Release::parse("unstable"), None);
        assert_eq!(Release::parse("2511"), None);
        assert_eq!(r("25.05").end_of_life(), (2025, 12));
        assert_eq!(r("25.11").end_of_life(), (2026, 6));
        assert_eq!(Release::latest_at(2026, 12), r("26.11"));
        assert_eq!(Release::latest_at(2026, 11), r("26.05"));
        assert_eq!(Release::latest_at(2026, 6), r("26.05"));
        assert_eq!(Release::latest_at(2026, 5), r("25.11"));
        assert_eq!(Release::latest_at(2027, 1), r("26.11"));
    }

    fn nixos(version_id: &str) -> Facts {
        Facts {
            now: NOW,
            os_id: "nixos".into(),
            version_id: version_id.into(),
            ..Facts::default()
        }
    }

    #[test]
    fn release_reports() {
        // December 2026: 26.11 is out, 26.05 is supported to the end of the month.
        assert!(ids(&nixos("26.11")).is_empty());
        let r = reports(&nixos("26.05"));
        assert_eq!(r[0].id, "new-release");
        assert_eq!(r[0].detail, "26.05|26.11");
        assert_eq!(r[0].key, "new-release:26.11");
        let r = reports(&nixos("25.11"));
        assert_eq!(r[0].id, "release-eol");
        assert_eq!(r[0].key, "release-eol:25.11");
        // Pre-releases and other systems are left alone.
        let mut f = nixos("25.11");
        f.version = "26.05pre-git (Yarara)".into();
        assert!(ids(&f).is_empty());
        f = nixos("25.11");
        f.os_id = "ubuntu".into();
        assert!(ids(&f).is_empty());
    }

    #[test]
    fn rebuild_and_age() {
        let mut f = nixos("26.11");
        f.last_rebuild = Some(NOW - 2 * DAY);
        f.config_changed = Some(NOW - 3 * DAY);
        assert!(ids(&f).is_empty());
        f.config_changed = Some(NOW - DAY);
        assert_eq!(ids(&f), ["rebuild-pending"]);
        f.config_changed = None;
        f.last_rebuild = Some(NOW - 45 * DAY);
        assert_eq!(reports(&f), [Report::new("out-of-date", "45")]);
        f.last_rebuild = Some(NOW - 30 * DAY);
        assert!(ids(&f).is_empty());
    }

    #[test]
    fn space_and_generations() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert!(!low_space(100 * GB, 20 * GB));
        assert!(low_space(100 * GB, 9 * GB)); // under 10 %
        assert!(low_space(30 * GB, 4 * GB)); // under 5 GB
        assert!(!low_space(0, 0));
        assert_eq!(gigabytes(4 * GB + GB / 2), "4.5 GB");

        let mut f = nixos("26.11");
        f.store_disk = Some((100 * GB, 9 * GB));
        f.generations = Some(31);
        assert_eq!(ids(&f), ["low-space", "many-generations"]);
        assert_eq!(reports(&f)[0].detail, "9.0 GB|100.0 GB");
        f.generations = Some(30);
        assert_eq!(ids(&f), ["low-space"]);
    }

    #[test]
    fn order_and_keys() {
        let mut f = nixos("25.11");
        f.failed_units = vec!["cups.service".into(), "tlp.service".into()];
        f.reboot_needed = true;
        assert_eq!(ids(&f), ["failed-units", "reboot-pending", "release-eol"]);
        let failed = &reports(&f)[0];
        assert_eq!(failed.detail, "cups.service, tlp.service");
        assert_eq!(failed.key, "failed-units:cups.service,tlp.service");
    }
}
