//! Informes del sistema de Yeti Linux: reports about the machine (pending rebuild, low disk,
//! unsupported NixOS release...), system information to copy when asking for help, and the
//! list of crashed programs from systemd-coredump. A Rust rewrite of Linux Mint's mintreport.

mod checks;
mod system;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::{env, fs, io, thread};

use slint::{ModelRc, SharedString, StandardListViewItem, VecModel};

slint::include_modules!();

/// Frees space without touching the current system: old generations go, then the boot menu
/// is rewritten so it stops listing them. One doas prompt for both steps.
const FREE_SPACE: &str = "nix-collect-garbage --delete-older-than 14d && /run/current-system/bin/switch-to-configuration boot";
const RELEASE_NOTES: &str = "https://nixos.org/manual/nixos/stable/release-notes";

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    // Spanish unless --lang en, whatever the system locale says (like yetiwelcome).
    let lang = if lang_arg(env::args()) == "en" {
        "en"
    } else {
        "es"
    };
    select_language(lang);
    ui.set_lang(lang.into());
    ui.on_language_selected(|lang| select_language(&lang));

    let crashes: Rc<RefCell<Vec<system::Crash>>> = Rc::default();
    load_info(&ui);
    check(&ui);
    load_crashes(&ui, &crashes);

    ui.on_refresh({
        let (ui, crashes) = (ui.as_weak(), crashes.clone());
        move || {
            let ui = ui.unwrap();
            check(&ui);
            load_crashes(&ui, &crashes);
        }
    });

    ui.on_ignore({
        let ui = ui.as_weak();
        move |key| {
            let mut ignored = read_ignored();
            ignored.insert(key.to_string());
            if let Err(e) = write_ignored(&ignored) {
                eprintln!("yetireport: {}: {e}", ignored_path().display());
            }
            check(&ui.unwrap());
        }
    });

    ui.on_restore_ignored({
        let ui = ui.as_weak();
        move || {
            if let Err(e) = fs::remove_file(ignored_path())
                && e.kind() != io::ErrorKind::NotFound
            {
                eprintln!("yetireport: {}: {e}", ignored_path().display());
            }
            check(&ui.unwrap());
        }
    });

    ui.on_act({
        let ui = ui.as_weak();
        move |id| {
            let ui_strong = ui.unwrap();
            let Some((program, args)) = action(&id) else {
                return;
            };
            match Command::new(program).args(&args).spawn() {
                Ok(mut child) => {
                    ui_strong.set_action_error("".into());
                    let terminal = program == "konsole";
                    let ui = ui.clone();
                    thread::spawn(move || {
                        let _ = child.wait();
                        // The terminal closed: whatever it ran may have fixed the report.
                        if terminal {
                            let _ = ui.upgrade_in_event_loop(|ui| check(&ui));
                        }
                    });
                }
                Err(e) => ui_strong.set_action_error(format!("{program}: {e}").into()),
            }
        }
    });

    ui.on_crash_selected({
        let (ui, crashes) = (ui.as_weak(), crashes.clone());
        move |row| {
            let ui = ui.unwrap();
            let pid = usize::try_from(row)
                .ok()
                .and_then(|i| crashes.borrow().get(i).map(|c| c.pid.clone()));
            ui.set_crash_details(
                pid.map(|pid| system::crash_details(&pid))
                    .unwrap_or_default()
                    .into(),
            );
        }
    });

    ui.run()
}

/// The program each report's button runs. Admin actions run in Konsole, where doas asks for
/// the password and the output stays on screen (--hold).
fn action(id: &str) -> Option<(&'static str, Vec<&'static str>)> {
    let terminal = |args: &[&'static str]| {
        let mut all = vec!["--hold", "-e"];
        all.extend_from_slice(args);
        Some(("konsole", all))
    };
    match id {
        "rebuild-pending" => terminal(&["doas", "nixos-rebuild", "switch"]),
        "out-of-date" => terminal(&["doas", "nixos-rebuild", "switch", "--upgrade"]),
        "low-space" | "many-generations" => terminal(&["doas", "sh", "-c", FREE_SPACE]),
        "failed-units" => terminal(&["systemctl", "--failed", "--no-pager"]),
        "release-eol" | "new-release" => Some(("xdg-open", vec![RELEASE_NOTES])),
        _ => None,
    }
}

/// Runs the checks in the background (df and systemctl can take a moment) and shows the
/// reports that were not ignored.
fn check(ui: &MainWindow) {
    ui.set_checking(true);
    let weak = ui.as_weak();
    thread::spawn(move || {
        let reports = checks::reports(&system::facts());
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let ignored = read_ignored();
            let shown: Vec<Report> = reports
                .iter()
                .filter(|r| !ignored.contains(&r.key))
                .map(|r| {
                    let (detail, detail2) = r.detail.split_once('|').unwrap_or((&r.detail, ""));
                    Report {
                        id: r.id.into(),
                        detail: detail.into(),
                        detail2: detail2.into(),
                        key: r.key.as_str().into(),
                    }
                })
                .collect();
            ui.set_reports(ModelRc::new(VecModel::from(shown)));
            ui.set_ignored_count(ignored.len() as i32);
            ui.set_checking(false);
        });
    });
}

