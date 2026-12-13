//! Reads the machine: the facts for `checks.rs`, the "Información del sistema" page and the
//! crash list. Parsers take text so the tests can feed them samples.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::checks::Facts;

const SYSTEM_PROFILE: &str = "/nix/var/nix/profiles/system";
const PROFILES: &str = "/nix/var/nix/profiles";
/// Changes here only reach the machine at the next `nixos-rebuild switch`.
const CONFIG_PATHS: &[&str] = &["/etc/nixos", "/var/lib/yetinanny/blocked-domains"];

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn facts() -> Facts {
    let os = fs::read_to_string("/etc/os-release").unwrap_or_default();
    Facts {
        now: now(),
        last_rebuild: link_mtime(Path::new(SYSTEM_PROFILE)),
        config_changed: CONFIG_PATHS
            .iter()
            .filter_map(|p| newest_mtime(Path::new(p), 4))
            .max(),
        reboot_needed: reboot_needed(),
        store_disk: output("df", &["-B1", "--output=size,avail", "/nix/store"])
            .and_then(|t| parse_df(&t)),
        generations: fs::read_dir(PROFILES).ok().map(|dir| {
            dir.filter_map(|e| e.ok())
                .filter(|e| generation_number(&e.file_name().to_string_lossy()).is_some())
                .count()
        }),
        os_id: os_field(&os, "ID"),
        version_id: os_field(&os, "VERSION_ID"),
        version: os_field(&os, "VERSION"),
        failed_units: output(
            "systemctl",
            &["--failed", "--plain", "--no-legend", "--no-pager"],
        )
        .map(|t| parse_failed_units(&t))
        .unwrap_or_default(),
    }
}

/// The text of a command's standard output, if it ran and succeeded.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// When the symlink itself changed: for a Nix profile, when that generation became current.
fn link_mtime(path: &Path) -> Option<u64> {
    let modified = fs::symlink_metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// The newest mtime of a file or of anything inside a folder, `depth` levels down.
fn newest_mtime(path: &Path, depth: u32) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    let own = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs());
    if !meta.is_dir() || depth == 0 {
        return own;
    }
    let children = fs::read_dir(path).ok()?.filter_map(|e| e.ok());
    // Skip hidden entries such as .git, whose churn is not a configuration change.
    children
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| newest_mtime(&e.path(), depth - 1))
        .chain(own)
        .max()
}

/// The same check NixOS prints after `nixos-rebuild switch`.
fn reboot_needed() -> bool {
    ["kernel", "initrd", "kernel-modules"].iter().any(|part| {
        let booted = fs::read_link(format!("/run/booted-system/{part}")).ok();
        let current = fs::read_link(format!("/run/current-system/{part}")).ok();
        booted.is_some() && current.is_some() && booted != current
    })
}

/// (size, available) from `df -B1 --output=size,avail`.
pub fn parse_df(text: &str) -> Option<(u64, u64)> {
    let mut nums = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .map(|n| n.parse::<u64>());
    Some((nums.next()?.ok()?, nums.next()?.ok()?))
}

/// 123 from "system-123-link".
pub fn generation_number(name: &str) -> Option<u32> {
    name.strip_prefix("system-")?
        .strip_suffix("-link")?
        .parse()
        .ok()
}

/// Unit names from `systemctl --failed --plain --no-legend`.
pub fn parse_failed_units(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            l.trim_start()
                .trim_start_matches('●')
                .split_whitespace()
                .next()
        })
        .map(str::to_owned)
        .collect()
}

/// A field of os-release(5) text, without quotes.
pub fn os_field(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().trim_matches(|c| c == '"' || c == '\'').to_owned())
        .unwrap_or_default()
}

/// The "Información del sistema" page. Empty fields show as a dash.
#[derive(Debug, Default)]
pub struct Info {
    pub os: String,
    pub generation: String,
    pub kernel: String,
    pub computer: String,
    pub bios: String,
    pub cpu: String,
    pub memory: String,
    pub disk: String,
    pub graphics: String,
    pub desktop: String,
    pub hostname: String,
}

