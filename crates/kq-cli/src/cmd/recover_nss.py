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
                    r"^int\s+(\w+)\s*(?:=[^;]+)?;",
                    self.files.get("k_inc_" + inc, ""),
                    re.M,
                )
            )
        util_names = [k for k, v in GLOBAL.findall(self.files.get("k_inc_utility", ""))]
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


def ordered_globals(s, reference):
    """Try K1 generic layouts, including utility pulled in by another include."""
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s)):
        return
    directives = list(re.finditer(r'(?m)^#include\s+"([^"]+)"[^\n]*\n', s))
    existing = {m[1] for m in directives}
    if "k_inc_generic" in existing:
        return
    # The shipped generic initializers occupy 2396 bytes. With utility the
    # combined block occupies 3000. The first initialized int identifies order.
    for offset in (21, 23):
        if not reference.startswith(bytes.fromhex("02 03 04 03 00 00 00"), offset):
            continue
        first = reference[offset + 7]
        if first not in (0, 1):
            continue
        both = reference.startswith(b"\x2a\x00", offset + 3000)
        if not both and not (
            first == 1 and reference.startswith(b"\x2a\x00", offset + 2396)
        ):
            continue
        generic = '#include "k_inc_generic"\n'
        utility = '#include "k_inc_utility"\n'
        if directives and both and first == 0:
            end = directives[-1].end()
            yield s[:end] + generic + s[end:]
        elif directives or not both:
            yield generic + ("" if s.startswith("#include") else "\n") + s
        if both and "k_inc_utility" not in existing:
            prefix = generic + utility if first else utility + generic
            yield prefix + ("" if s.startswith("#include") else "\n") + s
        return


def generic_positions(s):
    """Initialized globals before an omitted include change the stack layout."""
    code = mask(s)
    if not re.search(r"\bGN_SetSpawnInCondition\s*\(", code) or re.search(
        r'(?m)^\s*#include\s+"k_inc_(?:generic|walkways)"', s
    ):
        return
    entry = HEADER.search(code)
    if not entry:
        return
    for decl in re.finditer(
        r"(?m)^object\s+\w+\s*=\s*GetObjectByTag\([^;]+\);", code[: entry.start()]
    ):
        yield s[: decl.end()] + '\n\n#include "k_inc_generic"' + s[decl.end() :]


def mixed_combat(s, library):
    """Follow calls until a library boundary, retaining local scene helpers."""
    if not s.startswith("// Could not recompile") or "#include" in s:
        return
    code = mask(s)
    fs = {f: (sig, body, pos) for f, sig, body, pos in functions(code)}
    if "main" not in fs:
        return
    pending = ["main"]
    local, names, includes = {}, {}, set()
    while pending:
        f = pending.pop()
        if f in local or f in names:
            continue
        if f not in fs:
            return
        sig, body, pos = fs[f]
        start = code.index("{", pos)
        raw = s[pos : start + len(body) + 2].strip()
        if f != "main":
            # The decompiler mistypes the recursive AI argument as an int.
            if (
                "START DETERMINE COMBAT ROUND" in raw
                and "GetIsObjectValid(intParam1)" in body
            ):
                sig = ("void", ("object",))
            hits = library.index[signature(sig, body, fs)]
            if len(hits) > 1:
                literals = set(re.findall(r'"[^"\n]+"', raw))
                hits = [
                    (inc, name)
                    for inc, name in hits
                    if literals and all(t in library.raw[inc][name] for t in literals)
                ]
            if len(hits) == 1:
                inc, names[f] = hits[0]
                includes.add(inc)
                continue
        local[f] = (pos, raw)
        pending.extend(c for c in CALL.findall(body) if re.fullmatch(r"sub\d+", c))

    if includes == {"k_inc_generic", "k_inc_glob_party"}:
        roots = ["k_inc_generic", "k_inc_utility", "k_inc_glob_party"]
    elif includes == {"k_inc_fakecombat", "k_inc_utility"}:
        roots = ["k_inc_utility", "k_inc_fakecombat"]
        names["intGLOB_1"] = "SW_PLOT_BOOLEAN_01"
    else:
        return
    out = "\n\n".join(raw for _, raw in sorted(local.values()))
    out = replace(out, names)
    if "GetNPCTag" in out and 'GetObjectByTag("Handmaiden",' in out:
        for f, (_, raw) in local.items():
            if f != "main" and "GN_DetermineCombatRound(" in replace(raw, names):
                names.update({f: "StartHandmaidenFight", "objectParam1": "oOpponent"})
        npc = re.search(r"GetNPCTag\((int\d+)\)", mask(out))
        if npc:
            names[npc[1]] = "nNPC"
        fighter = re.search(r'object (object\d+) = GetObjectByTag\("Handmaiden",', out)
        if fighter:
            names[fighter[1]] = "oFighter"
        unused = [
            v
            for v in re.findall(r"object (object\d+);", mask(out))
            if len(re.findall(r"\b" + v + r"\b", mask(out))) == 1
        ]
        if len(unused) == 1:
            names[unused[0]] = "oUnused"
    if "unknown unknown1 = EventUserDefined(" in mask(out):
        out = out.replace(
            "unknown unknown1 = EventUserDefined(", "event eEvent = EventUserDefined("
        )
        names["unknown1"] = "eEvent"
        if "MusicRoom" in out and "SoundObjectStop(" in out:
            for f, (_, raw) in local.items():
                if f != "main" and "EventUserDefined(1011)" in raw:
                    names[f] = "ResumePerformance"
                if f != "main" and "ActionPlayAnimation(19," in raw:
                    names[f] = "StopPerformance"
            names["objectParam1"] = "oPerformer"
            out = out.replace(
                "ActionPlayAnimation(19,",
                "ActionPlayAnimation(ANIMATION_LOOPING_READY,",
            )
    out = replace(out, names)
    if re.search(r"\b\w+GLOB_\d+\b", mask(out)):
        return
    return "".join('#include "' + inc + '"\n' for inc in roots) + "\n" + out + "\n"


