from __future__ import annotations

import io
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from unittest import mock

from dbd_overlay.updater import (
    UpdateInfo,
    apply_extracted_update,
    download_and_apply_update,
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

    def test_download_and_apply_fails_closed_on_missing_sha256(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "install"
            target.mkdir()
            no_sums = UpdateInfo(
                current_version="1.0.0",
                latest_version="2.2.2",
                update_available=True,
                release_url="",
                release_name="",
                release_notes="",
                asset_name="entity-tracker-hud-linux-x86_64.tar.gz",
                asset_url="https://github.com/diononline-un/entity-tracker-hud/releases/download/v2.2.2/entity-tracker-hud-linux-x86_64.tar.gz",
                asset_size=10,
                sha256_url="",
                published_at="",
            )
            ok, msg = download_and_apply_update(no_sums, target_root=target)
            self.assertFalse(ok)
            self.assertIn("SHA256SUMS.txt", msg)

            bad_name = UpdateInfo(**{**no_sums.__dict__, "asset_name": "../escape.tar.gz", "sha256_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v2.2.2/SHA256SUMS.txt"})
            ok_name, msg_name = download_and_apply_update(bad_name, target_root=target)
            self.assertFalse(ok_name)
            self.assertIn("Invalid update asset name", msg_name)

            # Asset present in release with SHA256SUMS.txt URL, but checksum entry missing
            with_sums_url = UpdateInfo(**{**no_sums.__dict__, "sha256_url": "https://github.com/diononline-un/entity-tracker-hud/releases/download/v2.2.2/SHA256SUMS.txt"})
            fake_resp = io.BytesIO(b"payload")
            fake_resp.geturl = lambda: with_sums_url.asset_url  # type: ignore[attr-defined]
            fake_resp.headers = {"Content-Length": "7"}  # type: ignore[attr-defined]
            with (
                mock.patch("urllib.request.urlopen", return_value=fake_resp),
                mock.patch("dbd_overlay.updater._http_get_bytes", return_value=b"0" * 64 + b"  other-file.tar.gz\n"),
            ):
                ok_missing, msg_missing = download_and_apply_update(with_sums_url, target_root=target)
            self.assertFalse(ok_missing)
            self.assertIn("does not contain a checksum", msg_missing)

    def test_safe_extract_rejects_oversized_archives_and_zip_symlinks(self):
        with tempfile.TemporaryDirectory() as tmp:
            big_zip = Path(tmp) / "big.zip"
            with zipfile.ZipFile(big_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                zf.writestr("big.bin", b"A" * 4096)
            with self.assertRaises(ValueError):
                _safe_extract_zip(big_zip, Path(tmp) / "out_zip", max_bytes=1024)

            sym_zip = Path(tmp) / "sym.zip"
            with zipfile.ZipFile(sym_zip, "w") as zf:
                zi = zipfile.ZipInfo("evil_link")
                zi.external_attr = 0o120777 << 16
                zf.writestr(zi, "/etc/passwd")
            with self.assertRaises(ValueError):
                _safe_extract_zip(sym_zip, Path(tmp) / "out_sym")

            big_tar = Path(tmp) / "big.tar.gz"
            with tarfile.open(big_tar, "w:gz") as tf:
                ti = tarfile.TarInfo("big.bin")
                data = b"A" * 4096
                ti.size = len(data)
                tf.addfile(ti, io.BytesIO(data))
            with self.assertRaises(ValueError):
                _safe_extract_tar(big_tar, Path(tmp) / "out_tar", max_bytes=1024)

    def test_msi_staging_uses_private_unpredictable_dir(self):
        with tempfile.TemporaryDirectory() as tmp:
            msi_bytes = b"fake-msi-payload"
            import hashlib

            digest = hashlib.sha256(msi_bytes).hexdigest()
            info = UpdateInfo(
                current_version="2.2.0",
                latest_version="2.2.1",
                update_available=True,
                release_url="",
                release_name="",
                release_notes="",
                asset_name="EntityTrackerHUD-x64.msi",
                asset_url="https://github.com/diononline-un/entity-tracker-hud/releases/download/v2.2.1/EntityTrackerHUD-x64.msi",
                asset_size=len(msi_bytes),
                sha256_url="https://github.com/diononline-un/entity-tracker-hud/releases/download/v2.2.1/SHA256SUMS.txt",
                published_at="",
            )
            fake_resp = io.BytesIO(msi_bytes)
            fake_resp.geturl = lambda: info.asset_url  # type: ignore[attr-defined]
            fake_resp.headers = {"Content-Length": str(len(msi_bytes))}  # type: ignore[attr-defined]
            fake_msi_dir = Path(tmp) / "et-hud-msi-priv"
            fake_msi_dir.mkdir(mode=0o700)
            real_mkdtemp = tempfile.mkdtemp

            def _mkdtemp_spy(*args, **kwargs):
                if kwargs.get("prefix") == "et-hud-msi-":
                    return str(fake_msi_dir)
                return real_mkdtemp(*args, **kwargs)

            with (
                mock.patch("urllib.request.urlopen", return_value=fake_resp),
                mock.patch(
                    "dbd_overlay.updater._http_get_bytes",
                    return_value=f"{digest}  EntityTrackerHUD-x64.msi\n".encode("utf-8"),
                ),
                mock.patch("dbd_overlay.updater.tempfile.mkdtemp", side_effect=_mkdtemp_spy) as mk,
                mock.patch("dbd_overlay.updater.subprocess.Popen"),
            ):
                ok, _ = download_and_apply_update(info)
            self.assertTrue(ok)
            self.assertIn(mock.call(prefix="et-hud-msi-"), mk.call_args_list)
            self.assertTrue((fake_msi_dir / "EntityTrackerHUD-2.2.1.msi").is_file())
            self.assertFalse((Path(tempfile.gettempdir()) / "EntityTrackerHUD-2.2.1.msi").exists())


if __name__ == "__main__":
    unittest.main()
