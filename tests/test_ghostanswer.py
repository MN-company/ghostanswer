import contextlib
import hashlib
from importlib.machinery import SourceFileLoader
import io
import pathlib
import subprocess
import tempfile
import types
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[1]
ghost = types.ModuleType("ghostanswer")
ghost.__file__ = str(ROOT / "ghostanswer")
exec(SourceFileLoader("ghostanswer", ghost.__file__).get_code("ghostanswer"), ghost.__dict__)


class Configuration(unittest.TestCase):
    def test_every_installation_has_its_own_keys_and_sends_nothing(self):
        a, b = ghost.configuration("ghost.example.test"), ghost.configuration("other.example.test")
        keys = ("V12_OPERATOR_TOKEN", "GHOSTANSWER_MCP_TOKEN", "V12_BACKUP_KEY", "V18_VAULT_KEY")
        self.assertEqual(len({v[k] for v in (a, b) for k in keys}), 8)
        for key in ("V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT", "V12_AUTO_ANSWER", "V17_MEMORY_RETROSPECTIVE_PROVIDER"):
            self.assertEqual(a[key], "0")
        self.assertEqual(a["DASHBOARD_ORIGIN"], "https://ghost.example.test")
        self.assertEqual(ghost.configuration("localhost")["DASHBOARD_ORIGIN"], "https://localhost")

    def test_only_plain_hostnames(self):
        for domain in ("https://example.test", "x.test/path", "x.test\nTOKEN=x", "*.test", "x..test", "bare", ""):
            with self.assertRaises(ValueError):
                ghost.configuration(domain)

    def test_code_is_stored_only_as_a_hash_that_expires(self):
        code, setting = ghost.grant(100)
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
            patch = mock.patch.dict(ghost.__dict__, {name: value})
            patch.start()
            self.addCleanup(patch.stop)
        patch = mock.patch.object(ghost.subprocess, "run", self.run_command)
        patch.start()
        self.addCleanup(patch.stop)

    def run_command(self, command, check=False, **_):
        self.calls.append(command)
        failed = any(word in command for word in self.failing)
        if failed and check:
            raise ghost.subprocess.CalledProcessError(1, command)
        return types.SimpleNamespace(returncode=int(failed))

    def ghost(self, *args):
        out = io.StringIO()
        with mock.patch("sys.argv", ["ghostanswer", *args]), contextlib.redirect_stdout(out):
            ghost.main()
        return out.getvalue()

    def saved(self):
        return ghost.read(self.env)

    def test_install_without_a_published_image_compiles_and_prints_a_working_link(self):
        out = self.ghost("install", "--domain", "localhost")
        self.assertTrue(any("build" in c for c in self.calls))
        self.assertEqual(self.saved()["GHOSTANSWER_IMAGE"], "ghostanswer:local")
        code = out.split("#setup=")[1].split()[0]
        self.assertTrue(self.saved()[ghost.SETUP].startswith(hashlib.sha256(code.encode()).hexdigest()))
        self.assertEqual(self.env.stat().st_mode & 0o777, 0o600)

    def test_install_uses_the_image_of_the_same_sources(self):
        (self.root / "SOURCE-REVISION").write_text("a" * 40 + "\n")
        self.ghost("install", "--domain", "ghost.example.test")
        self.assertEqual(self.saved()["GHOSTANSWER_IMAGE"], ghost.REGISTRY + ":" + "a" * 40)
        self.assertFalse(any("build" in c for c in self.calls))

    def test_second_install_never_touches_the_first(self):
        self.ghost("install", "--domain", "localhost")
        before = self.env.read_text()
        with self.assertRaises(SystemExit):
            self.ghost("install", "--domain", "localhost")
        self.assertEqual(self.env.read_text(), before)

    def test_failed_build_resumes_with_the_same_keys(self):
        self.failing = ("build",)
        with self.assertRaises(SystemExit):
            self.ghost("install", "--domain", "localhost")
        vault = self.saved()["V18_VAULT_KEY"]
        self.failing = ()
        self.assertIn("#setup=", self.ghost("link"))
        self.assertEqual(self.saved()["V18_VAULT_KEY"], vault)

    def test_password_reset_and_sending_keep_everything_else(self):
        self.ghost("install", "--domain", "localhost")
        before = self.saved()
        self.assertIn("#reset=", self.ghost("reset-password"))
        self.ghost("sending", "on")
        after = self.saved()
        self.assertEqual((after["V12_ENABLE_WRITES"], after["V12_ENABLE_AUTOPILOT"], after["V12_AUTO_ANSWER"]), ("1", "1", "0"))
        changed = {k for k in after if after[k] != before.get(k)}
        self.assertEqual(changed, {ghost.RESET, "V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT"})
        self.ghost("sending", "off")
        self.assertEqual(self.saved()["V12_ENABLE_WRITES"], "0")

    def test_update_adds_new_settings_and_keeps_the_saved_ones(self):
        self.ghost("install", "--domain", "localhost")
        old = self.saved()
        redirect = old.pop("V12_GOOGLE_OAUTH_REDIRECT_URI")
        ghost.write(dict(old, V12_ENABLE_WRITES="1"), self.env)
        self.ghost("update")
        self.assertEqual(self.saved(), dict(old, V12_ENABLE_WRITES="1", V12_GOOGLE_OAUTH_REDIRECT_URI=redirect))

    def test_code_for_another_server_writes_nothing(self):
        out = self.ghost("code", "reset")
        self.assertIn(ghost.RESET + "=", out)
        self.assertFalse(self.env.exists())

    def test_a_new_installation_has_only_new_names(self):
        self.ghost("install", "--domain", "localhost")
        self.ghost("reset-password")
        self.assertLessEqual(set(ghost.OLD), set(self.saved()))
        self.assertFalse(set(ghost.OLD.values()) & set(self.saved()))
        self.assertIn("token: GHOSTANSWER_MCP_TOKEN", self.ghost("status"))

    def old_installation(self):
        self.ghost("install", "--domain", "localhost")
        old = {ghost.OLD.get(name, name): value for name, value in self.saved().items()}
        ghost.write(dict(old, BEA_DOMAIN="ghost.example.test", BEA_IMAGE="bea:local"), self.env)
        return self.saved()

    def test_an_old_env_keeps_its_names_and_values(self):
        old = self.old_installation()
        old.pop("V12_GOOGLE_OAUTH_REDIRECT_URI")
        ghost.write(old, self.env)
        self.ghost("update")
        added = {"V12_GOOGLE_OAUTH_REDIRECT_URI": "https://ghost.example.test/oauth/google/callback"}
        # Above all no second MCP token: it would win and lock out every connected client.
        self.assertEqual(self.saved(), {**old, "BEA_IMAGE": "ghostanswer:local", **added})
        self.assertIn("https://ghost.example.test/#reset=", self.ghost("reset-password"))
        out = self.ghost("link")
        code = out.split("https://ghost.example.test/#setup=")[1].split()[0]
        self.assertTrue(self.saved()["WACOPILOT_OWNER_SETUP_SHA256"].startswith(hashlib.sha256(code.encode()).hexdigest()))
        self.assertIn("token: COPILOT_MCP_TOKEN", self.ghost("status"))
        self.assertFalse(set(ghost.OLD) & set(self.saved()))

    def test_a_new_name_added_by_hand_wins_and_an_empty_one_does_not(self):
        ghost.write(dict(self.old_installation(), GHOSTANSWER_DOMAIN="new.example.test", GHOSTANSWER_MCP_TOKEN=""), self.env)
        values = self.saved()
        self.assertEqual(ghost.domain_in(values), "new.example.test")
        self.assertEqual(ghost.name_in(values, "GHOSTANSWER_MCP_TOKEN"), "COPILOT_MCP_TOKEN")
        self.ghost("update")
        self.assertEqual(self.saved()["COPILOT_MCP_TOKEN"], values["COPILOT_MCP_TOKEN"])
        self.assertEqual(self.saved()["GHOSTANSWER_MCP_TOKEN"], "")


