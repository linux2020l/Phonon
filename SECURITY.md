# Security

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private report instead:
[**Report a vulnerability**](../../security/advisories/new) (the *Security* tab of this
repository). Only the maintainer sees it.

Helpful in a report: the version (Settings -> About), the platform, what an attacker can do
and how (for example, a crafted signal or file that crashes the receiver or reads memory it
should not).

## What counts

Phonon decodes audio from anyone in range, so the receiver must survive any signal. Examples:

- a signal, a WAV file or a received object that crashes the app, hangs it or makes it use
  unbounded memory;
- a size or a count read from the air that is used before it is checked;
- a signature (Ed25519) that verifies when it should not, or an encrypted message that can
  be read or changed without the key;
- the app writing outside its own folders.

## Supported versions

Phonon is a beta: only the latest release gets fixes.
