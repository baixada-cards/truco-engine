"""Check signed proof results using Git objects only, never candidate programs."""
import hashlib
import re
import subprocess as sp
import sys
import tempfile
from pathlib import Path

SIGNER = "engine ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAfT/7XzevHY7lcEIcZazVJQCeTc+pKK8RcyQHPW1I6D"
NAMESPACE = "baixada-truco-engine-v1"
RECEIPT = ".github/engine-proof.sig"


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
        if path.startswith((b".github/", b"typescript/", b"python/", b"tests/",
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


def message(before, after):
    return f"{NAMESPACE} {before} {after}\n".encode()


def verify(before, after, signature):
    with tempfile.TemporaryDirectory() as folder:
        allowed = Path(folder, "allowed")
        allowed.write_text(SIGNER + "\n")
        sig = Path(folder, "proof.sig")
        sig.write_bytes(signature)
        sp.run(["ssh-keygen", "-Y", "verify", "-f", allowed, "-I", "engine",
                "-n", NAMESPACE, "-s", sig], input=message(before, after), check=True)


def check(repo, base, candidate):
    before, after = inputs(repo, base), inputs(repo, candidate)
    print(f"Engine inputs {before} -> {after}", flush=True)
    if before == after:
        print("Proof inputs unchanged. Reusing verified base.")
        return
    obj = f"{revision(candidate)}:{RECEIPT}"
    if int(git(repo, "cat-file", "-s", obj)) > 2048:
        raise ValueError("Oversized receipt")
    verify(before, after, git(repo, "cat-file", "blob", obj))


if __name__ == "__main__":
    try:
        check(".", *sys.argv[1:])
    except (sp.CalledProcessError, ValueError) as error:
        sys.exit(f"Engine proof required. See README.md for review instructions. {error}")
