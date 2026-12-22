"""Check the proof input selection without a build or network access."""
import unittest

from engine_gate import fingerprint


class ProofInputs(unittest.TestCase):
    def test_covered(self):
        for path in ("Cargo.lock", "Cargo.toml", "crates/truco-engine/src/new.rs",
                     ".cargo/config.toml", ".github/proof-revision", "spec.lock.json"):
            with self.subTest(path=path):
                self.assertNotEqual(fingerprint([]), fingerprint([b"blob\t" + path.encode()]))

    def test_unrelated(self):
        for path in ("README.md", "tests/foo", "crates/truco-engine/tests/test.rs",
                     "python/a.py", "typescript/index.ts"):
            with self.subTest(path=path):
                self.assertEqual(fingerprint([]), fingerprint([b"blob\t" + path.encode()]))


if __name__ == "__main__":
    unittest.main()
