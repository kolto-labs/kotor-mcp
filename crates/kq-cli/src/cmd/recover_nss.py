"""Recover KotOR include candidates. Never accept without an independent NCS comparison."""

import re
from pathlib import Path
from collections import defaultdict


if "LEX" not in globals():
    from nss_tokens import LEX, mask, functions, HEADER, CALL, GLOBAL


def signature(sig, body, helpers):
    return sig, tuple(
        "LOCAL" if c in helpers else c
        for c in CALL.findall(body)
        if c not in ("if", "while", "for", "switch", "return")
    )


def replace(s, names):
    return LEX.sub(lambda m: names.get(m[0], m[0]), s)


class Library:
    def __init__(self, folder):
        self.files = {
            p.stem: mask(p.read_text("latin1"))
            for p in sorted(folder.glob("k_inc_*.nss"))
        }
        self.defs = {n: list(functions(s)) for n, s in self.files.items()}
        self.names = {f for fs in self.defs.values() for f, *_ in fs}
        self.raw = {}
        for inc, fs in self.defs.items():
            text = (folder / (inc + ".nss")).read_text("latin1")
            self.raw[inc] = {
                f: text[start : start + len(body) + text[start:].index("{") + 1]
                for f, _, body, start in fs
            }
        self.index = defaultdict(list)
        for inc, fs in self.defs.items():
            for f, sig, body, _ in fs:
                self.index[signature(sig, body, self.names)].append((inc, f))

        generic_names = []
        for inc in ("gensupport", "walkways", "drop", "generic"):
            if inc == "generic":
                generic_names.extend([None] * 9)  # flattened combat struct
            generic_names.extend(
                re.findall(
                    r"^int\s+(\w+)\s*(?:=[^;]+)?;", self.files["k_inc_" + inc], re.M
                )
            )
        util_names = [k for k, v in GLOBAL.findall(self.files["k_inc_utility"])]
        # The utility include also contains local declarations in function bodies.
        self.layouts = generic_names, util_names[:27]
        self.events = GLOBAL.findall(self.files.get("k_inc_switch", ""))

    def candidate(self, s, path):
        if not re.search(r"\b(?:sub\d+|intGLOB_\d+)\b", s):
            return
        code = mask(s)
        fs = {f: (sig, body, start) for f, sig, body, start in functions(code)}
        entry = fs.get("main") or fs.get("StartingConditional")
        if (
            not entry
            or "#include" in code
            or any(i > entry[2] for _, _, i in fs.values())
        ):
            return
        globals = GLOBAL.findall(code[: entry[2]])
        n = len(re.findall(r"\bint\s+intGLOB_\d+\b", code[: entry[2]]))
        if n and not globals:
            return
        utility = ["k_inc_utility"]
        generic = ["k_inc_generic"]
        roots = (
            {
                0: [],
                27: utility,
                43: ["k_inc_treas_k2"],
                128: generic,
                155: utility + generic if globals[0][1] == "0" else generic + utility,
                171: generic + ["k_inc_debug", "k_inc_treas_k2"],
                117: generic,
                144: utility + generic if globals[0][1] == "0" else generic + utility,
                151: ["k_inc_tat"],
                158: ["k_inc_man"],
            }.get(n)
            if n
            else []
        )
        events = (
            n
            and len(self.events) == n
            and [v for _, v in self.events] == [v for _, v in globals]
        )
        if events:
            roots = ["k_inc_switch"]
        if roots is None or any(root not in self.files for root in roots):
            return
        mapping = {}
        if n:
            generic_names, util_names = self.layouts
            names = (
                util_names + generic_names
                if globals[0][1] == "0"
                else generic_names + util_names
            )
            if events:
                names = [k for k, _ in self.events]
            if n in (151, 158):
                names += [k for k, v in GLOBAL.findall(self.files[roots[0]])]
            for i, name in enumerate(names[:n], 1):
                if name:
                    mapping["intGLOB_" + str(i)] = name
        used = set()
        for f in CALL.findall(entry[1]):
            if not re.fullmatch("sub[0-9]+", f):
                continue
            if f not in fs:
                return
            sig, body, _ = fs[f]
            hits = self.index[signature(sig, body, fs)]
            if len(hits) > 1:
                original = s[fs[f][2] :].split("}", 1)[0]
                literals = re.findall(r'"[^"\n]+"', original)
                if literals:
                    hits = [
                        (i, h)
                        for i, h in hits
                        if all(t.lower() in self.raw[i][h].lower() for t in literals)
                    ]
            if len(hits) > 1:
                hits = [
                    (i, h)
                    for i, h in hits
                    if i in roots
                    or i == "k_inc_utility"
                    and n in (27, 144, 151, 158)
                    or i[6:] in Path(path).parent.name.lower().split("_")
                ]
            if len(hits) != 1:
                return
            inc, name = hits[0]
            mapping[f] = name
            used.add(inc)
        covered = set(roots)
        if n in (144, 151, 158):
            covered.update(utility + generic)
        if "k_inc_treas_k2" in covered:
            covered.update(["k_inc_q_crystal", "k_inc_utility", "k_inc_treasure"])
        if "k_inc_generic" in covered:
            covered.update(["k_inc_gensupport", "k_inc_walkways", "k_inc_drop"])
        roots = roots + sorted(used - covered)
        if "k_inc_utility" in roots and any(
            i in roots for i in ("k_inc_tar", "k_inc_lev", "k_inc_kas", "k_inc_unk")
        ):
            roots.remove("k_inc_utility")
        if not roots:
            return
        out = replace(s[entry[2] :].strip(), mapping)
        if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
            return
        if (
            events
            and "GetUserDefinedEventNumber" in out
            and len(re.findall(r"\bswitch\s*\(", mask(out))) == 1
        ):
            constants = {v: k for k, v in self.events}
            out = re.sub(
                r"(?m)^(\s*case\s+)(\d+)(\s*:)",
                lambda m: m[1] + constants.get(m[2], m[2]) + m[3],
                out,
            )
        out = rename_locals(out)
        return "".join('#include "' + i + '"\n' for i in roots) + "\n" + out + "\n"


