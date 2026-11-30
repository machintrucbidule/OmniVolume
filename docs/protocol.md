# Observed protocol: SteelSeries Arctis Nova Pro Omni

Working notes. Every statement carries one of three statuses:

- **verified**: observed directly, with the method stated;
- **assumed**: plausible, taken from another source or inferred, not yet observed here;
- **unknown**: not observed, with the planned way to find out.

Nothing in this file is a guarantee about other units or firmware versions.
Observations were made on one unit, on Windows 11, with SteelSeries GG running.

## Device identity

| Item | Value | Status | Method |
|---|---|---|---|
| USB vendor id | `0x1038` | verified | `HidD_GetAttributes` |
| USB product id | `0x2290` | verified | `HidD_GetAttributes` |
| Device version | `0x0132` | verified | `HidD_GetAttributes` (one unit, one firmware) |
| Product string | `Arctis Nova Pro Omni` | verified | `HidD_GetProductString` |
| Serial string over HID | not returned | verified | `HidD_GetSerialNumberString` fails |
| Whether headset and base enumerate as one USB device in every state | | unknown | re-run the inventory with the headset off, and over Bluetooth |

The product id differs from the Arctis Nova Pro Wireless (`0x12E0`) documented
by third-party work on that model. Nothing documented for that model is assumed
to hold here.

## HID interfaces

Obtained with `probe hid list --fields`, which opens each interface with an
access mask of zero and reads what the Windows HID class driver parsed from the
report descriptor. The raw report descriptor bytes have not been read.

| USB interface | Collection | Usage page / usage | Report id | Input | Output | Feature |
|---|---|---|---|---|---|---|
| 3 | 1 | `0xFFC0` / `0x0001` (vendor) | `0x01` | 64 | 64 | 1036 |
| 3 | 2 | `0xFF00` / `0x0001` (vendor) | `0x07` | 64 | 64 | 64 |
| 4 | none | `0x000C` / `0x0001` (Consumer Control) | `0x01` | 2 | none | none |

Lengths are in bytes and include the report id byte. Status: verified.

Vendor collections (verified): each report is a single opaque array of 8-bit
values, logical range 0..255. Field usages are `0x00F0` (input), `0x00F1`
(output) and `0x00F2` (feature) on the collection's usage page.

Consumer Control collection (verified): one input report made of six 1-bit
controls with usages `0x00B5` (Scan Next Track), `0x00B6` (Scan Previous
Track), `0x00B7` (Stop), `0x00CD` (Play/Pause), `0x00E9` (Volume Increment)
and `0x00EA` (Volume Decrement).

Consequences:

- No report id `0x06` is declared on any interface (verified). A command whose
  first byte on the wire is `06` cannot be sent as-is as a numbered report to
  this device; if such a command exists here, `06` would have to be payload
  after report id `0x01` or `0x07` (unknown).
- Whether any wheel emits Volume Increment / Decrement on the Consumer Control
  interface is unknown. To find out: passive monitoring of that interface.
- The role of each vendor collection is unknown. To find out: passive
  monitoring, then a capture of the vendor software's outgoing traffic.
- All three interfaces can be opened for shared reading (`GENERIC_READ`,
  sharing read and write) while the vendor software runs (verified with
  `probe monitor`). Whether a second reader changes what the vendor software
  receives is unknown; none was noticed.
- At rest, none of the three interfaces sent an input report during an
  8-second window (verified). A longer idle observation has not been done.

## Windows audio endpoints

Obtained with `probe audio list` (`IAudioEndpointVolume`, read only).

| Endpoint | Volume range | Increment | Steps | Hardware support mask | Status |
|---|---|---|---|---|---|
| Device render endpoint (headphones) | 0 dB .. 0 dB | 1 dB | 51 | `0x03` (volume, mute) | verified |
| Device capture endpoint (microphone) | 0 dB .. 0 dB | 1 dB | 51 | `0x03` (volume, mute) | verified |
| Sonar virtual render endpoints (Gaming, Chat, Microphone) | -96 dB .. 0 dB | 1.5 dB | 51 | `0x00` | verified |
| Sonar virtual capture endpoint (Microphone) | -96 dB .. 0 dB | 0.5 dB | 51 | `0x01` | verified |

The device's own endpoints report a zero-width volume range (minimum equals
maximum). This matches the symptom of a Windows slider that has no audible
effect on the device.

- Whether Windows still delivers volume-change notifications for an endpoint
  whose range is zero-width, and with which values, is unknown. To find out:
  register a notification callback and move the slider.
