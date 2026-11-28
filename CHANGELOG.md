# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). While
the version is below 1.0.0, a minor version may change behaviour.

## [Unreleased]

### Added

- Update check at start and from the menu; a newer version is installed
  with one click, after its SHA-256 has been checked.
- The version is shown at the top of the menu.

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
- Table of known headsets. Models other than the Omni are off by default
  and, when turned on, read-only.
- `probe`, the read-only diagnostic tool used to work out the protocol.
