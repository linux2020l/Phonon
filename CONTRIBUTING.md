# Contributing to Phonon

Thank you for helping. Phonon is a beta: the most useful help right now is **testing and
reporting**, especially with real radios.

## Reports and results

- **Something went wrong**: in the app, **Settings -> Report a problem**, or
  [open an issue](../../issues/new/choose). The forms ask for what is needed to fix it.
- **A transmission did not come through**: the *Reception problem* form. A recording
  (*Settings -> Save the audio heard*, then *Share the last recording*) helps most.
- **Questions, ideas, test results** (which radio, which modem, what distance, what worked):
  [Discussions](../../discussions).
- **A security problem**: see [SECURITY.md](SECURITY.md), not a public issue.

## Code

Before a larger change, open an issue or a discussion first: the protocol has reasons
behind most of its choices ([docs/DECISIONS.md](docs/DECISIONS.md)), and it is easier to
agree on the design before the code.

- **Where things are**: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- **How to build and test**: [docs/COMMANDS.md](docs/COMMANDS.md). The usual checks:

  ```powershell
  cargo test --release -p phonon-core        # from core/, ~1 min
  .\gradlew.bat :shared:desktopTest          # from apps/, ~1.5 min
  python -m pytest                           # from python/, ~2 min
  ```

- **Rules for the code** (what never to do, what each change must check):
  [docs/RULES.md](docs/RULES.md).
- **Anything sent on air** (a modem, a header field, the FEC) changes
  [docs/PROTOCOL.md](docs/PROTOCOL.md), its test vector and
  [docs/DECISIONS.md](docs/DECISIONS.md) in the same pull request. Test vectors are computed
  by running code, never typed by hand.
- A new modem or FEC is compared against the previous one with the simulator
  (`python/tools/sweep.py`), with a clock error (`--ppm 30`).
- Code, comments, docs and commit messages are in English. The apps are in English and
  Ukrainian: a new text in the UI needs both.

## License

Phonon is GPL-3.0-or-later. By sending a pull request you agree that your contribution is
published under the same license. A new dependency must have a compatible license (MIT,
Apache-2.0, BSD, zlib, OFL, LGPL) and is added to the app's open-source list.

## Conduct

Be kind and constructive: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