- The relation between a Sonar endpoint's volume and the hardware gain is
  unknown.

## Input reports on the `0xFF00` collection

Observed with `probe monitor` during one guided session (one action every few
seconds, in a known order). Reports are 64 bytes, report id `0x07` first; all
bytes after those shown were zero. Captured samples:
`tests/fixtures/input-reports-ff00.txt`.

| Action | Report | Status |
|---|---|---|
| Headset wheel, one notch up | `07 25 1b` | verified |
| Headset wheel, one notch down | `07 25 1c` | verified |
| Base wheel, one notch, then one notch back | `07 25 1b`, then `07 25 1c` | verified |
| Headset microphone button, pressed twice | `07 bb 00`, then `07 bb 01` | verified |
| None: the battery level changed | `07 b7 4d 63 08`, later `07 b7 45 64 08` | verified, see "Battery" |
| Keyboard volume keys | no report on any interface | verified |
| Volume slider of a Sonar endpoint moved in the vendor software | no report on any interface | verified |

During the same session nothing was received on the `0xFFC0` collection or on
the Consumer Control collection (verified, for these actions only).

## Input reports on the `0xFFC0` collection

About 30 seconds after the last guided action, bursts of reports arrived on
this collection (report id `0x01`), with no known user action on the device:

- `01 b0 01 00 01 00 52 63 08 01 02 0a 00 00 08 08 03 00...`, repeated; a later
  one ended in `... 08 08 02 00...` (verified as received, meaning unknown);
- `01 10` followed by five 12-byte NUL-padded ASCII fields reading `1.32.0`,
  `1.32.0`, `0.36.0`, `0.36.0`, `0.36.0` (verified as received). They look
  like firmware version strings, and `1.32.0` agrees with the device version
  `0x0132` (assumed).

The vendor software's window was opened or used at that moment (reported by
the user). These are therefore probably replies to queries it sent (assumed:
outgoing traffic is not visible to passive monitoring). To find out: capture
the vendor software's outgoing reports and pair them with these replies.
Whether the `b0` report carries the current volume is unknown; its bytes did
not contain the last volume value seen.

## Volume: reading the wheels

- Either wheel produces `07 25 XX`, where `XX` is an absolute value, not an
  increment: going up one notch then down one notch returned to the same
  value (verified).
- Both wheels act on the same value (verified: same values from both).
- `XX` ranges from `0x00` (loudest) to `0x38` (quietest), 57 values
  (verified by a full sweep of the headset wheel under monitoring: down to
  `0x38`, up to `0x00`).
- At either end, further notches in the same direction produce no report
  (verified).
- Turned slowly, the wheel changes `XX` by one per report, and every value
  from `0x38` down to `0x00` was seen. Turned fast, reports skip values (steps
  of 2 to 4 were seen), so a consumer must use the absolute value and never
  count reports (verified).
- The device sends these reports on its own: they were also received with
  the vendor software not running at all (verified).
- The unit of `XX` (an attenuation in dB is plausible) and whether `0x38` is
  silence are unknown.
- Whether the current value can be queried without a wheel movement is
  unknown. Until then the value is only known after the first movement.
- The wheels did not change any Windows endpoint volume, and Windows volume
  changes did not produce a report (verified): the two are independent.
- The meaning of the byte after `bb` (which value is "muted") is unknown.

## Outgoing traffic of the vendor software

Captured with USBPcap (device filter, packets truncated so that audio is not
recorded) while the vendor software was restarted and its device settings
were changed one by one. Decoded with a local script.

USB layout (verified from the injected descriptors): five interfaces. 0 is
Audio Control with two Feature Units, 1 and 2 are Audio Streaming, 3 and 4
are the HID interfaces described above. Interrupt IN endpoint `0x83` carries
the input reports of interface 3.

Transport (verified):

- Every command goes out as a HID `SET_REPORT` control transfer, output
  report id `0x01`, interface 3, 64 bytes: `01 <opcode> <arguments...>`,
  zero-padded. This is the `0xFFC0` collection.
- No interrupt OUT transfer was seen, and nothing was ever sent to report id
  `0x07` (the `0xFF00` collection, where volume changes are reported).
- Some commands are answered on endpoint `0x83` with an input report that
  repeats the opcode: `01 <opcode> <data...>`.
- Feature report id `0x01` (1036 bytes) is read with `GET_REPORT` and written
  with `SET_REPORT`; the blocks seen hold equaliser preset names (`FLAT`,
  `CUSTOM`) and frequency tables. Not needed for volume and not to be
  written.