# Common spellings in K1's shipped scripts.bif source, grouped by initializer.
NAMES = {
    "GetLocation": "lLocation",
    "GetPartyMemberByIndex": "oPartyMember",
    "GetItemPossessedBy": "oItem",
    "GetModuleItemAcquired": "oItem",
    "GetCurrentHitPoints": "nCurrentHP",
    "GetMaxHitPoints": "nMaxHP",
    "GetCurrentForcePoints": "nCurrentFP",
    "GetMaxForcePoints": "nMaxFP",
    "EffectVisualEffect": "eVisual",
    "EffectHeal": "eHeal",
    "EffectHealForcePoints": "eHealFP",
    "GetLastOpenedBy": "oOpener",
    "GetLastUsedBy": "oUser",
    "UT_GetTalkedToBooleanFlag": "bTalkedTo",
    "GetUserDefinedEventNumber": "nUser",
    "UT_DeterminesItemCost": "nAmount",
    "GetFirstPC": "oPC",
    "GetPCSpeaker": "oPC",
    "GetEnteringObject": "oEnter",
    "GetAttackTarget": "oTarget",
    "GetLastHostileActor": "oAttacker",
    "GetHitDice": "nLevel",
    "GetTag": "sTag",
    "GetGender": "iGender",
    "Random": "nRandom",
    "EffectDamage": "eDamage",
    "GetFirstItemInInventory": "oItem",
}


def rename_locals(s):
    code = mask(s)
    names = {}
    taken = set(re.findall(r"\b\w+\b", code))
    for t, old, call in re.findall(
        r"\b(object|int|string|effect|location)\s+(\w+)\s*=\s*(\w+)\s*\(", code
    ):
        new = NAMES.get(call)
        if (
            new
            and new not in taken
            and re.fullmatch(t + r"\d+", old)
            and len(re.findall(r"\b" + t + r"\s+" + old + r"\b", code)) == 1
        ):
            names[old] = new
            taken.add(new)
    return replace(s, names)


