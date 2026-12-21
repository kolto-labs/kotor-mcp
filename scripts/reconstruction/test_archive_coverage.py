"""Check archive-led coverage with a portable reference bundle."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from archive_coverage import reconcile
from artifacts import References, sha


def entry(resref, data, archive="modules/end_m01aa_s.rim", offset=16):
    return {"name": f"{resref}.ncs", "resref": resref, "file": archive, "source": "module-rim",
            "module": "end_m01aa", "type": "ncs", "offset": offset, "size": len(data),
            "sha256": sha(data)}


class ArchiveCoverageTest(unittest.TestCase):
    def test_reconcile_requires_archive_identity_and_digest(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "scripts.zip"
            manifest = {"format": 1, "game": "K1", "resources": [
                entry("paired", b"match"),
                entry("paired", b"new", archive="modules/end_m01aa.rim"),
                entry("stale", b"new"),
                entry("duplicate", b"match"),
                entry("duplicate", b"match", offset=80),
                entry("same_payload", b"match"),
                dict(entry("unpaired", b"new"), source="override"),
            ]}
            with ZipFile(bundle, "w") as archive:
                archive.writestr("manifest.json", json.dumps(manifest))
                for data in (b"match", b"new"):
                    archive.writestr(sha(data), data)
            table = root / "references.tsv"
            chapter = "K1/Modules/M01AA_Endar_Spire_Command_Module_end_m01aa"
            table.write_text(
                "source\tcontainer\tsha256\n"
                + "".join(f"{chapter}/{name}.nss\tend_m01aa_s.rim\t{sha(b'match')}\n"
                          for name in ("paired", "stale", "absent", "duplicate")),
                encoding="utf-8",
            )
            refs = References({"bundle": bundle}, None)
            with refs.archive:
                report = reconcile(refs, table, "K1")
                with self.assertRaisesRegex(ValueError, "Bundle game"):
                    reconcile(refs, table, "TSL/Vanilla")
            self.assertEqual(report["summary"], {
                "ambiguous_archive_resource": 1, "covered": 1, "missing_archive_resource": 1,
                "stale_hash": 1, "unpaired": 2,
            })
            self.assertEqual(report["unresolved_claims"][0]["claim"]["source"],
                             f"{chapter}/absent.nss")
            unpaired = [row for row in report["resources"] if row["status"] == "unpaired"]
            self.assertEqual([row["resref"] for row in unpaired], ["paired", "same_payload"])
            self.assertEqual(unpaired[0]["same_bytes_as"], [])
            self.assertEqual(unpaired[1]["same_bytes_as"], [f"{chapter}/paired.nss"])


if __name__ == "__main__":
    unittest.main()