Opcodes seen (all verified as sent; meaning unknown unless stated):

| Opcode | Arguments seen | Reply | Notes |
|---|---|---|---|
| `10` | none | `01 10` + version strings | polled about every 3 s |
| `b0` | none | `01 b0 01 00 01 00 4f 63 08 01 02 0a 00 00 08 08 02` | polled; status query, the reply holds the battery levels (verified, see "Battery") |
| `12` | none | `01 12` + ASCII digits | looks like a serial number (assumed); treat the reply as personal data |
| `80` | none | `01 80 03 06 01 00 00 01 01 04 01` | |
| `20` | none | none seen | sent repeatedly at start-up |
| `18` | `00`..`03` | none seen | precedes feature reads |
| `1a`, `1c`, `1e` | none | none seen | precede feature reads |
| `49`, `8d`, `95` | `00` or `01` | none seen | start-up and shutdown |
| `27`, `88`, `89`, `43`, `b2`, `c1` | `00` / `01` | none seen | look like on/off settings |
| `8a`, `b3`, `b8`, `bd` | `00`..`03` | none seen | look like small enumerations |
| `37`, `83`, `85`, `b9`, `bf` | `02`..`0a` | none seen | look like levels |
| `38`, `3c` | `01` + one byte | none seen | |
| `47` | `64 64 64 64` | none seen | four values of 100, sent once at start-up |

Mapping to the settings of the vendor software (assumed: inferred from the
order in which the settings were changed, the value ranges and the options
visible in its user interface; not confirmed one by one):

| Opcode | Setting | Values |
|---|---|---|
| `27` | volume limiter / gain | `00` off (high gain), `01` on (low gain) |
| `bd` | noise control mode | `00`..`02`; `02` was active noise cancelling |
| `b8` | noise cancelling level | `01`..`03` (low, medium, high) |
| `b9` | transparency level | up to `0a` |
| `37` | microphone volume | up to `0a` |
| `38 01` | sidetone of the boom microphone | level |
| `3c 01` | microphone noise control | `00` off .. `03` high |
| `bf` | brightness of the muted-microphone light | `01`..`0a` |
| `85` | brightness of the base display | up to `0a` |
| `c1` | automatic power-off delay | `00` never .. `06` |
| `b3` | home screen mode of the base display | `00`..`02` |
| `8a` | behaviour during a Bluetooth call | `00`..`02` |
| `47` | line-out mix levels | four bytes, `64` = 100 % |
| `49`, `8d` | host-software presence flags | `00` / `01` |

None of the settings offered by the vendor software is the headset volume.

## Comparison with the Arctis Nova Pro Wireless

Third-party projects document the protocol of the Arctis Nova Pro Wireless
(product id `0x12E0`): `hughes/GGWP` (FINDINGS.md) and
`Dymstro/nova-chatmix-linux`. Their claims were not verified here; what
follows compares them with what was observed on the Omni.

| Aspect | Nova Pro Wireless (third-party claims) | Omni (observed here) |
|---|---|---|
| Command prefix, host to device | `06` | `01` (verified) |
| Event prefix, device to host | `07` | `07` (verified) |
| Control collection | usage page `0xFFC0` | usage page `0xFFC0` (verified) |
| Volume event | `07 25 XX`, `00` max, `38` mute | `07 25 XX`, `00`..`38` (verified) |
| `49`, `8d` | ChatMix enable, Sonar icon | sent with `00`/`01` at start and stop (verified) |
| `bf` | light brightness, 1..10 | matches the mapping above (assumed) |
| `c1` | inactivity delay, 0..6 | matches the mapping above (assumed) |
| `12` | serial number | reply consistent with it (assumed) |
| `b0` | battery, as a level from 0 to 8 | battery in percent (verified, see "Battery") |
| Sidetone | `39` | `38` was seen instead (differs) |
| State dump | `06 20`, 64-byte reply with volume at byte 3 | `01 20` is sent by the vendor software, no reply was seen (differs or unknown) |

The Omni therefore appears to speak a variant of the same protocol family
with prefix `01` instead of `06` (assumed; several opcodes agree, at least
one differs).

Volume write on the Nova Pro Wireless, per those projects:

- GGWP: `06 21 00 XX`, `XX` from `00` (max) to `38`, second byte a "channel
  selector" (only `00` tested); stated as validated by ear and on the base
  display. It adds that `06 25 00 XX` has the same effect.
- nova-chatmix-linux: defines `06 25 XX` as a volume write (value in the
  byte right after the opcode) but never calls it.

