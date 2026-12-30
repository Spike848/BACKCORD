"""testing/with-fake-discord: a test finds a fake of its own, its result comes
through, nothing is left, and a program asked for its list gets no fake. A
stand-in for bun answers as the fake does."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "with-fake-discord"
BUN = """#!/usr/bin/env bash
echo "$$" >"$BUN_SAID.pid"
echo "$*" >"$BUN_SAID"
echo "fake Discord on http://127.0.0.1:4321 (3 messages)" >&2
exec sleep 60
"""
PROGRAM = """#!/usr/bin/env bash
echo "server=${BACKCORD_DISCORD_TEST_SERVER:-none} data=${XDG_DATA_HOME:-none} arguments=$*"
[[ -z "${XDG_DATA_HOME:-}" ]] || [[ -d "$XDG_DATA_HOME" && -d "$TMPDIR" ]] || exit 9
exit "${ENDS_WITH:-0}"
"""


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "the script runs on Linux")
class WithFakeDiscordTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)
        # The script finds the repository from its own place.
        for name in ("testing", "bin", "tmp"):
            (self.folder / name).mkdir()
        shutil.copy(SCRIPT, self.folder / "testing/with-fake-discord")
        self.program("bin/bun", BUN)
        self.said = self.folder / "bun-said"

    def program(self, name, text):
        path = self.folder / name
        path.write_text(text, encoding="utf-8")
        path.chmod(0o755)
        return str(path)

    def run_test(self, name, *arguments, ends_with=0):
        environment = {"PATH": f"{self.folder / 'bin'}:{os.environ['PATH']}", "TMPDIR": str(self.folder / "tmp"),
                       "BUN_SAID": str(self.said), "ENDS_WITH": str(ends_with)}
        return subprocess.run(["bash", str(self.folder / "testing/with-fake-discord"),
                               self.program(name, PROGRAM), *arguments],
                              env=environment, capture_output=True, text=True, timeout=30)

    def test_a_test_gets_a_fake_of_its_own(self):
        done = self.run_test("backcord_core-1f", "--exact", "discord_text::tests::one", "--nocapture", "--ignored",
                             ends_with=101)
        self.assertEqual(done.returncode, 101, done.stderr)
        self.assertIn("server=http://127.0.0.1:4321 data=/", done.stdout)
        self.assertIn("arguments=--exact discord_text::tests::one --nocapture --ignored", done.stdout)
        self.assertNotIn("--env", self.said.read_text(encoding="utf-8"))
        self.assertTrue((self.folder / "target/fake-discord-discord_text-tests-one.log").exists())
        # Its folders and its fake are gone.
        self.assertEqual(list((self.folder / "tmp").iterdir()), [])
        with self.assertRaises(ProcessLookupError):
            os.kill(int(Path(f"{self.said}.pid").read_text(encoding="utf-8")), 0)

    def test_the_environments_test_gets_it(self):
        self.assertEqual(self.run_test("fake_env-2a", "--exact", "shows", "--ignored").returncode, 0)
        self.assertIn("--env testing/envs/example.json", self.said.read_text(encoding="utf-8"))

    def test_the_others_just_run(self):
        for name, arguments in (("backcord_core-1f", ("--list", "--format", "terse")),
                                ("fake_server-3c", ("--exact", "calls::one", "--ignored"))):
            done = self.run_test(name, *arguments)
            self.assertIn("server=none data=none", done.stdout)
            self.assertFalse(self.said.exists(), "no fake was started")

    def test_a_fake_that_ends_fails_the_test(self):
        self.program("bin/bun", "#!/usr/bin/env bash\necho 'no such file' >&2\nexit 1\n")
        done = self.run_test("backcord_core-1f", "--exact", "discord_text::tests::one")
        self.assertEqual(done.returncode, 1)
        self.assertIn("no such file", done.stderr)
        self.assertNotIn("arguments=", done.stdout)


if __name__ == "__main__":
    unittest.main()
