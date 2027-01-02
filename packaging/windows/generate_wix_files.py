"""Generate an ICE-clean per-user WiX v4/v5 HarvestedFiles.wxs from a staged EntityTrackerHUD directory (dist\\EntityTrackerHUD).

Every harvested directory gets a deterministic UUID component with an HKCU RegistryValue
KeyPath and RemoveFolder On="uninstall" so Windows Installer ICE38 / ICE64 / ICE91 checks
pass cleanly for per-user installations under %LOCALAPPDATA%\\Programs\\EntityTrackerHUD.
"""

from __future__ import annotations

import argparse
import hashlib
import uuid
import xml.etree.ElementTree as ET
from pathlib import Path

WIX_NS = "http://wixtoolset.org/schemas/v4/wxs"
GUID_NAMESPACE = uuid.UUID("72a94b76-48e0-4c9a-9495-21f4120c9b11")


def _safe_id(prefix: str, rel: str) -> str:
    digest = hashlib.sha1(rel.encode("utf-8")).hexdigest()[:16]
    return f"{prefix}_{digest}"


def _det_guid(rel: str) -> str:
    return str(uuid.uuid5(GUID_NAMESPACE, rel)).upper()


def generate_harvest_wxs(source_dir: Path, out_file: Path) -> int:
    source_dir = source_dir.resolve()
    if not source_dir.is_dir():
        raise FileNotFoundError(f"Source directory not found: {source_dir}")

    ET.register_namespace("", WIX_NS)
    wix = ET.Element(f"{{{WIX_NS}}}Wix")
    frag = ET.SubElement(wix, f"{{{WIX_NS}}}Fragment")
    dir_ref = ET.SubElement(frag, f"{{{WIX_NS}}}DirectoryRef", {"Id": "INSTALLFOLDER"})

    comp_ids: list[str] = []
    file_count = 0

    def _walk(cur_dir: Path, parent_xml: ET.Element, rel_prefix: str) -> None:
        nonlocal file_count
        entries = sorted(cur_dir.iterdir(), key=lambda p: (p.is_dir(), p.name.lower()))
        files = [p for p in entries if p.is_file()]
        subdirs = [p for p in entries if p.is_dir()]

        rel_key = rel_prefix or "."
        comp_id = _safe_id("cmp", rel_key)
        comp = ET.SubElement(
            parent_xml,
            f"{{{WIX_NS}}}Component",
            {"Id": comp_id, "Guid": _det_guid(f"component:{rel_key}")},
        )
        ET.SubElement(
            comp,
            f"{{{WIX_NS}}}RegistryValue",
            {
                "Root": "HKCU",
                "Key": r"Software\EntityTracker\HUD\Components",
                "Name": comp_id,
                "Type": "integer",
                "Value": "1",
                "KeyPath": "yes",
            },
        )
        if rel_prefix:
            ET.SubElement(
                comp,
                f"{{{WIX_NS}}}RemoveFolder",
                {"Id": _safe_id("rmd", rel_key), "On": "uninstall"},
            )
        for fp in files:
            rel_file = f"{rel_prefix}/{fp.name}" if rel_prefix else fp.name
            file_id = "MainExe" if rel_file.lower() == "entitytrackerhud.exe" else _safe_id("fil", rel_file)
            ET.SubElement(
                comp,
                f"{{{WIX_NS}}}File",
                {
                    "Id": file_id,
                    "Source": str(fp),
                    "KeyPath": "no",
                },
            )
            file_count += 1
        comp_ids.append(comp_id)

        for sd in subdirs:
            sub_rel = f"{rel_prefix}/{sd.name}" if rel_prefix else sd.name
            dir_el = ET.SubElement(
                parent_xml,
                f"{{{WIX_NS}}}Directory",
                {"Id": _safe_id("dir", sub_rel), "Name": sd.name},
            )
            _walk(sd, dir_el, sub_rel)

    _walk(source_dir, dir_ref, "")

    frag_cg = ET.SubElement(wix, f"{{{WIX_NS}}}Fragment")
    cg = ET.SubElement(frag_cg, f"{{{WIX_NS}}}ComponentGroup", {"Id": "HarvestedAppFiles"})
    for cid in comp_ids:
        ET.SubElement(cg, f"{{{WIX_NS}}}ComponentRef", {"Id": cid})

    tree = ET.ElementTree(wix)
    ET.indent(tree, space="  ")
    out_file.parent.mkdir(parents=True, exist_ok=True)
    tree.write(out_file, encoding="utf-8", xml_declaration=True)
    return file_count


def main() -> int:
    parser = argparse.ArgumentParser(
        description=r"Harvest staged EntityTrackerHUD directory (dist\EntityTrackerHUD) into ICE-clean WiX XML"
    )
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    count = generate_harvest_wxs(args.source, args.out)
    print(f"Generated {args.out} ({count} files)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
