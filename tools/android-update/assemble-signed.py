"""Reassemble an owner-signed APK and verify its payload against the emulator-tested build."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


def digest(path):
    with path.open("rb") as stream:
        return hash_stream(stream)


def hash_stream(stream):
    result = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        result.update(chunk)
    return result.hexdigest()


def verify_payload(base, signed):
    with zipfile.ZipFile(base) as original, zipfile.ZipFile(signed) as final:
        before, after = original.namelist(), final.namelist()
        if len(set(before)) != len(before) or sorted(before) != sorted(after):
            raise ValueError("APK entry inventory changed")
        for name in before:
            with original.open(name) as a, final.open(name) as b:
                if hash_stream(a) != hash_stream(b):
                    raise ValueError(f"APK entry changed: {name}")


def assemble(manifest_path, base, out):
    release = json.loads(manifest_path.read_text(encoding="utf-8"))
    if digest(base) != release["template_sha256"]:
        raise ValueError("Unexpected Android build")
    patch = manifest_path.with_name("signed.patch").resolve()
    # -p2 maps both before/Lunora.apk and after/Lunora.apk to the copy in this empty directory.
    with tempfile.TemporaryDirectory() as work:
        signed = Path(work, "Lunora.apk")
        shutil.copyfile(base, signed)
        subprocess.run(["git", "apply", "--binary", "-p2", str(patch)], cwd=work, check=True)
        if digest(signed) != release["apk_sha256"]:
            raise ValueError("Signed APK digest mismatch")
        verify_payload(base, signed)
        out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(signed, out)


def prepare(manifest, base, signed, run_id, version):
    verify_payload(base, signed)
    with tempfile.TemporaryDirectory() as work:
        for folder, source in (("before", base), ("after", signed)):
            dest = Path(work, folder, "Lunora.apk")
            dest.parent.mkdir()
            shutil.copyfile(source, dest)
        diff = subprocess.run(
            ["git", "-c", "core.autocrlf=false", "diff", "--binary", "--no-index",
             "--", "before/Lunora.apk", "after/Lunora.apk"],
            cwd=work, stdout=subprocess.PIPE,
        )
        if diff.returncode != 1 or b"GIT binary patch" not in diff.stdout or len(diff.stdout) > 1024 * 1024:
            raise ValueError("Expected a small binary signature delta")
    manifest.parent.mkdir(parents=True, exist_ok=True)
    manifest.with_name("signed.patch").write_bytes(diff.stdout)
    release = {"version": version, "run_id": int(run_id), "template_sha256": digest(base), "apk_sha256": digest(signed)}
    manifest.write_text(json.dumps(release, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    if len(sys.argv) == 7 and sys.argv[1] == "prepare":
        prepare(*(Path(arg).resolve() for arg in sys.argv[2:5]), *sys.argv[5:])
    else:
        assemble(*(Path(arg).resolve() for arg in sys.argv[1:]))
