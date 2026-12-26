import contextlib
import hashlib
from importlib.machinery import SourceFileLoader
import io
import pathlib
import tempfile
import types
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[1]
bea = types.ModuleType("bea")
bea.__file__ = str(ROOT / "bea")
exec(SourceFileLoader("bea", bea.__file__).get_code("bea"), bea.__dict__)


class Configuration(unittest.TestCase):
    def test_every_installation_has_its_own_keys_and_sends_nothing(self):
        a, b = bea.configuration("bea.example.test"), bea.configuration("other.example.test")
        keys = ("V12_OPERATOR_TOKEN", "COPILOT_MCP_TOKEN", "V12_BACKUP_KEY", "V18_VAULT_KEY")
        self.assertEqual(len({v[k] for v in (a, b) for k in keys}), 8)
        for key in ("V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT", "V12_AUTO_ANSWER", "V17_MEMORY_RETROSPECTIVE_PROVIDER"):
            self.assertEqual(a[key], "0")
        self.assertEqual(a["DASHBOARD_ORIGIN"], "https://bea.example.test")
        self.assertEqual(bea.configuration("localhost")["DASHBOARD_ORIGIN"], "https://localhost")

    def test_only_plain_hostnames(self):
        for domain in ("https://example.test", "x.test/path", "x.test\nTOKEN=x", "*.test", "x..test", "bare", ""):
            with self.assertRaises(ValueError):
                bea.configuration(domain)

    def test_code_is_stored_only_as_a_hash_that_expires(self):
        code, setting = bea.grant(100)
        self.assertRegex(code, r"^[A-Za-z0-9_-]{43}$")  # the shape the dashboard accepts
        self.assertEqual(setting, hashlib.sha256(code.encode()).hexdigest() + ":3700")


class Commands(unittest.TestCase):
    """Docker is replaced by a recorder; files are real, in a temporary folder."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)
        self.env = self.root / "deploy/selfhost/.env"
        self.env.parent.mkdir(parents=True)
        self.calls, self.failing = [], ()
        for name, value in (("ROOT", self.root), ("ENV", self.env), ("answers", lambda *a, **k: {"password_configured": False})):
            patch = mock.patch.dict(bea.__dict__, {name: value})
            patch.start()
            self.addCleanup(patch.stop)
        patch = mock.patch.object(bea.subprocess, "run", self.run_command)
        patch.start()
        self.addCleanup(patch.stop)

    def run_command(self, command, check=False, **_):
        self.calls.append(command)
        failed = any(word in command for word in self.failing)
        if failed and check:
            raise bea.subprocess.CalledProcessError(1, command)
        return types.SimpleNamespace(returncode=int(failed))

    def bea(self, *args):
        out = io.StringIO()
        with mock.patch("sys.argv", ["bea", *args]), contextlib.redirect_stdout(out):
            bea.main()
        return out.getvalue()

    def saved(self):
        return bea.read(self.env)

    def test_install_without_a_published_image_compiles_and_prints_a_working_link(self):
        out = self.bea("install", "--domain", "localhost")
        self.assertTrue(any("build" in c for c in self.calls))
        self.assertEqual(self.saved()["BEA_IMAGE"], "bea:local")
        code = out.split("#setup=")[1].split()[0]
        self.assertTrue(self.saved()[bea.SETUP].startswith(hashlib.sha256(code.encode()).hexdigest()))
        self.assertEqual(self.env.stat().st_mode & 0o777, 0o600)

    def test_install_uses_the_image_of_the_same_sources(self):
        (self.root / "SOURCE-REVISION").write_text("a" * 40 + "\n")
        self.bea("install", "--domain", "bea.example.test")
        self.assertEqual(self.saved()["BEA_IMAGE"], bea.REGISTRY + ":" + "a" * 40)
        self.assertFalse(any("build" in c for c in self.calls))

    def test_second_install_never_touches_the_first(self):
        self.bea("install", "--domain", "localhost")
        before = self.env.read_text()
        with self.assertRaises(SystemExit):
            self.bea("install", "--domain", "localhost")
        self.assertEqual(self.env.read_text(), before)

    def test_failed_build_resumes_with_the_same_keys(self):
        self.failing = ("build",)
        with self.assertRaises(SystemExit):
            self.bea("install", "--domain", "localhost")
        vault = self.saved()["V18_VAULT_KEY"]
        self.failing = ()
        self.assertIn("#setup=", self.bea("link"))
        self.assertEqual(self.saved()["V18_VAULT_KEY"], vault)

    def test_password_reset_and_sending_keep_everything_else(self):
        self.bea("install", "--domain", "localhost")
        before = self.saved()
        self.assertIn("#reset=", self.bea("reset-password"))
        self.bea("sending", "on")
        after = self.saved()
        self.assertEqual((after["V12_ENABLE_WRITES"], after["V12_ENABLE_AUTOPILOT"], after["V12_AUTO_ANSWER"]), ("1", "1", "0"))
        changed = {k for k in after if after[k] != before.get(k)}
        self.assertEqual(changed, {bea.RESET, "V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT"})
        self.bea("sending", "off")
        self.assertEqual(self.saved()["V12_ENABLE_WRITES"], "0")

    def test_update_adds_new_settings_and_keeps_the_saved_ones(self):
        self.bea("install", "--domain", "localhost")
        old = self.saved()
        redirect = old.pop("V12_GOOGLE_OAUTH_REDIRECT_URI")
        bea.write(dict(old, V12_ENABLE_WRITES="1"), self.env)
        self.bea("update")
        self.assertEqual(self.saved(), dict(old, V12_ENABLE_WRITES="1", V12_GOOGLE_OAUTH_REDIRECT_URI=redirect))

    def test_code_for_another_server_writes_nothing(self):
        out = self.bea("code", "reset")
        self.assertIn(bea.RESET + "=", out)
        self.assertFalse(self.env.exists())


if __name__ == "__main__":
    unittest.main()