pub fn info() -> Info {
    let read = |p: &str| {
        fs::read_to_string(p)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    };
    let dmi = |f: &str| read(&format!("/sys/class/dmi/id/{f}"));
    let os = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .replace(':', " ");
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();

    Info {
        os: os_field(&os, "PRETTY_NAME"),
        generation: current_generation().unwrap_or_default(),
        kernel: read("/proc/sys/kernel/osrelease"),
        computer: join(&[&dmi("sys_vendor"), &dmi("product_name")]),
        bios: join(&[&dmi("bios_vendor"), &dmi("bios_version"), &dmi("bios_date")]),
        cpu: parse_cpu(&read("/proc/cpuinfo")),
        memory: parse_meminfo(&read("/proc/meminfo"))
            .map(crate::checks::gigabytes)
            .unwrap_or_default(),
        disk: output("df", &["-B1", "--output=size,avail", "/"])
            .and_then(|t| parse_df(&t))
            .map(|(size, avail)| {
                format!(
                    "{} / {}",
                    crate::checks::gigabytes(avail),
                    crate::checks::gigabytes(size)
                )
            })
            .unwrap_or_default(),
        graphics: output("lspci", &["-mm"])
            .map(|t| parse_graphics(&t))
            .unwrap_or_default(),
        desktop: join(&[&desktop, &session]),
        hostname: read("/proc/sys/kernel/hostname"),
    }
}

fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

/// "123 (2026-12-10)": the generation the system profile points to and when it was made.
fn current_generation() -> Option<String> {
    let target = fs::read_link(SYSTEM_PROFILE).ok()?;
    let number = generation_number(&target.file_name()?.to_string_lossy())?;
    let (y, m, d) = crate::checks::civil_date(link_mtime(Path::new(SYSTEM_PROFILE))?);
    Some(format!("{number} ({y}-{m:02}-{d:02})"))
}

/// "Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz × 6" from /proc/cpuinfo.
pub fn parse_cpu(text: &str) -> String {
    let model = text
        .lines()
        .find_map(|l| {
            l.strip_prefix("model name")?
                .split_once(':')
                .map(|(_, v)| v.trim())
        })
        .unwrap_or_default();
    let threads = text.lines().filter(|l| l.starts_with("processor")).count();
    match (model.is_empty(), threads) {
        (true, _) => String::new(),
        (false, 0 | 1) => model.to_owned(),
        (false, n) => format!("{model} × {n}"),
    }
}

/// MemTotal in bytes.
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let kb = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    kb.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()
        .map(|k| k * 1024)
}

