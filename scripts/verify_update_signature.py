"""Checks an installer's updater signature against the public key in
tauri.conf.json, the way Settings does before it installs an update.

Usage: python scripts/verify_update_signature.py <installer.exe> <installer.exe.sig>
Needs the `cryptography` package.
"""

import base64
import hashlib
import json
import pathlib
import sys

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

CONFIG = pathlib.Path(__file__).resolve().parent.parent / "apps/settings/src-tauri/tauri.conf.json"


def main(installer: str, signature: str) -> None:
    pubkey_text = base64.b64decode(json.loads(CONFIG.read_text())["plugins"]["updater"]["pubkey"]).decode()
    pk_box = base64.b64decode(pubkey_text.splitlines()[1])
    key_id, key = pk_box[2:10], Ed25519PublicKey.from_public_bytes(pk_box[10:])

    lines = base64.b64decode(pathlib.Path(signature).read_text().strip()).decode().splitlines()
    sig_box = base64.b64decode(lines[1])
    algorithm, sig_key_id, file_signature = sig_box[:2], sig_box[2:10], sig_box[10:]
    if sig_key_id != key_id:
        sys.exit("signed with a different key than the one in tauri.conf.json")

    data = pathlib.Path(installer).read_bytes()
    message = hashlib.blake2b(data, digest_size=64).digest() if algorithm == b"ED" else data
    key.verify(file_signature, message)
    trusted = lines[2].removeprefix("trusted comment: ").encode()
    key.verify(base64.b64decode(lines[3]), file_signature + trusted)
    print("updater signature OK")


main(*sys.argv[1:3])
