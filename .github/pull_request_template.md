<!-- Thank you! A larger change: please agree on the design in an issue or discussion first. -->

## What and why

<!-- What changes, which problem it solves (with numbers if you have them), the issue it closes. -->

## Checks

<!-- What you ran and the result (docs/RULES.md 2 says which checks a change needs). -->

- [ ] `cargo test --release -p phonon-core` (core/)
- [ ] `.\gradlew.bat :shared:desktopTest` (apps/), if the apps change
- [ ] `python -m pytest` (python/), if Python changes
- [ ] Tried in the app (PC / phone), if the UI changes: what you looked at

## On air

- [ ] This does **not** change what is sent on air
- [ ] It does: PROTOCOL.md, its test vector and DECISIONS.md are updated in this PR

## Licence

By sending this PR you agree to publish it under Apache-2.0. A new dependency has a
permissive licence (MIT, Apache-2.0, BSD, zlib, OFL) and is in the app's open-source list.