The two sources disagree on the position of the value byte for opcode `25`.

## Volume: writing the gain

- During a full start-up of the vendor software and a change of every device
  setting on its page, no outgoing command used opcode `25`, and no outgoing
  byte matched the current volume value (verified on one capture).
- The vendor software does not set the hardware volume at start-up
  (verified on that capture).
- Windows itself sends a standard USB Audio `SET_CUR VOLUME_CONTROL` to
  Feature Unit 5, always with 0 dB (verified); this is the zero-width range
  seen from the bus side.
- Opcode `25` sent by the host sets the hardware volume (verified). Sending
  `01 25 30 30` (zero-padded to 64 bytes, output report id `0x01`, `0xFFC0`
  collection, `SET_REPORT`) while the volume was `0x1c` made the base
  display's gauge drop, and the next wheel notch up was reported as
  `07 25 2f`, so the volume had become `0x30`.
- The device does not report a volume change that the host initiated: no
  input report followed the write (verified over 20 seconds). A program
  that writes the volume therefore gets no echo to filter out, and must
  remember what it wrote.
- The value is the byte right after the opcode: after `01 25 28 2c`, the
  next wheel notch up was reported as `07 25 27`, so the volume had become
  `0x28`, not `0x2c` (verified). The command is therefore `01 25 XX`.
- The byte after the value was ignored for the two values tried (`30` and
  `2c`). That it is also ignored when zero is assumed: `01 25 XX 00` has not
  been sent as such.
- Only `0x30` and `0x28` have been written. Writing louder values, the two
  ends of the range and values above `0x38` is untested.
- Both writes were made with the vendor software running, without any
  visible conflict (verified).
- `01 21 00 XX` has not been tried on the Omni and is not needed.
- Before the program existed, only these two reports had been sent to the
  device by this project. The program sends `01 25 XX`, and the status
  query described under "Battery". Nothing else.

## Battery

- The device answers the status query `01 b0` (zero-padded to 64 bytes,
  sent like the volume command) with one input report on the `0xFFC0`
  collection (verified: sent once by this project, answered within a few
  milliseconds; the vendor software sends the same query over and over
  while its window is open, with no visible effect on the device).
- Byte 6 of the answer, report id at 0, is the charge of the battery in the
  headset, in percent (verified: the answer read
  `01 b0 01 00 01 00 46 64 07 01 02 0a 00 00 08 08 02` while the owner read
  70 % on the device, and `0x46` is 70).
- Byte 7 is the charge of the second battery, the one in the base station's
  charging slot, in percent (assumed: from Linux-Arctis-Manager; `0x63` and
  `0x64` were seen, which fits a battery kept charged).
- Byte 15 is a power state: `01` headset not reachable, `02` charging,
  `04` plugged in and not charging, `08` running on battery (from
  Linux-Arctis-Manager; `08`, `02` and `01` verified here, see below;
  `04` assumed).
  The other bytes are settings, by the same source, and are not used.
- The device announces a change by itself, with nothing asked, as
  `07 b7 HH BB PP` on the `0xFF00` collection: `HH` the headset's charge,
  `BB` the base's, `PP` the power state (verified for `HH`: three and a
  half minutes after the answer above, `07 b7 45 64 08` arrived during
  passive monitoring, `0x45` being 69; the two other bytes are assumed to
  be the same fields as in the answer, whose values they matched).
- Over 150 seconds of passive monitoring with a steady level, no such
  report arrived (verified): the level is only announced when it changes.
  This is why the program asks once when the headset connects.
- Charging from a cable (verified, passive monitoring, Arctis Nova Pro
  Omni): plugging a charging cable into the headset made the device
  announce `07 b7 58 64 02` within seconds, while the base station showed
  a lightning bolt on the headset's battery; pulling it out brought
  `07 b7 58 64 08`. The same happened on a first try. The charge itself
  did not change in between. Started with the cable plugged in, the
  program showed the headset as charging, so byte 15 of the answer to the
  status query read `02` too (verified through the program, not by
  reading the bytes).
- Switching the headset off and on (verified, passive monitoring, one
  try, Arctis Nova Pro Omni): switched off, the device announced
  `07 b7 00 64 01` within about 20 seconds of the start of the session,
  that is headset `0`, base `0x64`, power state `01`. Switched on again
  about 50 seconds later, it announced `07 b7 52 64 08`. Byte 15 of the
  answer to a status query sent by the vendor software just after was
  `08`, and byte 14 too.
