import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
UPSTREAM = ROOT.parent / "02-language/sudachi-rs"
SCRIPT = ROOT / "scripts/sudachi-patches.sh"


class SudachiPatchesTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="sudachi-patches-")
        self.addCleanup(temporary.cleanup)
        self.checkout = Path(temporary.name) / "checkout"
        subprocess.run(["git", "clone", "--shared", "--quiet", str(UPSTREAM), str(self.checkout)], check=True)

    def git(self, *args):
        return subprocess.run(["git", "-C", str(self.checkout), *args], check=True, capture_output=True)

    def run_script(self, *args):
        return subprocess.run([str(SCRIPT), *args], env=dict(os.environ, SUDACHI_RS=str(self.checkout)),
                              capture_output=True, text=True)

    def apply(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_missing_patches_are_reported_without_changes_then_applied_idempotently(self):
        before = self.git("status", "--porcelain").stdout
        self.assertEqual(self.run_script("--check").returncode, 1)
        self.assertEqual(self.git("status", "--porcelain").stdout, before)
        self.apply()
        diff = self.git("diff", "--binary").stdout
        self.apply()
        self.assertEqual(self.git("diff", "--binary").stdout, diff)
        self.assertEqual(self.run_script("--check").returncode, 0)
        self.git("add", "-u")
        self.assertEqual(self.run_script("--check").returncode, 0)

    def test_extra_worktree_edit_is_rejected_after_patches(self):
        self.apply()
        path = self.checkout / "sudachi/src/input_text/buffer.rs"
        path.write_text(path.read_text() + "\n// unexpected edit\n")
        diff = self.git("diff", "--binary").stdout
        self.assertNotEqual(self.run_script("--check").returncode, 0)
        self.assertEqual(self.git("diff", "--binary").stdout, diff)
        self.assertNotEqual(self.run_script().returncode, 0)

    def test_staged_edit_cannot_be_hidden_by_restoring_the_worktree(self):
        self.apply()
        path = self.checkout / "sudachi/src/analysis/node.rs"
        original = path.read_bytes()
        path.write_bytes(original + b"\n// staged edit\n")
        self.git("add", "sudachi/src/analysis/node.rs")
        path.write_bytes(original)
        before = self.git("diff", "--cached", "--binary").stdout
        self.assertNotEqual(self.run_script("--check").returncode, 0)
        self.assertEqual(self.git("diff", "--cached", "--binary").stdout, before)

    def test_unexpected_added_and_untracked_files_are_rejected(self):
        self.apply()
        path = self.checkout / "build.rs"
        path.write_text("fn main() {}\n")
        self.assertNotEqual(self.run_script("--check").returncode, 0)
        self.git("add", "build.rs")
        self.assertNotEqual(self.run_script("--check").returncode, 0)


if __name__ == "__main__":
    unittest.main()
