# Contributing

Thank you for looking into this. The project is small and has a few firm
rules, most of them about not harming anyone's headset.

## Hardware safety

- Read-only by default. Enumerating devices and listening to input reports
  is always fine.
- Never send a report whose effect is not established. No fuzzing, no
  guessing of opcodes, nothing that touches firmware, pairing or reset.
  One report published elsewhere is known to have reset a headset's
  settings; see the warning in [docs/protocol.md](docs/protocol.md).
- Models other than the Omni are sent a volume command taken from public
  sources, or assumed from the Omni, and are marked as untested in the
  program. Nothing else is ever sent to them: the status query that gives
  the battery level only goes to the Omni, where it was confirmed. A model is marked as verified
  only once someone has checked reading and writing on the real device.

## Getting another headset supported

If you own a model marked as untested, tell us whether it works. Either
way, the most useful thing is evidence:

1. `probe hid list --fields` shows the HID interfaces of the device.
2. `probe monitor` logs every input report with a timestamp while you turn
   the wheel one notch up, one notch down, then from one end to the other.
3. Open an issue with those two outputs. Remove serial numbers and device
   instance paths first: they identify your unit.

Reading the wheel can be confirmed that way. For writing, say whether the
headset's volume follows the Windows slider; `OmniVolume.exe --console`
prints each command as it is sent, and the log file records failures.

## Development

Requirements: a stable Rust toolchain with `rustfmt` and `clippy`, on
Windows, with the MSVC build tools.

```
git config core.hooksPath scripts/hooks
cargo test --workspace
```

The first line turns on the hooks. `pre-commit` must pass and takes a few
seconds: formatting, clippy with warnings as errors, the library tests, and
a privacy check. `pre-push` runs the whole suite and scans the history.

The privacy check needs a file that is never committed,
`local/privacy-patterns.txt`: one string per line that must never appear in
the repository (your user name, machine name, serial numbers, device
instance paths, audio endpoint ids). The check refuses to pass without it.

## Code rules

- `unsafe` only in `omnivolume-win`, each block with a `SAFETY` comment.
- No `unwrap` or `expect` outside tests; errors are typed.
- Decisions go in `omnivolume-core`, behind traits, with tests. Windows
  calls go in `omnivolume-win`, kept as thin as possible.
- Tests never wait: time comes from an injected clock. A test must be able
  to fail; when you add one, break the code once to see it fail.
- Dependencies are kept to the minimum, each one justified in `Cargo.toml`.
- In [docs/protocol.md](docs/protocol.md) every statement is marked
  verified, assumed or unknown. Do not promote a guess.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/), in English,
one logical change per commit, explaining why in the body.

## Releasing

1. Set the new version in the root `Cargo.toml` and move the "Unreleased"
   entries of `CHANGELOG.md` under it.
2. Commit, then tag that commit `vX.Y.Z`, the same number as in
   `Cargo.toml`.
3. Push the commit and the tag. The release workflow checks that the tag
   matches the version, runs the tests, builds `OmniVolume.exe` and
   publishes it with its SHA-256.

## License

By contributing you agree that your contribution is dual licensed under the
MIT and Apache-2.0 licenses, as stated in the README.
