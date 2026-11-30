# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). While
the version is below 1.0.0, a minor version may change behaviour.

## [Unreleased]

## [0.2.3]

### Added

- A Windows notification when the headset's battery reaches 20 %, once per
  discharge. Set `low_battery_alert` in the settings file to another level
  (1 to 99) or to `"off"`.
- While the headset is switched off, the tooltip and the menu say so
  ("Base station connected", then "Headset switched off or out of range")
  instead of leaving out the battery line.
- Releases come with a signed build provenance attestation, checked with
  `gh attestation verify OmniVolume.exe --repo machintrucbidule/OmniVolume`.

### Changed

- A settings file written by an older version is completed at start with
  the settings added since, at their default values and with their
  explanation; the values it had are kept.
- Untested models: the Arctis Nova Pro Wireless and the Nova Pro with
  GameDAC Gen 2 are sent the volume command `06 25 XX`, reported as working
  on a Nova Pro Wireless by another project, instead of `06 21 00 XX`.

## [0.2.2]

### Added

- While the headset charges from a cable, a battery icon gets a lightning
  bolt in its top right corner, and the tooltip and the menu say
  "charging". The OmniVolume icon is left as it is.

### Changed

- The large number, and the number inside the gauge, are a little smaller,
  to leave room for the lightning bolt without ever covering a digit.

## [0.2.1]

### Changed

- "Show battery level as icon" becomes a "Tray icon" submenu with five
  choices: the OmniVolume icon, the battery level as a large number (what
  0.2.0 did), as a small number, as a gauge going from green to red, or as
  a battery of that colour with the number inside. A settings file written by 0.2.0 keeps
  its meaning.

## [0.2.0]

### Added

- The headset's battery level, in the tooltip and in the menu. It is asked
  once when the headset connects, then follows what the device announces.
- "Show battery level as icon": the icon in the notification area becomes
  the battery level, as a number.

### Changed

- The program now tells Windows that it handles display scaling itself:
  its icon and its menu are no longer enlarged from a smaller picture.

## [0.1.1]

### Changed

- A missing headset is no longer looked for periodically: the program
  waits for Windows to report that a device appeared.
- Memory not in use is given back to Windows once the program is at rest:
  about 1.5 MiB of working set instead of 14.6 MiB.

## [0.1.0]

First version.

### Added

- Two-way synchronisation between the Windows volume and the hardware
  volume of the Arctis Nova Pro Omni, without feedback loop.
- Notification-area icon with a menu; no window.
- Choice of where the Windows slider is placed: even percentages or the
  headset's own 57 levels.
- Three volume curves; two keep the headset louder at low levels.
- Following of the default Windows output: pause on outputs that are not
  the headset's, and on resume the quieter side wins.
- Settings file, size-bounded log file, start with Windows, single instance.
- Update check at start and from the menu; a newer version is installed
  with one click, after its SHA-256 has been checked.
- Table of known headsets. Models other than the Omni were never tried on
  real hardware; they are used by default and can be turned off.
- `probe`, the read-only diagnostic tool used to work out the protocol.