/// The display controllers in `lspci -mm` output, one per line, as "Vendor Device".
pub fn parse_graphics(text: &str) -> String {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
            let class = fields.first()?;
            let is_display =
                class.starts_with("VGA") || class.starts_with("3D") || class.starts_with("Display");
            is_display.then(|| {
                join(&[
                    fields.get(1).copied().unwrap_or(""),
                    fields.get(2).copied().unwrap_or(""),
                ])
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One line of `coredumpctl list`.
#[derive(Debug, PartialEq, Eq)]
pub struct Crash {
    pub when: String,
    pub pid: String,
    pub signal: String,
    pub program: String,
}

pub fn crashes() -> Vec<Crash> {
    // -r: newest first. Users see their own crashes; admins (wheel, systemd-journal) see all.
    output(
        "coredumpctl",
        &["list", "-r", "-q", "--no-pager", "--no-legend"],
    )
    .map(|t| parse_coredumps(&t))
    .unwrap_or_default()
}

/// Parses `coredumpctl list --no-legend`: "Sun 2026-12-13 14:05:01 CST 1234 1000 100 SIGSEGV
/// present /nix/store/…-firefox/bin/firefox 12.3M". The program shows by its file name, since
/// the Nix store path is long and the same for every user.
pub fn parse_coredumps(text: &str) -> Vec<Crash> {
    text.lines()
        .filter_map(|line| {
            let t: Vec<&str> = line.split_whitespace().collect();
            if t.len() < 10 {
                return None;
            }
            let time = t[2].get(..5).unwrap_or(t[2]);
            let exe = t[9];
            let program = exe.rsplit('/').next().unwrap_or(exe);
            Some(Crash {
                when: format!("{} {time}", t[1]),
                pid: t[4].to_owned(),
                signal: t[7].to_owned(),
                program: program.to_owned(),
            })
        })
        .collect()
}

/// The full `coredumpctl info` text of one crash.
pub fn crash_details(pid: &str) -> String {
    output("coredumpctl", &["info", "--no-pager", pid]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn df() {
        let text = "     1B-blocks         Avail\n 502392610816 123456789012\n";
        assert_eq!(parse_df(text), Some((502_392_610_816, 123_456_789_012)));
        assert_eq!(parse_df("header only\n"), None);
    }

    #[test]
    fn generations_and_units() {
        assert_eq!(generation_number("system-123-link"), Some(123));
        assert_eq!(generation_number("system"), None);
        assert_eq!(generation_number("system-profiles"), None);
        let failed = "cups.service loaded failed failed CUPS Scheduler\n● tlp.service loaded failed failed TLP\n";
        assert_eq!(parse_failed_units(failed), ["cups.service", "tlp.service"]);
        assert!(parse_failed_units("").is_empty());
    }

    #[test]
    fn os_release() {
        let text = "PRETTY_NAME=\"Yeti Linux 25.11 (Xantusia)\"\nID=nixos\nVERSION_ID='25.11'\nVERSION=\"25.11 (Xantusia)\"\n";
        assert_eq!(os_field(text, "ID"), "nixos");
        assert_eq!(os_field(text, "VERSION_ID"), "25.11");
        assert_eq!(os_field(text, "VERSION"), "25.11 (Xantusia)");
        assert_eq!(os_field(text, "PRETTY_NAME"), "Yeti Linux 25.11 (Xantusia)");
        assert_eq!(os_field(text, "NAME"), "");
    }

    #[test]
    fn cpu_and_memory() {
        let cpu = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz\nprocessor\t: 1\nmodel name\t: Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz\n";
        assert_eq!(
            parse_cpu(cpu),
            "Intel(R) Core(TM) i5-8500 CPU @ 3.00GHz × 2"
        );
        assert_eq!(parse_cpu(""), "");
        assert_eq!(
            parse_meminfo("MemTotal:        8034560 kB\nMemFree: 1 kB\n"),
            Some(8_227_389_440)
        );
        assert_eq!(parse_meminfo(""), None);
    }

    #[test]
    fn graphics() {
        let lspci = r#"00:00.0 "Host bridge" "Intel Corporation" "8th Gen Core Processor Host Bridge" -r07 "Dell" "Device 0861"
00:02.0 "VGA compatible controller" "Intel Corporation" "CoffeeLake-S GT2 [UHD Graphics 630]" "Dell" "Device 0861"
01:00.0 "3D controller" "NVIDIA Corporation" "GP108M [GeForce MX150]" -ra1 "Dell" "Device 0861"
"#;
        assert_eq!(
            parse_graphics(lspci),
            "Intel Corporation CoffeeLake-S GT2 [UHD Graphics 630]\nNVIDIA Corporation GP108M [GeForce MX150]"
        );
    }

    #[test]
    fn coredumps() {
        let text = "Sun 2026-12-13 14:05:01 CST 41234 1000 100 SIGSEGV present  /nix/store/abc-firefox-133.0/lib/firefox/firefox 12.3M\n\
                    Sat 2026-12-12 09:00:00 CST   871 1001 100 SIGABRT missing  /run/current-system/sw/bin/dolphin -\n\
                    garbage\n";
        assert_eq!(
            parse_coredumps(text),
            [
                Crash {
                    when: "2026-12-13 14:05".into(),
                    pid: "41234".into(),
                    signal: "SIGSEGV".into(),
                    program: "firefox".into()
                },
                Crash {
                    when: "2026-12-12 09:00".into(),
                    pid: "871".into(),
                    signal: "SIGABRT".into(),
                    program: "dolphin".into()
                },
            ]
        );
    }
}
