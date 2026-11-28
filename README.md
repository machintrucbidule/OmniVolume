# OmniVolume

One volume for the SteelSeries Arctis Nova Pro Omni on Windows.

Out of the box the headset has two volumes that ignore each other: the
Windows volume (keyboard keys, taskbar slider) and the hardware volume set by
the wheels on the headset and on the base station. OmniVolume ties them
together, in both directions:

- press a volume key or drag the Windows slider, and the headset's own
  volume follows;
- turn a wheel, and the Windows slider follows, with the usual on-screen
  volume indicator.

It lives in the notification area, has no window, and does nothing at all
while nothing changes.

OmniVolume is an independent project. It is **not affiliated with, endorsed
by, or supported by SteelSeries**. "SteelSeries" and "Arctis" are trademarks
of their owner. The protocol used was worked out by observation; see
[docs/protocol.md](docs/protocol.md).

## Supported hardware

| Headset | Status |
|---|---|
| Arctis Nova Pro Omni (USB id `1038:2290`) | Checked on real hardware, both directions |
| Arctis Nova Elite, Arctis Nova Pro Wireless, Arctis Nova Pro with GameDAC Gen 2 | Never tried on real hardware. Used by default. See below |

The other models are known from public projects only. OmniVolume uses them
like the Omni: it reads their wheel, which those projects describe as the
same report, and sends them a volume command that nobody has confirmed with
this program:

- Nova Elite: the Omni's own command, on the assumption that both speak the
  same protocol;
- Nova Pro Wireless and Nova Pro with GameDAC Gen 2: the command published
  for the Nova Pro Wireless by another project.

The menu then says "untested model". If it does not work on yours, or does
something unexpected, please
[open an issue](https://github.com/machintrucbidule/OmniVolume/issues): that
is how these models get fixed. To keep OmniVolume away from them entirely,
set `experimental_devices = "off"` in the settings file. See also
[CONTRIBUTING.md](CONTRIBUTING.md).

## Requirements

- Windows 10 or 11, 64-bit.
- SteelSeries GG with Sonar running, and a Sonar output (for instance
  "SteelSeries Sonar - Gaming") as the default Windows output. Without Sonar,
  the headset's own Windows output has a fixed volume that Windows cannot
  change, so there is nothing to synchronise with.

## Installation

Download `OmniVolume.exe` from the
[releases page](https://github.com/machintrucbidule/OmniVolume/releases), put
it wherever you like and run it. There is no installer and no administrator
right is needed. To build it yourself:

```
cargo build --release -p omnivolume
```

The executable is `target\release\OmniVolume.exe`. Only one copy runs at a
time; a second one exits at once.

## Using it

Everything is in the menu of the orange icon in the notification area:

- the version, whether the headset is connected, and the output followed;
- **Slider on even percentages** or **Slider on headset levels**: where the
  Windows slider is placed. On even percentages (the default) it stays on
  the 2 % steps of the volume keys, and about one wheel notch in nine does
  not move it. On headset levels it follows the headset's 57 levels exactly:
  every notch moves it, every key press is one level, and the percentages
  shown are uneven;
- **Volume curve**: linear, or two curves that keep the headset louder in
  the lower part of the slider, where the sound is otherwise faint;
- **Start with Windows**: adds or removes a shortcut in your Startup folder;
- **Check for updates**, which becomes **Update to x.y.z** when a newer
  version is published. One click downloads it, checks it and restarts;
- **Open settings file** and **Open log file**.

OmniVolume only acts while the default Windows output is one of the
headset's. Switch to your speakers and it waits, saying so in the menu. When
it starts following an output again, the quieter of the two sides wins, so
the sound never gets louder by itself.

Files it writes:

| File | Content |
|---|---|
| `%APPDATA%\OmniVolume\config.toml` | Settings, with comments |
| `%LOCALAPPDATA%\OmniVolume\OmniVolume.log` | State changes and errors, 512 KiB at most |
| `OmniVolume.lnk` in the Startup folder | Only if "Start with Windows" is on |

## Updates and network use

When it starts, OmniVolume makes one small HTTPS request to GitHub to read
the version number of the latest release. That is its only network use. If
a newer version exists, a menu line offers it; nothing is downloaded or
installed until you click. The download is checked against the SHA-256
published with the release, which catches a damaged file, not a release
that would itself have been tampered with. Set `check_updates = "off"` in
the settings file to make no request at start; the menu line still works.

Command line: `--console` prints what is done to the terminal the program
was started from; `--dry-run` observes and prints without changing anything.

## Known limits

- The hardware volume cannot be read while nothing moves. When the headset
  connects, the Windows slider is applied to it.
- Windows mute is left to Windows. Turning a wheel lifts it, like a volume
  key does.
- ChatMix is not handled; SteelSeries GG keeps doing it.
- Outputs are recognised by name ("SteelSeries", "Sonar" or "Arctis"). A
  Sonar output routed to something other than the headset is still followed.
- While the headset is unplugged, OmniVolume looks for it again every 1 to
  30 seconds; that is the only time it wakes up by itself.
- Not verified on real hardware since the first proof of concept, or at
  all: behaviour across sleep and resume, and across a real Windows logon
  with "Start with Windows" on.
- Windows may show a SmartScreen warning: the executable is not signed.
- Installing an update from the menu has not been tried end to end yet.

## Documentation

- [docs/spec.md](docs/spec.md): what the program must do, and how each
  point is checked.
- [docs/architecture.md](docs/architecture.md): how the code is organised.
- [docs/protocol.md](docs/protocol.md): what is known of the device's
  protocol, each item marked verified, assumed or unknown.
- [CHANGELOG.md](CHANGELOG.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits and license

Developed with the help of Claude, Anthropic's AI model.

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this
project by you, as defined in the Apache-2.0 license, shall be dual licensed
as above, without any additional terms or conditions.
