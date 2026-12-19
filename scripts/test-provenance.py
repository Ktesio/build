"""Offline conformance test for the public Ktesio/build v0.0.36 release."""

import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

FIXTURES = Path(__file__).resolve().parent / "fixtures" / "provenance"
WORKFLOW = "Ktesio/build/.github/workflows/release.yml"
COMMIT = "49bf4b7ed9e521c7b7882c59247231861341a2f4"


class Provenance(unittest.TestCase):
    def setUp(self):
        gh = shutil.which("gh")
        if not gh:
            self.fail("Install gh on PATH")
        self.gh = Path(gh).resolve()
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        # Restore the signed LF bytes after a Git autocrlf checkout.
        for name in ("SHA256SUMS", "bundle.jsonl", "trusted_root.jsonl"):
            data = (FIXTURES / name).read_bytes()
            (self.work / name).write_bytes(data.replace(b"\r\n", b"\n"))
        self.sums = self.work / "SHA256SUMS"
        self.bundle = self.work / "bundle.jsonl"
        self.roots = self.work / "trusted_root.jsonl"

    def verify(self, *, repo="Ktesio/build", workflow=WORKFLOW, ref="refs/heads/main",
               commit=COMMIT, sums=None, bundle=None, roots=None):
        with tempfile.TemporaryDirectory(dir=self.work) as temp:
            home = Path(temp) / "home"
            home.mkdir()
            config = Path(temp) / "gh"
            config.mkdir()
            env = {
                "HOME": home, "USERPROFILE": home, "GH_CONFIG_DIR": str(config),
                "GH_PROMPT_DISABLED": "1", "GH_NO_UPDATE_NOTIFIER": "1",
                "HTTP_PROXY": "http://127.0.0.1:1", "HTTPS_PROXY": "http://127.0.0.1:1",
            }
            if "SystemRoot" in os.environ:
                env["SystemRoot"] = os.environ["SystemRoot"]
            return subprocess.run(
                [self.gh, "attestation", "verify", sums or self.sums,
                 "--repo", repo, "--signer-workflow", workflow,
                 "--source-ref", ref, "--source-digest", commit,
                 "--bundle", bundle or self.bundle,
                 "--custom-trusted-root", roots or self.roots, "--format", "json"],
                cwd=home, env=env, capture_output=True, timeout=15,
            )

    # int-6ety37#ac1
    def test_release(self):
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        [proof] = json.loads(result.stdout)
        subjects = proof["verificationResult"]["statement"]["subject"]
        expected = {"SHA256SUMS": hashlib.sha256(self.sums.read_bytes()).hexdigest()}
        for line in self.sums.read_text(encoding="ascii").splitlines():
            self.assertRegex(line, r"^[0-9a-f]{64} [ *]ktb-v0\.0\.36-[^/\s]+$")
            digest, name = line[:64], line[66:]
            self.assertNotIn(name, expected)
            expected[name] = digest
        self.assertEqual(len(expected), 6)
        self.assertCountEqual(
            [(item["name"], item["digest"]["sha256"]) for item in subjects],
            expected.items(),
        )

    # int-6ety37#ac1
    def test_rejections(self):
        changed = self.work / "changed"
        changed.mkdir()
        changed /= "SHA256SUMS"
        changed.write_bytes(self.sums.read_bytes() + b"\n")
        malformed = self.work / "broken.jsonl"
        malformed.write_bytes(b"{")
        forged = self.work / "forged.jsonl"
        data = json.loads(self.bundle.read_bytes())
        signature = data["dsseEnvelope"]["signatures"][0]
        raw = bytearray(base64.b64decode(signature["sig"]))
        raw[-1] ^= 1
        signature["sig"] = base64.b64encode(raw).decode()
        forged.write_text(json.dumps(data), encoding="utf-8")
        missing = self.work / "missing.jsonl"
        for name, args in [
            ("digest", dict(sums=changed)),
            ("repository", dict(repo="Ktesio/other")),
            ("workflow", dict(workflow="Ktesio/build/.github/workflows/ci.yml")),
            ("ref", dict(ref="refs/heads/develop")),
            ("commit", dict(commit="0" * 40)),
            ("missing bundle", dict(bundle=missing)),
            ("malformed bundle", dict(bundle=malformed)),
            ("signature", dict(bundle=forged)),
            ("unavailable roots", dict(roots=missing)),
            ("malformed roots", dict(roots=malformed)),
        ]:
            with self.subTest(case=name):
                self.assertEqual(self.verify(**args).returncode, 1)

    # int-6ety37#ac2
    def test_footprint(self):
        for path, size in [(self.sums, 537), (self.bundle, 10910), (self.roots, 39439)]:
            self.assertEqual(path.stat().st_size, size)
            print(path.name, size, "bytes")
        print(self.gh, self.gh.stat().st_size, "bytes")


if __name__ == "__main__":
    unittest.main()