- Other reports on the `0xFF00` collection came with it (verified as
  received, meaning unknown): `07 43 01`, `07 45 64 64 64 64` and
  `07 47 64 64 64 64` within a second after the switch-off; `07 80 03 02
  01 00 00 01 01 04 01` and `07 b5 04 01 08` within a second after the
  switch-on.
- Whether out of range gives the same `01` is assumed, not observed.
- Byte 14 of the answer reads `08` with the headset connected (verified);
  another project reports `04` with the headset off (assumed, not
  needed: byte 15 already tells).
- What is reported once a battery is full on the cable (`04` by the source
  above) is unknown. To find out: passive monitoring while doing so.
- The Nova Pro Wireless is said to report a level from 0 to 8 at the same
  place (assumed, from third-party projects), so nothing above is applied
  to that family.

## Other models

Nothing in this section was observed on real hardware by this project. It
comes from public projects, read on 2026-11-28, and every item is **assumed**.

| Model | Product id | Sources | Strength |
|---|---|---|---|
| Arctis Nova Elite | `0x2244` | Linux-Arctis-Manager, HeadsetControl issue 481 | two independent reports |
| Arctis Nova Elite (Sage & Gold) | `0x2270` | one comment in HeadsetControl issue 481 | one unit |
| Arctis Nova Pro Wireless | `0x12E0` | HeadsetControl, GGWP, nova-chatmix-linux, Linux-Arctis-Manager | code in four projects |
| Arctis Nova Pro Wireless X | `0x12E5` | HeadsetControl, Linux-Arctis-Manager | code in two projects |
| Arctis Nova Pro Wireless X | `0x225D` | Linux-Arctis-Manager | one project |
| Arctis Nova Pro, GameDAC Gen 2 | `0x12CB`, `0x12CD` | Linux-Arctis-Manager | one project |

- assumed: all of them report a wheel movement as `07 25 XX`, `XX` from
  `0x00` (loudest) to `0x38` (quietest), like the Omni.
- assumed: the Nova Elite uses the same layout as the Omni, commands with
  report id `01` on the `0xFFC0` collection. No source documents a volume
  write for it.
- assumed: the Nova Pro Wireless prefixes commands with `06`; GGWP documents
  `06 21 00 XX` and `06 25 00 XX` as volume writes for `0x12E0` only.
  VolumeRelay (read on 2026-11-30) documents `06 25 XX` instead, value
  right after the opcode as on the Omni, and states that `06 25 1c` moved
  the base display and the actual volume of one `0x12E0` to 50 %. It sends
  it with `WriteFile` on the collection with usage page `0xFFC0`, report id
  `06`, and states that the device sends no `07 25` back for a write. It
  also states that the GameDAC Gen 2 and the Nova Elite take the same
  write in Linux-Arctis-Manager; that is not so: those definitions only
  read `07 25` (checked at the revision it cites).
- assumed: the wired Nova Pro (GameDAC Gen 2) takes commands as HID class
  control transfers; no source documents a volume write for it.
- unknown: product ids of the PlayStation and white editions of the Nova Pro
  Wireless.
- warning, from HeadsetControl issue 481: `01 B1` with an empty payload
  switched noise cancelling off and reset settings on one Nova Elite. This
  project never sends it.

What the program does with this: unless `experimental_devices` is turned
off in the settings file, these models are used like the Omni. Their wheel
moves the Windows slider, and a volume command is sent to them:

- assumed, never sent by this project to a real device: `01 25 XX` to the
  Nova Elite, on the assumption that it shares the Omni's command;
- assumed, never sent by this project to a real device: `06 25 XX` to the
  Nova Pro Wireless and to the wired Nova Pro, the command VolumeRelay
  reports as working on a `0x12E0`. Versions up to 0.2.2 sent GGWP's
  `06 21 00 XX` instead. This program sends it with `HidD_SetOutputReport`
  (a `SET_REPORT` control transfer), not `WriteFile`; whether that makes a
  difference on these devices is unknown.

Either report is padded with zeros to the output report length the device
declares, and sent as a HID `SET_REPORT`, like for the Omni. Whether these
devices accept that length, that transport and that value range is unknown.

For the battery, the Nova Elite is only listened to (`07 b7`), on the
assumption that it shares the Omni's layout as Linux-Arctis-Manager
describes; it is not sent the status query. The other models are neither
asked nor listened to.

Sources: `github.com/Sapd/HeadsetControl`, `github.com/hughes/GGWP`,
`github.com/SarKurd/VolumeRelay`,
`github.com/Dymstro/nova-chatmix-linux`,
`github.com/elegos/Linux-Arctis-Manager`.
