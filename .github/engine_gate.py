"""Identify the Git inputs covered by engine verification."""
import hashlib
import re
import subprocess as sp
import sys


def git(repo, *args):
    return sp.check_output(["git", "-C", repo, *args])


def revision(value):
    if not re.fullmatch("[0-9a-f]{40}", value):
        raise ValueError("Expected a full commit SHA")
    return value


def inputs(repo, commit):
    # Git entries include mode, type, object ID and raw path. Include whole
    # build trees and additions, not just files currently read by extractors.
    entries = git(repo, "ls-tree", "-rz", revision(commit)).split(b"\0")
    return fingerprint(entries)


def fingerprint(entries):
    digest = hashlib.sha256()
    for entry in filter(None, entries):
        path = entry.split(b"\t", 1)[1]
        if path != b".github/proof-revision" and path.startswith((b".github/", b"typescript/", b"python/", b"tests/",
                            b"crates/truco-engine/tests/", b"crates/truco-engine/benches/",
                            b"crates/truco-engine-py/src/")):
            continue
        if b"/" not in path and (path.endswith(b".md") or path in {
            b"LICENSE", b".editorconfig", b".npmrc", b"package.json", b"pnpm-lock.yaml",
            b"pnpm-workspace.yaml", b"pyproject.toml", b"uv.lock",
        }):
            continue
        digest.update(entry + b"\0")
    return digest.hexdigest()


if __name__ == "__main__":
    before, after = (inputs(".", sha) for sha in sys.argv[1:])
    print("changed=" + ("true" if before != after else "false"))