def match_call_graph(source, target, root, symbol):
    """Unify ordered calls, including back edges, with a one-to-one binding."""
    pending = [(root, symbol)]
    forward, reverse = {}, {}
    while pending:
        f, g = pending.pop()
        if f in forward:
            if forward[f] != g:
                return
            continue
        if g in reverse or f not in source or g not in target:
            return
        forward[f], reverse[g] = g, f
        left = [x for x in CALL.findall(source[f]) if x in source]
        right = [x for x in CALL.findall(target[g]) if x in target]
        if len(left) != len(right):
            return
        pending.extend(zip(left, right))
    return forward


def combat_variants(s, library):
    """Match the reachable combat functions and keep unrelated local definitions."""
    if "#include" in s or "START DETERMINE COMBAT ROUND" not in s:
        return
    code = mask(s)
    raw, bodies = {}, {}
    for f, sig, body, pos in functions(code):
        start = code.index("{", pos)
        raw[f] = s[pos : start + len(body) + 2].strip()
        bodies[f] = body
    roots = [f for f in raw if "START DETERMINE COMBAT ROUND" in raw[f]]
    if len(roots) != 1 or "main" not in raw:
        return
    entry = roots[0]
    generic, utility = library.layouts
    first = re.search(r"int intGLOB_1 = ([01]);", code)
    if not first or len(generic) != 128:
        return
    util_first = first[1] == "0"
    layout = utility + generic if util_first else generic + utility
    common = [
        "k_inc_generic",
        "k_inc_gensupport",
        "k_inc_walkways",
        "k_inc_drop",
        "k_inc_debug",
    ]
    for inc in ["k_inc_generic", "k_inc_ai_old", "k_inc_ai_alt"]:
        if inc not in library.defs:
            continue
        files = common if inc == "k_inc_generic" else common + ["k_inc_ai_base", inc]
        target = {
            f: body
            for name in files
            for f, _, body, _ in library.defs.get(name, [])
            if f not in ("if", "while", "switch", "for", "return")
        }
        symbol = (
            "GN_DetermineCombatRound"
            if inc == "k_inc_generic"
            else "GN_OldDetermineCombatRound"
        )
        names = match_call_graph(bodies, target, entry, symbol)
        if not names:
            continue
        keep = [f for f in raw if f not in names]
        names.update({"intGLOB_" + str(i): n for i, n in enumerate(layout, 1) if n})
        out = "\n\n".join(replace(raw[f], names) for f in keep)
        if re.search(r"\b\w+GLOB_\d+\b", mask(out)):
            continue
        includes = [inc]
        if "intGLOB_155" in code:
            includes.insert(0 if util_first else 1, "k_inc_utility")
        prefix = "".join('#include "' + name + '"\n' for name in includes) + "\n"
        # Extra helpers can also come from the includes already in scope.
        aliases = {}
        covered = set(files + includes)
        for f, sig, body, _ in functions(mask(out)):
            if f == "main":
                continue
            hits = [
                (i, h)
                for i, h in library.index[
                    signature(sig, body, library.names | set(keep))
                ]
                if i in covered
            ]
            if (
                "k_inc_grenade" in library.defs
                and "GetHasFeat(56," in body
                and "GetHasFeat(57," in body
                and sig == ("int", ("object",))
            ):
                aliases[f] = "GR_GetGrenadeDC"
                if '"k_inc_grenade"' not in prefix:
                    prefix = prefix.rstrip() + '\n#include "k_inc_grenade"\n\n'
            elif len(hits) == 1 and body.strip():
                aliases[f] = hits[0][1]
            elif not body.strip() and f + "(AMBIENT_PRESENCE_" in out:
                aliases[f] = "GN_SetDayNightPresence"
            elif (
                "WALKWAYS_SERIES_NUMBER" in body
                and "SetLocalNumber" in body
                and len(CALL.findall(body)) == 1
            ):
                aliases[f] = "GN_SetWalkWayPointsSeries"
            elif "SW_CONSTANT_DARK_HIT_MEDIUM" in body:
                aliases[f] = "UT_DarkMed"
            elif "SW_CONSTANT_DARK_HIT_LOW" in body:
                aliases[f] = "UT_DarkLow"
        if aliases:
            restored = "\n\n".join(
                replace(raw[f], {**names, **aliases}) for f in keep if f not in aliases
            )
            yield prefix + rename_locals(restored) + "\n"
        yield prefix + rename_locals(out) + "\n"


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
    for ordered in ordered_globals(s, reference):
        ordered = rename_locals(ordered)
        yield ordered.replace("\n", "\r\n").encode("latin1")
    for positioned in generic_positions(s):
        yield positioned.replace("\n", "\r\n").encode("latin1")
    library = Library(folder)
    mixed = mixed_combat(s, library)
    if mixed:
        yield encode_source(mixed)
    for variant in combat_variants(s, library):
        yield encode_source(variant)
    out = library.candidate(repaired or s, path)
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
