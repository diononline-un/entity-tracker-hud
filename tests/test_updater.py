from __future__ import annotations

import io
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from dbd_overlay.updater import (
    apply_extracted_update,
    is_newer_version,
    parse_sha256sums,
    parse_version,
    select_platform_asset,
    sha256_file,
    validate_release_url,
    _safe_extract_tar,
    _safe_extract_zip,
)


class UpdaterTests(unittest.TestCase):
    def test_semver_parsing_and_comparison(self):
        self.assertEqual(parse_version("v0.6.1"), (0, 6, 1))
        self.assertEqual(parse_version("1.2.0"), (1, 2, 0))
        self.assertTrue(is_newer_version("0.7.0", "0.6.1"))
        self.assertTrue(is_newer_version("v0.6.2", "0.6.1"))
        self.assertFalse(is_newer_version("0.6.1", "0.6.1"))
        self.assertFalse(is_newer_version("0.5.9", "0.6.1"))

    def test_select_platform_asset_picks_matching_archive_and_checksums(self):
        assets = [
            {
                "name": "entity-tracker-hud-linux-x86_64.tar.gz",
                "browser_download_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.7.0/entity-tracker-hud-linux-x86_64.tar.gz",
                "size": 1024,
            },
            {
                "name": "entity-tracker-hud-windows-x64.zip",
                "browser_download_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.7.0/entity-tracker-hud-windows-x64.zip",
                "size": 2048,
            },
            {
                "name": "EntityTrackerHUD-x64.msi",
                "browser_download_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.8.0/EntityTrackerHUD-x64.msi",
                "size": 4096,
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.8.0/SHA256SUMS.txt",
                "size": 256,
            },
        ]
        win_asset, win_sha = select_platform_asset(assets, platform="win32", frozen_win=False)
        self.assertIsNotNone(win_asset)
        assert win_asset is not None
        self.assertEqual(win_asset["name"], "entity-tracker-hud-windows-x64.zip")
        self.assertTrue(win_sha.endswith("SHA256SUMS.txt"))

        msi_asset, msi_sha = select_platform_asset(assets, platform="win32", frozen_win=True)
        self.assertIsNotNone(msi_asset)
        assert msi_asset is not None
        self.assertEqual(msi_asset["name"], "EntityTrackerHUD-x64.msi")
        self.assertTrue(msi_sha.endswith("SHA256SUMS.txt"))

        lin_asset, lin_sha = select_platform_asset(assets, platform="linux")
        self.assertIsNotNone(lin_asset)
        assert lin_asset is not None
        self.assertEqual(lin_asset["name"], "entity-tracker-hud-linux-x86_64.tar.gz")
        self.assertTrue(lin_sha.endswith("SHA256SUMS.txt"))

    def test_url_allowlist_blocks_http_and_foreign_hosts(self):
        self.assertTrue(
            validate_release_url("https://github.com/diononline-un/entity-tracker-hud/releases/latest").startswith("https://")
        )
        with self.assertRaises(ValueError):
            validate_release_url("http://github.com/diononline-un/entity-tracker-hud")
        with self.assertRaises(ValueError):
            validate_release_url("https://evil.example.com/hud.zip")

    def test_parse_sha256sums_and_sha256_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "entity-tracker-hud-linux-x86_64.tar.gz"
            p.write_bytes(b"hud-release-bytes")
            digest = sha256_file(p)
            parsed = parse_sha256sums(f"{digest}  dist/entity-tracker-hud-linux-x86_64.tar.gz\n")
            self.assertEqual(parsed["entity-tracker-hud-linux-x86_64.tar.gz"], digest)

    def test_apply_extracted_update_replaces_package_and_preserves_venv(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "install"
            (root / "dbd_overlay").mkdir(parents=True)
            (root / "dbd_overlay" / "__init__.py").write_text('__version__ = "0.6.1"\n', encoding="utf-8")
            (root / ".venv").mkdir()
            (root / ".venv" / "marker.txt").write_text("keep-me", encoding="utf-8")

            src = Path(tmp) / "release"
            (src / "dbd_overlay").mkdir(parents=True)
            (src / "dbd_overlay" / "__init__.py").write_text('__version__ = "0.7.0"\n', encoding="utf-8")
            (src / "scripts").mkdir()
            (src / "scripts" / "run-windows.bat").write_text("@echo off\n", encoding="utf-8")

            updated = apply_extracted_update(src, root)
            self.assertIn("dbd_overlay/", updated)
            self.assertIn('0.7.0', (root / "dbd_overlay" / "__init__.py").read_text(encoding="utf-8"))
            self.assertEqual((root / ".venv" / "marker.txt").read_text(encoding="utf-8"), "keep-me")
            self.assertTrue((root / "scripts" / "run-windows.bat").is_file())

    def test_safe_extract_blocks_path_traversal(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad_zip = Path(tmp) / "bad.zip"
            with zipfile.ZipFile(bad_zip, "w") as zf:
                zf.writestr("../escape.txt", "nope")
            with self.assertRaises(ValueError):
                _safe_extract_zip(bad_zip, Path(tmp) / "out_zip")

            bad_tar = Path(tmp) / "bad.tar.gz"
            with tarfile.open(bad_tar, "w:gz") as tf:
                ti = tarfile.TarInfo("../escape.txt")
                data = b"nope"
                ti.size = len(data)
                tf.addfile(ti, io.BytesIO(data))
            with self.assertRaises(ValueError):
                _safe_extract_tar(bad_tar, Path(tmp) / "out_tar")


if __name__ == "__main__":
    unittest.main()
