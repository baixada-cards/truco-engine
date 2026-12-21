"""Compare a public GitHub PR tree with a trusted local base, without fetching PR code."""
import base64
import json
import subprocess
import sys

import engine_gate as gate


def api(path):
    return json.loads(subprocess.check_output(
        ["gh", "api", "repos/baixada-cards/truco-engine/git/" + path]))


def read_tree(commit):
    response = api(f"trees/{gate.revision(commit)}?recursive=1")
    if response.get("truncated") is not False:
        raise ValueError("Incomplete GitHub tree")
    records = []
    receipt = None
    for item in response["tree"]:
        if item["type"] == "tree":
            continue
        path = item["path"].encode()
        if b"\0" in path or b"\xef\xbf\xbd" in path:
            raise ValueError("Non-roundtripping GitHub path")
        sha = gate.revision(item["sha"])
        header = f'{item["mode"]} {item["type"]} {sha}\t'.encode()
        records.append((path, header + path))
        if path == gate.RECEIPT.encode():
            receipt = item
    return [entry for _, entry in sorted(records)], receipt


def main(base, head):
    expected = gate.inputs(".", gate.revision(base))
    records, receipt = read_tree(head)
    actual = gate.fingerprint(records)
    print(f"Engine inputs {expected} -> {actual}", flush=True)
    if expected == actual:
        print("Proof inputs unchanged. Reusing verified base.")
        return
    if not receipt or receipt["mode"] != "100644" or receipt["size"] > 2048:
        sys.exit("Changed inputs require a proof receipt. See README.md.")
    blob = api("blobs/" + receipt["sha"])
    if blob["encoding"] != "base64" or blob["sha"] != receipt["sha"]:
        raise ValueError("Invalid proof blob")
    gate.verify(expected, actual, base64.b64decode(blob["content"]))


if __name__ == "__main__":
    main(*sys.argv[1:])
