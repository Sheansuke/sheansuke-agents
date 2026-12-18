import importlib.util
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("manifest", Path(__file__).with_name("create-update-manifest.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ManifestTests(unittest.TestCase):
    def test_requires_all_signed_bundles(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            version = module.json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]
            tag = "v" + version
            for name in ["App_x64-setup.exe", "App.app.tar.gz", "App.AppImage"]:
                (root / name).write_bytes(b"test")
                (root / (name + ".sig")).write_text("signature", encoding="utf-8")
            result = module.manifest(root, tag, "owner/repo", "notes")
            self.assertEqual(len(result["platforms"]), 3)
            self.assertEqual(result["version"], version)
            (root / "App.AppImage.sig").unlink()
            with self.assertRaises(FileNotFoundError):
                module.manifest(root, tag, "owner/repo", "notes")

    def test_rejects_names_github_would_rewrite(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            version = module.json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"]
            (root / "Sheansuke Agents_x64-setup.exe").write_bytes(b"test")
            with self.assertRaisesRegex(ValueError, "Unsafe release asset name"):
                module.manifest(root, "v" + version, "owner/repo", "notes")

    def test_rejects_wrong_tag(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(ValueError):
                module.manifest(Path(directory), "v0.0.0", "owner/repo", "")


if __name__ == "__main__":
    unittest.main()