fn load_info(ui: &MainWindow) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let i = system::info();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_os(i.os.into());
            ui.set_generation(i.generation.into());
            ui.set_kernel(i.kernel.into());
            ui.set_computer(i.computer.into());
            ui.set_bios(i.bios.into());
            ui.set_cpu(i.cpu.into());
            ui.set_memory(i.memory.into());
            ui.set_disk(i.disk.into());
            ui.set_graphics(i.graphics.into());
            ui.set_desktop(i.desktop.into());
            ui.set_hostname(i.hostname.into());
        });
    });
}

fn load_crashes(ui: &MainWindow, store: &RefCell<Vec<system::Crash>>) {
    let list = system::crashes();
    let rows: Vec<ModelRc<StandardListViewItem>> = list
        .iter()
        .map(|c| {
            let cells: Vec<StandardListViewItem> = [&c.when, &c.program, &c.signal, &c.pid]
                .iter()
                .map(|s| StandardListViewItem::from(SharedString::from(s.as_str())))
                .collect();
            ModelRc::new(VecModel::from(cells))
        })
        .collect();
    ui.set_crashes(ModelRc::new(VecModel::from(rows)));
    ui.set_crash_details("".into());
    *store.borrow_mut() = list;
}

/// The value after `--lang`: "en", or "es" (the default) for anything else.
fn lang_arg(args: impl IntoIterator<Item = String>) -> &'static str {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--lang" {
            return if args.next().as_deref() == Some("en") {
                "en"
            } else {
                "es"
            };
        }
    }
    "es"
}

/// Spanish is the source language of the .slint file, which Slint selects as "".
fn select_language(lang: &str) {
    let bundled = if lang == "en" { "en" } else { "" };
    if let Err(e) = slint::select_bundled_translation(bundled) {
        eprintln!("yetireport: {lang}: {e}");
    }
}

/// `$XDG_CONFIG_HOME/yetireport/ignored`, falling back to `~/.config`. One key per line.
fn ignored_path() -> PathBuf {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
    config.join("yetireport/ignored")
}

fn read_ignored() -> BTreeSet<String> {
    parse_ignored(&fs::read_to_string(ignored_path()).unwrap_or_default())
}

fn parse_ignored(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

fn write_ignored(keys: &BTreeSet<String>) -> io::Result<()> {
    let path = ignored_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text: String = keys.iter().map(|k| format!("{k}\n")).collect();
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn language_flag() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(lang_arg(args(&["yetireport"])), "es");
        assert_eq!(lang_arg(args(&["yetireport", "--lang", "en"])), "en");
        assert_eq!(lang_arg(args(&["yetireport", "--lang", "fr"])), "es");
        assert_eq!(lang_arg(args(&["yetireport", "--lang"])), "es");
    }

    #[test]
    fn ignored_keys() {
        let keys = parse_ignored("new-release:26.11\n\n  low-space \nlow-space\n");
        assert_eq!(
            keys.into_iter().collect::<Vec<_>>(),
            ["low-space", "new-release:26.11"]
        );
    }

    /// Every report the checks can produce has a title in the UI, and every button runs
    /// something except "reboot-pending", which only asks for a restart.
    #[test]
    fn every_report_has_text_and_action() {
        let ui = include_str!("../ui/yetireport.slint");
        for id in [
            "failed-units",
            "low-space",
            "rebuild-pending",
            "reboot-pending",
            "release-eol",
            "new-release",
            "out-of-date",
            "many-generations",
        ] {
            assert!(
                ui.contains(&format!("r.id == \"{id}\"")),
                "no text for {id}"
            );
            assert!(
                include_str!("checks.rs").contains(&format!("\"{id}\"")),
                "unknown id {id}"
            );
            assert_eq!(action(id).is_none(), id == "reboot-pending", "{id}");
        }
    }

    /// Every `@tr` string in the UI (the Spanish text) has a non-empty English entry, and the
    /// .po file holds no entry the UI no longer uses.
    #[test]
    fn every_string_has_spanish_and_english() {
        let unquote = |s: &str| s.trim().trim_matches('"').to_owned();
        let mut english = HashMap::new();
        let mut msgid = None;
        for line in include_str!("../lang/en/LC_MESSAGES/yetireport.po").lines() {
            if let Some(s) = line.strip_prefix("msgid ") {
                msgid = Some(unquote(s));
            } else if let Some(s) = line.strip_prefix("msgstr ") {
                english.insert(msgid.take().unwrap(), unquote(s));
            }
        }
        english.remove(""); // the header

        let ui = include_str!("../ui/yetireport.slint");
        let spanish: Vec<&str> = ui
            .split("@tr(\"")
            .skip(1)
            .map(|s| &s[..s.find('"').unwrap()])
            .collect();
        assert!(
            spanish.len() >= 40,
            "found only {} @tr strings",
            spanish.len()
        );
        for es in &spanish {
            let en = english
                .get(*es)
                .unwrap_or_else(|| panic!("no English for {es:?}"));
            assert!(!en.trim().is_empty(), "empty English for {es:?}");
            assert_eq!(es.matches("{}").count(), en.matches("{}").count(), "{es:?}");
        }
        for es in english.keys() {
            assert!(
                spanish.contains(&es.as_str()),
                "unused English entry {es:?}"
            );
        }
    }
}
