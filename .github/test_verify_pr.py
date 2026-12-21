"""Offline regression tests for the public PR verifier."""
import base64
import subprocess
import unittest
from unittest.mock import patch

import verify_pr as pr


class PullRequest(unittest.TestCase):
    def setUp(self):
        self.head = pr.gate.git(".", "rev-parse", "HEAD").decode().strip()
        records = pr.gate.git(".", "ls-tree", "-rz", self.head)
        entries = []
        for line in filter(None, records.split(b"\0")):
            meta, name = line.decode().split("\t", 1)
            mode, kind, sha = meta.split()
            if name != pr.gate.RECEIPT:
                entries.append(dict(path=name, mode=mode, type=kind, sha=sha))
        self.response = dict(truncated=False, tree=entries[::-1])

    def test_metadata_matches_git_with_unrelated_additions(self):
        self.response["tree"].append(dict(path="tests/foo", mode="100644",
                                          type="blob", sha="a" * 40))
        with patch.object(pr, "api", return_value=self.response):
            pr.main(self.head, self.head)

    def test_incomplete_response_fails_closed(self):
        self.response["truncated"] = True
        with patch.object(pr, "api", return_value=self.response):
            with self.assertRaises(ValueError):
                pr.main(self.head, self.head)

    def test_changed_source_needs_matching_receipt(self):
        self.response["tree"].append(dict(path="crates/truco-engine/src/new.rs",
                                          mode="100644", type="blob", sha="b" * 40))
        with patch.object(pr, "api", return_value=self.response):
            with self.assertRaises(SystemExit):
                pr.main(self.head, self.head)
        receipt = dict(path=pr.gate.RECEIPT, mode="100644", size=5,
                       type="blob", sha="c" * 40)
        self.response["tree"].append(receipt)
        blob = dict(encoding="base64", sha=receipt["sha"],
                    content=base64.b64encode(b"bogus").decode())
        with patch.object(pr, "api", side_effect=[self.response, blob]):
            with self.assertRaises(subprocess.CalledProcessError):
                pr.main(self.head, self.head)


if __name__ == "__main__":
    unittest.main()
