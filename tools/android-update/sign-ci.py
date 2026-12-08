"""Sign one aligned APK using the owner's repository secret. Never store the secret in build outputs."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

signer, template, output = sys.argv[1:]
credentials = json.loads(os.environ.pop("LUNORA_ANDROID_SIGNING"))
with tempfile.TemporaryDirectory() as tmp:
    key = Path(tmp, "mobile.p12")
    key.write_bytes(base64.b64decode(credentials["p12"], validate=True))
    env = {**os.environ, "LUNORA_SIGN_PASS": credentials["password"]}
    subprocess.run(["java", "-jar", signer, "sign", "--ks", str(key), "--ks-key-alias", "mobile",
                    "--ks-pass", "env:LUNORA_SIGN_PASS", "--v4-signing-enabled", "false",
                    "--out", output, template], env=env, check=True)
    subprocess.run(["java", "-jar", signer, "verify", "--print-certs", output], check=True)