class OldName(unittest.TestCase):
    ALIAS = ROOT / "bea"

    def test_passes_arguments_and_exit_code_to_the_adjacent_command(self):
        with tempfile.TemporaryDirectory() as folder:
            copy = pathlib.Path(folder) / "bea"
            copy.write_bytes(self.ALIAS.read_bytes())
            copy.chmod(0o755)
            (copy.parent / "ghostanswer").write_text("import sys\nprint(sys.argv[1:])\nsys.exit(7)\n")
            result = subprocess.run([copy, "sending", "on", "a b"], capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout.strip()), (7, "['sending', 'on', 'a b']"))

    def test_both_are_executable_and_show_the_same_help(self):
        result, old = (subprocess.run([ROOT / name, "--help"], capture_output=True, text=True) for name in ("ghostanswer", "bea"))
        self.assertEqual((result.returncode, old.returncode, old.stdout), (0, 0, result.stdout))
        self.assertIn("./ghostanswer install", result.stdout)


class Compose(unittest.TestCase):
    def test_every_renamed_setting_falls_back_to_the_old_one(self):
        text = (ROOT / "deploy/selfhost/compose.yaml").read_text()
        for name in ("GHOSTANSWER_DOMAIN", "GHOSTANSWER_IMAGE"):
            self.assertIn("${" + name + ":-${" + ghost.OLD[name] + ":-", text)


if __name__ == "__main__":
    unittest.main()
