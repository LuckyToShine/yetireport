# yetireport

The system reports app ("Informes del sistema") of [Yeti Linux](https://luckytoshine.github.io/yetilinux/), a free NixOS-based system with KDE Plasma 6 for school computer labs. It is a Rust rewrite of Linux Mint's [mintreport](https://github.com/linuxmint/mintreport) 1.6.9, built with [Slint](https://slint.dev), in the same style as [yetiwelcome](https://github.com/LuckyToShine/yetiwelcome) and [yetinanny](https://github.com/LuckyToShine/yetinanny). It opens in Spanish, like the Yeti Linux website, and also speaks English.

## Screenshots

With sample reports, so every kind of card shows.

**Avisos (Reports)**

![Avisos](screenshots/1-avisos.png)

**Fallos de programas (Program crashes)**

![Fallos de programas](screenshots/2-fallos.png)

## What it shows

Three pages:

- **Avisos (Reports):** what is worth fixing on this machine, most urgent first. Each card has an action and an "Ignorar" button.
- **Información del sistema (System information):** NixOS version, current generation, kernel, computer and BIOS, CPU, memory, disk, graphics, desktop and host name, with a "Copiar" button for help requests.
- **Fallos de programas (Program crashes):** programs that crashed, from `coredumpctl list` (systemd-coredump is on by default in NixOS), newest first. Selecting one shows `coredumpctl info`, which can be copied. Users see their own crashes; admins in `wheel` see everyone's.

mintreport's reports were about apt, Ubuntu releases, Timeshift, codecs and language packs, none of which exist on NixOS. yetireport has its own:

| Report | Shows when | Button |
| --- | --- | --- |
| Hay servicios que no arrancaron | `systemctl --failed` lists units | Konsole with `systemctl --failed` |
| Queda poco espacio en el disco del sistema | the disk of `/nix/store` has under 10 % or under 5 GB free | Liberar espacio |
| Hay cambios sin aplicar | something under `/etc/nixos`, or the yetinanny blocklist, changed after the last rebuild | `doas nixos-rebuild switch` |
| Reinicia el equipo para terminar de actualizar | the running kernel, initrd or modules differ from the current system's (the same check NixOS prints after a switch) | none |
| NixOS XX.YY ya no recibe actualizaciones | the release is past its seven months of support | NixOS release notes |
| Ya salió NixOS XX.YY | a newer release is out while this one is still supported | NixOS release notes |
| El sistema lleva N días sin actualizarse | the last rebuild is over 30 days old | `doas nixos-rebuild switch --upgrade` |
| Hay N generaciones del sistema guardadas | more than 30 `system-*-link` generations | Liberar espacio |

"Liberar espacio" runs, after one doas prompt, `nix-collect-garbage --delete-older-than 14d` and then `switch-to-configuration boot`, so the boot menu stops listing the deleted generations. The cards say that those generations cannot be restored afterwards.

Admin actions open Konsole with `--hold`, where doas asks for the admin's password and the output stays on screen. When Konsole closes, the reports are checked again.

"Ignorar" stores the report's key in `$XDG_CONFIG_HOME/yetireport/ignored` (default `~/.config`). Release reports include the version in the key, so ignoring "NixOS 26.11 is out" does not hide 27.05. On a lab machine the `student` home is `tmpfs`, so ignored reports come back after a reboot; admins with a persistent home keep them.

Not ported: mintreport's tray icon (`mintreport-tray`) and the USB/PCI device lists. Crash reports show `coredumpctl info` but do not build a backtrace with gdb.

## Behavior

- Spanish by default, whatever the system locale. The ES / EN switch at the bottom left changes the language live; `yetireport --lang en` starts in English. The Spanish text is written in `ui/yetireport.slint` inside `@tr(...)`, and `lang/en/LC_MESSAGES/yetireport.po` holds the English; both are compiled into the binary.
- The checks run in a background thread, so the window opens at once.
- Reading needs no privileges. Only the actions ask for a password.

## Build

```sh
nix-shell --run 'cargo run'     # development
nix-shell --run 'cargo test'    # tests: checks, parsers and that every string has English
nix-build                       # package: bin, .desktop file and icon
```

To install on a Yeti Linux machine, add the package to `environment.systemPackages`:

```nix
(pkgs.callPackage ./yetireport { })
```

## Layout

- `src/checks.rs`: which reports apply, from plain facts (dates, sizes, versions). No I/O, fully tested.
- `src/system.rs`: reads the machine (`/etc/os-release`, `/proc`, `/sys/class/dmi`, `df`, `systemctl`, `lspci`, `coredumpctl`) and parses the output.
- `src/main.rs`: connects the checks to the window, the actions and "Ignorar".
- `ui/yetireport.slint`: the window and all its text.

## Credits and license

A rewrite of [mintreport](https://github.com/linuxmint/mintreport) by Linux Mint; thanks to the Linux Mint team. GPL-3.0-or-later, like the original.
