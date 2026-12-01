"""Generate lastest.json for the supplied MyTip installers and optionally publish it."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys
from urllib.request import Request, urlopen

ORIGIN = "https://mytip.oss-cn-beijing.aliyuncs.com"
KEY = "lastest.json"
SUFFIXES = ("x64-setup.exe", "universal.dmg", "amd64.deb")


def version_number(version):
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError(f"Invalid stable version: {version}")
    return tuple(map(int, version.split(".")))


def manifest_bytes(manifest):
    minimum = manifest.get("minSupportedVersion")
    if minimum is not None and version_number(minimum) > version_number(manifest["version"]):
        raise ValueError("minSupportedVersion must be at most the published version")
    body = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()
    if len(body) > 65536:
        raise ValueError("Release notes exceed the client's manifest size limit")
    return body


def publish(manifest, installers):
    import oss2

    auth = oss2.AuthV4(os.environ["OSS_ACCESS_KEY_ID"], os.environ["OSS_ACCESS_KEY_SECRET"])
    bucket = oss2.Bucket(auth, "https://oss-cn-beijing.aliyuncs.com", "mytip", region="cn-beijing")
    try:
        previous = json.loads(bucket.get_object(KEY).read())
    except oss2.exceptions.NoSuchKey:
        previous = None
    if previous:
        if version_number(previous["version"]) > version_number(manifest["version"]):
            print("A newer stable release is already available.", file=sys.stderr)
            return
        if previous["version"] == manifest["version"]:
            manifest["files"] = sorted(set(previous["files"]) | set(manifest["files"]))

    if previous and "minSupportedVersion" not in manifest and "minSupportedVersion" in previous:
        manifest["minSupportedVersion"] = previous["minSupportedVersion"]
    body = manifest_bytes(manifest)
    for path in installers:
        # A retry can reuse a previously uploaded installer only if its bytes match.
        if not bucket.object_exists(path.name):
            bucket.put_object_from_file(path.name, str(path), headers={
                "Cache-Control": "public, max-age=31536000, immutable",
                "Content-Disposition": f'attachment; filename="{path.name}"',
                "x-oss-forbid-overwrite": "true",
            })
        with urlopen(f"{ORIGIN}/{path.name}", timeout=60) as remote, path.open("rb") as local:
            if hashlib.file_digest(remote, "sha256").digest() != hashlib.file_digest(local, "sha256").digest():
                raise ValueError(f"Published installer differs from local file: {path.name}")

    bucket.put_object(KEY, body, headers={
        "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-cache",
    })
    with urlopen(Request(f"{ORIGIN}/{KEY}", headers={"Cache-Control": "no-cache"}), timeout=30) as remote:
        if json.load(remote) != manifest:
            raise ValueError("The public update manifest does not match the release")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("installers", type=Path, nargs="+")
    parser.add_argument("--notes", default="")
    parser.add_argument("--min-supported-version", default=os.environ.get("MYTIP_MIN_SUPPORTED_VERSION") or None)
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    version_number(args.version)
    allowed = {f"MyTip_{args.version}_{suffix}" for suffix in SUFFIXES}
    for path in args.installers:
        if path.name not in allowed or not path.is_file() or not path.stat().st_size:
            parser.error(f"Missing or unexpected installer for {args.version}: {path}")
    manifest = {"version": args.version, "notes": args.notes,
                "files": sorted({p.name for p in args.installers})}
    if args.min_supported_version is not None:
        manifest["minSupportedVersion"] = args.min_supported_version
    if args.publish:
        publish(manifest, args.installers)
    else:
        sys.stdout.buffer.write(manifest_bytes(manifest))


if __name__ == "__main__":
    main()
