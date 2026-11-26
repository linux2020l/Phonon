"""Signing keys for signed transmissions (imgsound/signing.py, Ed25519).

Legal on amateur bands: a signature hides nothing, it proves who sent it.
Keys are kept OUTSIDE the project, in %USERPROFILE%\\.imgsound\\ :
  signing_key        your secret key (never share it, never commit it)
  trusted_keys.txt   'CALLSIGN KEY' lines of the stations you trust

Usage:
    python keys.py new CALLSIGN       make your key pair (once; refuses to overwrite)
    python keys.py show               your public key line + fingerprint, to share
    python keys.py trust "CALLSIGN KEY"   add another station's public key
    python keys.py list               the trusted keys

Then: encode.py ... --sign   (decode.py says who signed it and whether it is valid)
"""

import argparse
import sys

from imgsound import signing


def main() -> int:
    ap = argparse.ArgumentParser(description="signing keys (Ed25519)")
    sub = ap.add_subparsers(dest="cmd", required=True)
    new = sub.add_parser("new", help="make your key pair")
    new.add_argument("callsign")
    new.add_argument("--force", action="store_true", help="replace an existing key (the old one is lost)")
    sub.add_parser("show", help="your public key, to share")
    trust = sub.add_parser("trust", help="trust another station's key")
    trust.add_argument("line", help='"CALLSIGN KEY" as their keys.py show prints it')
    sub.add_parser("list", help="the trusted keys")
    args = ap.parse_args()

    key_file = signing.home() / "signing_key"
    if args.cmd == "new":
        if key_file.exists() and not args.force:
            print(f"ERROR: {key_file} exists (keys.py show; --force replaces it, the old key is lost)")
            return 1
        s = signing.Signer.new(args.callsign)
        path = s.save()
        print(f"Key made:     {path}  (secret: never share it)")
        args.cmd = "show"
    if args.cmd == "show":
        if not key_file.exists():
            print("No key yet: keys.py new CALLSIGN")
            return 1
        s = signing.Signer.load()
        print(f"Public key:   {s.line()}")
        print(f"Fingerprint:  {signing.fingerprint(s.public_key)}  (read it out to check a key)")
        print('Others add it with:  keys.py trust "' + s.line() + '"')
        return 0
    ring = signing.KeyRing()
    if args.cmd == "trust":
        try:
            call = ring.trust(args.line)
        except ValueError as e:
            print(f"ERROR: {e}")
            return 1
        pk = next(iter(ring.keys[call]))
        print(f"Trusted:      {call}, fingerprint {signing.fingerprint(pk)}  ({ring.path})")
        return 0
    if not ring.keys:
        print(f"No trusted keys yet ({ring.path})")
    for call, keys in sorted(ring.keys.items()):
        for pk in keys:
            print(f"{call:12} {signing.fingerprint(pk)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
