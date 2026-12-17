"""Synthetic end-to-end check using real kq, odynsscomp, BIF and RIM archives."""

import os
import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from artifacts import References
from export_scripts import export
from verify import Build, stage

ROOT = Path(__file__).resolve().parents[2]
KQ = Path(os.environ.get("KQ", ROOT / "target/debug/kq")).resolve()
COMPILER = Path(os.environ.get(
    "ODYNSSCOMP", ROOT.parent / "odynsscomp/target/release/odynsscomp"
)).resolve()


@unittest.skipUnless(KQ.is_file() and COMPILER.is_file(), "build kq and odynsscomp or set KQ and ODYNSSCOMP")
class ArchiveTest(unittest.TestCase):
    def test_duplicate_resrefs_in_distinct_scopes(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            install = root / "install"
            table = root / "nwscript.nss"
            table.write_bytes(b"void PrintString(string text);\n")
            base = b'void main() { PrintString("hello"); }\n'
            changed = base.replace(b"hello", b"hello!")
            scripts = root / "input/scripts"
            module = root / "module"

            for directory, data in ((scripts, base), (module, changed)):
                directory.mkdir(parents=True)
                script = directory / "sample.nss"
                script.write_bytes(data)
                subprocess.check_output([COMPILER, "-g", "1", "-n", table, script,
                                         "-o", script.with_suffix(".ncs")])
            (scripts / "nwscript.nss").write_bytes(table.read_bytes())
            subprocess.check_output([KQ, "key-pack", "--input", scripts.parent, "--output", install])
            modules = install / "Modules"
            modules.mkdir()
            subprocess.check_output([KQ, "pack", module, "-o", modules / "end_m01aa_s.rim"])
            # Even an active loose copy must not stand in for a stock archive.
            stage(install, {"Override/sample.ncs": b"shadow"})

            config = {"install": install, "table": table, "release": "test",
                      "platform": "stub", "provenance": "synthetic"}
            build = Build("K1", config, root / "build", COMPILER, KQ)
            bif = "K1/Data/scripts.bif/sample.nss"
            rim = "K1/Modules/M01AA_Endar_Spire_Command_Module_end_m01aa/sample.nss"
            stage(build.root / "sources", {bif: base, rim: base})
            for path, directory, matching, differing in (
                (bif, scripts, "baseline", "proposal"),
                (rim, module, "proposal", "baseline"),
            ):
                with self.subTest(path=path):
                    _, raw = build.refs.lookup(path, "ncs")
                    self.assertEqual(raw, (directory / "sample.ncs").read_bytes())
                    report = build.check(path, base, changed, True)
                    self.assertEqual(report[matching]["status"], "exact")
                    self.assertEqual(report[differing]["status"], "different")
                    diff = report[differing]["comparison"]
                    self.assertEqual(diff["first_difference"]["offset"], 12)
                    self.assertEqual(diff["right"]["code_location"]["field"], "string_length")
                    if path == rim:
                        self.assertEqual(report["reference_build"]["status"], "exact")

            bundle = root / "scripts.zip"
            export(install, bundle, KQ, "K1", "test", "stub")
            exported = Build("K1", {"bundle": bundle, "release": "test", "platform": "stub",
                                    "provenance": "synthetic"}, root / "verify", COMPILER, KQ)
            self.assertEqual(exported.table.read_bytes(), table.read_bytes())
            self.assertEqual(exported.check(rim, base, changed, True)["proposal"]["status"], "exact")
            self.assertEqual(exported.check(bif, base, changed, True)["baseline"]["status"], "exact")
            exported.refs.archive.close()

            # The two RIM names resolve to one module. Reject an ambiguous pair.
            subprocess.check_output([KQ, "pack", scripts, "-o", modules / "end_m01aa.rim"])
            info, raw = References(config, KQ).lookup(rim, "ncs")
            self.assertIsNone(raw)
            self.assertEqual(info["status"], "ambiguous")
            self.assertEqual(len(info["matches"]), 2)


if __name__ == "__main__":
    unittest.main()
