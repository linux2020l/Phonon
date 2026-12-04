"""Signing keys for signed transmissions (Ed25519), the same keys as the PC app's.

Legal on amateur bands: a signature hides nothing, it proves who sent it.
Keys are kept OUTSIDE the project, in %USERPROFILE%\\.phonon\\ (PHONON_HOME moves it):
  signing_key        your secret key (never share it, never commit it)
  trusted_keys.txt   'CALLSIGN KEY' lines of the stations you trust

Usage:
    python tools/keys.py new CALLSIGN       make your key pair (once; refuses to overwrite)
    python tools/keys.py show               your public key line + fingerprint, to share
    python tools/keys.py trust "CALLSIGN KEY"   add another station's public key
    python tools/keys.py untrust "CALLSIGN KEY" remove one
    python tools/keys.py list               the trusted keys

Then: encode.py ... --sign   (decode.py says who signed it and whether it is valid)
The work is done by the apps' calls on the Rust core (phonon/app.py).
"""

import argparse
import sys

from phonon import app


def main() -> int:
    ap = argparse.ArgumentParser(description="signing keys (Ed25519)")
    sub = ap.add_subparsers(dest="cmd", required=True)
    new = sub.add_parser("new", help="make your key pair")
    new.add_argument("callsign")
    new.add_argument("--force", action="store_true", help="replace an existing key (the old one is lost)")
    sub.add_parser("show", help="your public key, to share")
    trust = sub.add_parser("trust", help="trust another station's key")
    trust.add_argument("line", help='"CALLSIGN KEY" as their keys.py show prints it')
    untrust = sub.add_parser("untrust", help="stop trusting a key")
    untrust.add_argument("line", help='"CALLSIGN KEY" as keys.py list --lines prints it')
    lst = sub.add_parser("list", help="the trusted keys")
    lst.add_argument("--lines", action="store_true", help="the whole key lines")
    args = ap.parse_args()

    home = app.use_keys()
    try:
        if args.cmd == "new":
            key_file = home / "signing_key"
            if key_file.exists():
                if not args.force:
                    print(f"ERROR: {key_file} exists (keys.py show; --force replaces it, the old key is lost)")
                    return 1
                key_file.unlink()
            app.call("make_key", args.callsign)
            print(f"Key made:     {key_file}  (secret: never share it)")
            args.cmd = "show"
        if args.cmd == "show":
            me = app.call_json("key_info")
            if not me:
                print("No key yet: keys.py new CALLSIGN")
                return 1
            print(f"Public key:   {me['line']}")
            print(f"Fingerprint:  {me['fingerprint']}  (read it out to check a key)")
            print('Others add it with:  keys.py trust "' + me["line"] + '"')
            return 0
        if args.cmd == "trust":
            call = app.call("trust_key", args.line)
            fp = next(k["fingerprint"] for k in app.call_json("trusted_keys") if k["callsign"] == call)
            print(f"Trusted:      {call}, fingerprint {fp}  ({home / 'trusted_keys.txt'})")
            return 0
        if args.cmd == "untrust":
            print(f"Removed:      {app.call('untrust_key', args.line)}")
            return 0
    except ValueError as e:
        print(f"ERROR: {e}")
        return 1
    keys = app.call_json("trusted_keys")
    if not keys:
        print(f"No trusted keys yet ({home / 'trusted_keys.txt'})")
    for k in keys:
        print(f"{k['callsign']:12} {k['line'] if args.lines else k['fingerprint']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
