# Architecture

## Crates

| Crate | Role | `unsafe` |
|---|---|---|
| `omnivolume-core` | All the decisions. Pure Rust, no Windows call, no clock, no thread | forbidden |
| `omnivolume-win` | Windows bindings: HID, audio endpoints, tray icon, shortcut, and so on | only here, module by module |
| `omnivolume` | The program (`OmniVolume.exe`): wires the two together | forbidden |
| `probe` | Read-only diagnostic tool used to work out the protocol | forbidden |

The split exists so that everything that can go wrong silently is testable
without a headset. `omnivolume-win` and the two binaries have no automated
test: they are checked by running them on the real device.

## `omnivolume-core`

| Module | Content |
|---|---|
| `protocol` | Decoding of the wheel report, encoding of the volume command |
| `devices` | The table of known headsets and which of them may be written to |
| `mapping` | Slider scalar, slider step and hardware value conversions; grids and curves |
| `sync` | `Engine`: turns an event into the single command, if any, that brings the other side in line. All loop prevention is here |
| `controller` | Applies the engine's commands through two traits, `Hardware` and `WindowsVolume`, and turns a failed write into a lost device |
| `reconnect` | Delay between attempts to find a missing headset |
| `config` | Text format of the settings file |
| `logfile` | The size-bounded log file |
| `update` | Version comparison and SHA-256, for the update check |
| `hid_path` | Parsing of Windows HID device paths |

Time is injected through the `Clock` trait, so no test waits. The engine
never calls back by itself: when it needs to act later it exposes a
`deadline`, and the caller sends `Event::Tick` when the time has come.

## `omnivolume-win`

| Module | Content |
|---|---|
| `hid` | Enumeration of HID interfaces, shared read-only access to one of them |
| `hid_out` | Sending an output report: the only code that writes to the device |
| `hid_watch` | Notification that a HID interface appeared |
| `audio`, `audio_watch` | Audio endpoints; following the default one, and the only code that sets a Windows volume |
| `output_watch` | Notification that the default output changed |
| `keys` | Synthetic volume key press, to show the Windows volume indicator |
| `tray` | Notification-area icon, its menu, and the message loop |
| `badge` | Drawing the battery level as an icon: number, gauge, or both |
| `startup` | Shortcut in the Startup folder |
| `instance` | Single-instance guard |
| `http` | HTTPS download through the client that ships with Windows |
| `memory` | Giving unused memory back to Windows once at rest |
| `console`, `localtime` | Attaching to the parent terminal; local date and time |

Every `unsafe` block carries a `SAFETY` comment; a lint enforces it.

## Threads

```
main thread          tray icon and menu: blocked in GetMessage
sync thread          owns the Controller: blocked on a channel
device thread        blocked reading the headset's wheel and battery reports,
                     or, while the headset is away, waiting for a device
                     to appear
answers thread       blocked reading the answers to the status query; lives
                     as long as the headset is connected
Windows threads      volume and default-output notifications (owned by Windows)
```

The device thread, the Windows callbacks and the menu all send messages to
the sync thread over one channel. The sync thread is the only one that
decides or writes anything. It waits without a time limit, except while the
engine has a deadline pending.

## One wheel notch, end to end

1. The device thread reads `07 25 XX` and sends `Wheel(XX)`.
2. The engine records the hardware value, starts the 250 ms hold, and
   returns `SetWindows(position)` unless the slider is already there.
3. The program places the slider one key step away from that position and
   presses a volume key, so that Windows shows its indicator.
4. Windows reports both changes. The first is flagged as the program's own
   and ignored. The second falls within the hold and is ignored too; on the
   headset grid, if the key did not land exactly, the slider is corrected at
   once.

## Safety rules built into the code

- Only the models listed in `devices` are ever written to, each with the
  volume command of its family and nothing else.
- The volume command cannot be encoded with a value outside the range.
- `probe send` only sends reports from a fixed list in its source.
- The program never reads or writes the registry and needs no elevation.

## Checks

`scripts/hooks/pre-commit` (formatting, clippy with warnings as errors,
library tests, privacy check on the index) runs in a few seconds.
`scripts/hooks/pre-push` runs the whole test suite and scans the complete
history for personal data and for secrets. Continuous integration repeats
formatting, clippy and tests on Windows.
