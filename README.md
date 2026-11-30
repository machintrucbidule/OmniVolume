<p align="center">
  <img src="assets/icon/OmniVolume.svg" alt="OmniVolume icon: an orange faceted octagon with a ring cut out of it and a pierced centre, one stem pointing up, one to the left, and a small stud between them" width="112">
</p>

# OmniVolume

[![Latest release](https://img.shields.io/github/v/release/machintrucbidule/OmniVolume?label=release)](https://github.com/machintrucbidule/OmniVolume/releases/latest)
[![Tests](https://img.shields.io/github/actions/workflow/status/machintrucbidule/OmniVolume/ci.yml?branch=main&label=tests)](https://github.com/machintrucbidule/OmniVolume/actions/workflows/ci.yml)
[![MIT or Apache-2.0 licence](https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue)](#licence)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows11&logoColor=white)](#requirements)
[![Made with Rust](https://img.shields.io/badge/made%20with-Rust-B7410E?logo=rust&logoColor=white)](#building-from-source)
[![About 1.5 MB of memory](https://img.shields.io/badge/memory-~1.5%20MB-2EA44F)](#memory)

**One volume for the SteelSeries Arctis Nova Pro Omni.** Out of the box the headset
has two volumes that ignore each other: the Windows volume (keyboard keys, taskbar
slider) and the hardware volume of the wheels on the headset and on the base station.
OmniVolume ties them together, in both directions, from a tray icon that takes about a
megabyte and a half of memory.

OmniVolume is an independent project. It is **not affiliated with, endorsed by, or
supported by SteelSeries**. "SteelSeries" and "Arctis" are trademarks of their owner.
The protocol used was worked out by observation; see
[docs/protocol.md](docs/protocol.md).

## Features

- **Keys and slider move the headset.** Press a volume key or drag the Windows slider,
  and the headset's own volume follows.
- **Wheels move Windows.** Turn the wheel of the headset or of the base station, and
  the Windows slider follows, with the usual on-screen volume indicator.
- **No feedback loop.** A change made by OmniVolume is never mistaken for one of yours,
  and the two sides never chase each other.
- **Your slider, your way.** The Windows slider stays on the even percentages of the
  volume keys, or follows the headset's 57 levels exactly (your choice).
- **Volume curve.** Linear, or two curves that keep the headset louder in the lower
  part of the slider, where the sound is otherwise faint.
- **Follows the output.** OmniVolume only acts while the default Windows output is one
  of the headset's. Switch to your speakers and it waits; when it comes back, the
  quieter of the two sides wins, so the sound never gets louder by itself.
- **Battery level.** The headset's charge is in the tooltip and in the menu, and the
  tray icon can show it instead of the OmniVolume icon: as a number, large or small,
  as a gauge that goes from green to red, or as both (your choice). A lightning
  bolt appears in its top right corner while the headset charges from a cable.
- **Low battery warning.** A Windows notification when the headset's battery
  reaches 20 %, once per discharge: another one only comes after a charge. The level
  can be changed, or the warning turned off, with `low_battery_alert` in the settings
  file.
- **From the tray icon.** No window: everything is in the menu of the orange icon next
  to the clock, including starting with Windows.
- **Updates in one click.** A newer version is offered in the menu, downloaded and
  checked only when you ask for it.
- **Light.** About 1.5 MB of memory once at rest ([details](#memory)), and no processor
  time at all while nothing changes (it only reacts to events).

## Supported hardware

| Headset | Status |
|---|---|
| Arctis Nova Pro Omni (USB id `1038:2290`) | Checked on real hardware, both directions |
| Arctis Nova Elite, Arctis Nova Pro Wireless, Arctis Nova Pro with GameDAC Gen 2 | Never tried on real hardware. Used by default. See below |

The other models are known from public projects only. OmniVolume uses them like the
Omni: it reads their wheel, which those projects describe as the same report, and sends
them a volume command that nobody has confirmed with this program:

- Nova Elite: the Omni's own command, on the assumption that both speak the same
  protocol;
- Nova Pro Wireless and Nova Pro with GameDAC Gen 2: the command another project
  reports as working on a Nova Pro Wireless.

The menu then says "untested model". If it does not work on yours, or does something
unexpected, please [open an issue](https://github.com/machintrucbidule/OmniVolume/issues):
that is how these models get fixed. To keep OmniVolume away from them entirely, set
`experimental_devices = "off"` in the settings file. See also
[Contributing](#contributing).

## Requirements

- Windows 10 or 11 (64-bit). No administrator rights are needed.
- SteelSeries GG with Sonar running, and a Sonar output (for instance "SteelSeries
  Sonar - Gaming") as the default Windows output. Without Sonar, the headset's own
  Windows output has a fixed volume that Windows cannot change, so there is nothing to
  synchronise with.

## Installation

Download **`OmniVolume.exe`** from the [latest release](../../releases/latest), put it
wherever you like and run it. It is a single file that never installs anything. Only
one copy runs at a time; a second one exits at once.

### The Windows warning on first run

The file is not digitally signed (a code-signing certificate costs money every year),
so Windows does not know its publisher. When you open it the first time, Windows may
show:

> **Windows protected your PC**
> Microsoft Defender SmartScreen prevented an unrecognized app from starting. Running
> this app might put your PC at risk.
> App: OmniVolume.exe — Publisher: Unknown publisher

Click **More info**, then **Run anyway**. Some browsers may also say, while
downloading, that the file "isn't commonly downloaded": open the download list and
choose **Keep**. Each release publishes the SHA-256 digest of the file
(`OmniVolume.exe.sha256`), and the program is built from this repository by the
[release workflow](.github/workflows/release.yml), so you can check what you run.
From version 0.2.3, GitHub also signs a statement that the file was built by that
workflow, from which commit. With the [GitHub CLI](https://cli.github.com), check it
with:

```
gh attestation verify OmniVolume.exe --repo machintrucbidule/OmniVolume
```

## Using it

Click the OmniVolume icon next to the clock (either button). If you do not see it, it may
be behind the **^** arrow of the taskbar. The menu holds everything:

- the version, whether the headset is connected (or switched off), its battery level,
  and the output followed;
- **Slider on even percentages** or **Slider on headset levels**: where the Windows
  slider is placed. On even percentages (the default) it stays on the 2 % steps of the
  volume keys, and about one wheel notch in nine does not move it. On headset levels it
  follows the headset's 57 levels exactly: every notch moves it, every key press is one
  level, and the percentages shown are uneven;
- **Volume curve**: linear, louder at low levels, or much louder at low levels;
- **Tray icon**: what the icon shows. The OmniVolume icon (the default), or the
  headset's battery level as a large number, a small number, a gauge, or a gauge
  with the number inside. A number alone is light or dark like the taskbar, and
  orange from 20 % down. The gauge empties, green down to 80 % then turning yellow
  and red by degrees; with the number inside, the whole battery takes that colour.
  While the headset charges from a cable, a lightning bolt sits in the top right
  corner. Nothing changes size for it: the numbers always leave it room and slide
  away from it, and the gauge keeps its place under it;
  The OmniVolume icon comes back while the level is not known (headset unplugged or
  switched off);
- **Start with Windows**: adds or removes a shortcut in your Startup folder;
- **Check for updates**, which becomes **Update to x.y.z** when a newer version is
  published;
- **Open settings file** and **Open log file**;
- **Quit**.

Files it writes:

| File | Content |
|---|---|
| `%APPDATA%\OmniVolume\config.toml` | Settings, with comments |
| `%LOCALAPPDATA%\OmniVolume\OmniVolume.log` | State changes and errors, 512 KiB at most |
| `OmniVolume.lnk` in the Startup folder | Only if "Start with Windows" is on |

Command line: `--console` prints what is done to the terminal the program was started
from; `--dry-run` observes and prints without changing anything.

## Memory

Measured from outside the process on a test PC with the release program, headset
connected and output followed (the figures vary a little from one PC to another):

| Situation | Memory |
|---|---|
| Just started | about 14.6 MB, most of it system libraries shared with other programs |
| At rest (five seconds after the last thing that happened) | about 1.5 MB |

Over 60 seconds of rest it uses no processor time: every thread is blocked on an event.
`scripts/measure.ps1` repeats the measurement on a running copy.

## Updates

When it starts (and when you click **Check for updates** in the menu), OmniVolume asks
GitHub whether a newer version is published here. When there is one, the menu line
becomes **Update to x.y.z**: one click downloads it, checks its SHA-256 digest against
the one published with the release, replaces the file and restarts. Nothing is
downloaded or installed without your click.

- The check at start can be turned off: set `check_updates = "off"` in the settings
  file. The menu line still works.
- The digest catches a damaged file, not a release that would itself have been
  tampered with. The signed statement above does, when you check it by hand; the
  program itself does not check it.
- The request is the same for everyone and carries nothing about you or your PC.

## Uninstalling

Untick **Start with Windows** if it is on, pick **Quit** in the menu, then delete
`OmniVolume.exe`. To leave nothing behind, also delete the folders
`%APPDATA%\OmniVolume` and `%LOCALAPPDATA%\OmniVolume`. The headset keeps the volume it
had; nothing else was changed on your PC.

## Privacy

OmniVolume sends nothing about you. The only network traffic is the update check
described above. The log file (**Open log file** in the menu) holds technical events
only.

## Known limits

- The hardware volume cannot be read while nothing moves. When the headset connects,
  the Windows slider is applied to it.
- Windows mute is left to Windows. Turning a wheel lifts it, like a volume key does.
- ChatMix is not handled; SteelSeries GG keeps doing it.
- The battery level is only read on the Arctis Nova Pro Omni. A Nova Elite is listened
  to but never asked, so its level only appears once it changes; the other models show
  none.
- Outputs are recognised by name ("SteelSeries", "Sonar" or "Arctis"). A Sonar output
  routed to something other than the headset is still followed.
- While the headset is unplugged, OmniVolume sleeps until Windows reports that a device
  appeared, then looks for the headset for about ten seconds.

## Building from source

Requirements: Windows, a stable [Rust](https://rustup.rs) toolchain with the MSVC build
tools.

```
cargo build --release -p omnivolume
```

The program is `target\release\OmniVolume.exe`. The checks a change must pass
(formatting, lints with warnings as errors, the tests, a privacy check) run as git
hooks; [CONTRIBUTING.md](CONTRIBUTING.md) says how to turn them on.

Releases: pushing a version tag (`v0.2.0`) makes the release workflow run the tests,
build `OmniVolume.exe` and publish it with its SHA-256 digest.

| Path | Content |
|---|---|
| `crates/omnivolume-core` | Pure logic: protocol, volume mapping and curves, loop prevention, reconnection, settings, log file, updates |
| `crates/omnivolume-win` | Windows plumbing: HID, Core Audio, tray icon and battery number, startup shortcut, HTTPS |
| `crates/omnivolume` | The program: wiring, menu, updater |
| `crates/probe` | The read-only diagnostic tool used to work out the protocol |
| `scripts/` | Git hooks, privacy and history checks, measurement, icon rendering |
| `docs/` | [Specification](docs/spec.md), [architecture](docs/architecture.md), [protocol](docs/protocol.md) |

See also the [changelog](CHANGELOG.md).

## Contributing

OmniVolume was only ever tried on one headset, the Arctis Nova Pro Omni. If you own one
of the models marked as untested, telling us whether it works, with the output of the
`probe` tool, is the most helpful contribution there is.
[CONTRIBUTING.md](CONTRIBUTING.md) explains how, along with the hardware safety rules:
nothing is ever sent to a headset unless its effect is established.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in this project by you, as defined
in the Apache-2.0 license, shall be dual licensed as above, without any additional
terms or conditions.

## How this project is made

OmniVolume is developed by Claude, Anthropic's AI: it wrote the code, the tests and the
documentation, under the direction of the project's author. Quality does not rest on
trust: every change must pass the automated tests and checks (formatting, lints, a
privacy check), every statement about the headset's protocol is marked verified,
assumed or unknown, and the synchronisation was tried by hand on a real headset, in
both directions.