def scope_case_vectors(s):
    """Try one flat switch case where a decompiler lost a vector's scope."""
    if not s.startswith("// Byte code does not match") or "switch" not in s:
        return None
    code = mask(s)
    cases = re.finditer(
        r"(?m)^(\t*)case\s+\d+:\n((?:(?!\s*(?:case\b|default:|break;))[^{}\n]*\n)+?)\1\tbreak;",
        code,
    )
    found = []
    for case in cases:
        body = case[2]
        vector = re.search(r"\bvector (struct\d+) = GetPositionFromLocation\(", body)
        if not vector or not re.search(r"SetFacingPoint\(" + vector[1] + r"\)", body):
            continue
        indent = case[1] + "\t"
        lines = s[case.start(2) : case.end(2)].splitlines()
        block = (
            indent
            + "{\n"
            + "".join("\t" + line + "\n" for line in lines)
            + indent
            + "}\n"
        )
        if "vFacingPoint" not in code:
            block = replace(block, {vector[1]: "vFacingPoint"})
        found.append(
            (s[: case.start(2)] + block + s[case.end(2) :])
            .split("\n", 1)[1]
            .lstrip("\n")
        )
    return found[0] if len(found) == 1 else None


def repair_treasure(s):
    # Both shipped treasure includes assign the index before comparing it.
    if not s.startswith("// Byte code does not match"):
        return None
    fixed = re.sub(r'(\w+ = FindSubString\(\w+, "\["\)) >= 0', r"(\1) >= 0", s)
    if fixed != s:
        return fixed.split("\n", 1)[1].lstrip("\n")


def encode_source(out):
    out = re.sub(r"(?m)^ +(?=\t)", "", out)
    return "".join(line.rstrip() + "\r\n" for line in out.splitlines()).encode("latin1")


def utility_prefix(reference):
    """Recognize all 27 K1 utility initializers up to SAVEBP."""
    code = bytearray()
    for value in [*range(20), 1100, -6, -5, -4, -2, -1, 0]:
        # RSADDI, CONSTI, optional NEGI, CPDOWNSP and MOVSP.
        code.extend(b"\x02\x03\x04\x03" + abs(value).to_bytes(4, "big"))
        if value < 0:
            code.extend(b"\x19\x03")
        code.extend(bytes.fromhex("01 01 ff ff ff f8 00 04 1b 00 ff ff ff fc"))
    code.extend(b"\x2a\x00")
    return any(reference.startswith(code, offset) for offset in (21, 23))


def proposals(path, folder, reference):
    s = path.read_text("latin1")
    if "\x00" in s:
        raise ValueError("NSS input contains NUL")
    if (
        not re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s))
        and set(re.findall(r'(?m)^\s*#include\s+"([^"]+)"', s)) <= {"k_inc_debug"}
        and utility_prefix(reference)
    ):
        yield ('#include "k_inc_utility"\r\n\r\n' + s.replace("\n", "\r\n")).encode(
            "latin1"
        )
    repaired = scope_case_vectors(s) or repair_treasure(s)
    out = Library(folder).candidate(repaired or s, path)
    if (
        not out
        and not re.search(r"\bsub\d+\b", s)
        and len(list(HEADER.finditer(mask(s)))) == 1
    ):
        out = rename_locals(s)
    if out and len(list(HEADER.finditer(mask(out)))) == 1:
        out = rename_locals(out)
    if out and out != s:
        yield encode_source(out)
    if repaired and repaired != out:
        if len(list(HEADER.finditer(mask(repaired)))) == 1:
            repaired = rename_locals(repaired)
        yield encode_source(repaired)


if __name__ == "__main__":
    import sys

    sys.stdout.buffer.write(
        b"\0".join(
            proposals(
                Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]).read_bytes()
            )
        )
    )
