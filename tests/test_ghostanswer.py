import pathlib
import subprocess
import tempfile
import unittest

LAUNCHER = pathlib.Path(__file__).resolve().parents[1] / "ghostanswer"


class Launcher(unittest.TestCase):
    def test_passes_arguments_and_exit_code_to_the_adjacent_bea(self):
        with tempfile.TemporaryDirectory() as folder:
            copy = pathlib.Path(folder) / "ghostanswer"
            copy.write_bytes(LAUNCHER.read_bytes())
            copy.chmod(0o755)
            (copy.parent / "bea").write_text("import sys\nprint(sys.argv[1:])\nsys.exit(7)\n")
            result = subprocess.run([copy, "sending", "on", "a b"], capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout.strip()), (7, "['sending', 'on', 'a b']"))

    def test_is_executable_and_shows_the_real_help(self):
        result = subprocess.run([LAUNCHER, "--help"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0)
        self.assertIn("./ghostanswer install", result.stdout)
        old = subprocess.run([LAUNCHER.with_name("bea"), "--help"], capture_output=True, text=True)
        self.assertEqual((old.returncode, old.stdout), (0, result.stdout))


if __name__ == "__main__":
    unittest.main()
