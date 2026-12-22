"""Recover KotOR include candidates. Never accept without an independent NCS comparison."""

import re
from hashlib import sha256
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


def area_plot_name(path, body, signature):
    """Resolve repeated flag slots using the owners documented in k_inc_tat."""
    area = path.parent.name.lower()
    if area.endswith(("tat_m17aa", "tat_m17af")):
        flag = re.search(r"\(OBJECT_SELF, intGLOB_([1-5])\b", body)
        if not flag:
            return
        stem = path.stem.lower().removeprefix("k_ptat_")
        owners = {
            ("askedsm_", "1"): "AskedIzizStarMap",
            ("gatemad_", "1"): "GateGuardMad",
            ("izizmad_", "2"): "IzizMad",
            ("jreward_", "3"): "IzizRewarded",
            ("mech_", "1"): "MechMad",
            ("mech_", "2"): "ForcedMechanic",
            ("mechmad_", "1"): "MechMad",
            ("notalk_", "3"): "ForcedNoTalk",
        }
        if area.endswith("tat_m17af"):
            pazaak = {
                "1": "PazzakLastGameLost",
                "2": "PazzakGame1Won",
                "3": "PazzakGame2Won",
                "4": "PazzakGame3Won",
                "5": "PazzakJustPlayed",
            }
            owners = {
                ("czercheck", "2"): "OfficeNamed",
                ("czername", "2"): "OfficeNamed",
                ("junixkorr", "3"): "JunixSaidKorriban",
                ("launch_", "5"): "PazzakJustPlayed",
                ("notalk1_", "3"): "GandrofForceNoTalk",
                ("officema2", "1"): "OfficeMad",
                ("quickloss", "5"): "PazzakJustPlayed",
                ("quickwon", "5"): "PazzakJustPlayed",
            }
            if stem in ("loss_pay", "win_pay"):
                owners = {(stem, slot): name for slot, name in pazaak.items()}
        owner = next(
            (
                name
                for (prefix, slot), name in owners.items()
                if stem.startswith(prefix) and slot == flag[1]
            ),
            None,
        )
        if owner:
            return ("Get" if signature[0] == "int" else "Set") + owner + "Local"
        return
    if path.parent.name.lower().endswith("tat_m17ad"):
        flag = re.search(r"\(OBJECT_SELF, intGLOB_([123])\b", body)
        if not flag:
            return
        stem = path.stem.lower().removeprefix("k_ptat_")
        owners = {
            ("grkname", "1"): "GurkeNamed",
            ("kom_mad", "2"): "KomadMad",
            ("koname", "1"): "KomadName",
            ("tan_mar", "2"): "QuestionTanisAboutWife",
            ("fazzkorri", "3"): "FazzaSaidKorriban",
            ("fazzswoop", "2"): "FazzaSaidSwoop",
            ("fazzpaz", "1"): "FazzaPazzakPlayed",
            ("fazzpaz", "3"): "ToldOfFazzaPazzak",
            ("game_", "2"): "FazzaLostLastGame",
            ("played_", "2"): "FazzaLostLastGame",
            ("paz_rese", "1"): "FazzaPazzakPlayed",
            ("paz_rese", "2"): "FazzaLostLastGame",
        }
        owner = next(
            (
                name
                for (prefix, slot), name in owners.items()
                if stem.startswith(prefix) and slot == flag[1]
            ),
            None,
        )
        if owner:
            return ("Get" if signature[0] == "int" else "Set") + owner + "Local"
        return
    if not path.parent.name.lower().endswith("tat_m17ae"):
        return
    flag = re.search(r"\((GetArea\(OBJECT_SELF\)|OBJECT_SELF), intGLOB_([123])\b", body)
    if not flag:
        return
    if flag[1].startswith("GetArea"):
        name = {"1": "CelisNicoInfo", "2": "BulliedNico", "3": "CelisDeal"}[flag[2]]
    else:
        owners = {
            ("nico", "1"): "NicoHappy",
            ("nico", "2"): "NicoTalkTimesSubstitute",
            ("motpaid", "2"): "MottaPaidThePlayer",
            ("garm", "1"): "GarmNamed",
            ("yuka", "1"): "YukarNamed",
            ("yuka", "2"): "YukarMad",
            ("zorii", "1"): "ZoriisNamed",
        }
        matches = [
            name
            for (owner, slot), name in owners.items()
            if slot == flag[2] and owner in path.stem.lower()
        ]
        if len(matches) != 1:
            return
        name = matches[0]
    return ("Get" if signature[0] == "int" else "Set") + name + "Local"


def kashyyyk_plot_owner(path, slot, body):
    """Resolve shared flag slots from shipped Kashyyyk header comments."""
    area = path.parent.name.lower()
    stem = path.stem.lower().removeprefix("k_pkas_")
    if area.endswith("kas_m24aa"):
        return {
            ("didthreat", "SW_PLOT_BOOLEAN_01"): "GetPoacherThreatenLocal",
            ("pthreaten", "SW_PLOT_BOOLEAN_01"): "SetPoacherThreatenLocal",
            ("noalarm", "SW_PLOT_BOOLEAN_01"): "SetPoacherAlarmLocal",
            ("emitting", "SW_PLOT_BOOLEAN_01"): "GetEmitterShutdown",
            ("emitbroke", "SW_PLOT_BOOLEAN_02"): "GetEmitterDamagedLocal",
            ("desert_y", "SW_PLOT_BOOLEAN_02"): "GetDesertLocal",
            ("gaveberry", "SW_PLOT_BOOLEAN_01"): "GetUllerBerriesLocal",
            ("keptberry", "SW_PLOT_BOOLEAN_01"): "GetUllerBerriesLocal",
            ("takeberry", "SW_PLOT_BOOLEAN_01"): "SetUllerBerriesLocal",
        }.get((stem, slot))
    if not area.endswith("kas_m22aa"):
        return
    owners = {
        ("aliepaz_", "SW_PLOT_BOOLEAN_01"): "KashyyykPazaakPlayedLocal",
        ("aliepaz_", "SW_PLOT_BOOLEAN_03"): "ToldOfKashyyykPazaakLocal",
        ("askslave", "SW_PLOT_BOOLEAN_03"): "PlayerAskedAboutSlavesLocal",
        ("eli_kolto", "SW_PLOT_BOOLEAN_02"): "EliSaidKoltoLocal",
        ("eli_korri", "SW_PLOT_BOOLEAN_03"): "EliSaidKorribanLocal",
        ("eli_swoop", "SW_PLOT_BOOLEAN_04"): "EliSaidSwoopLocal",
        ("endshop_y", "SW_PLOT_BOOLEAN_04"): "MattonLeaveShopLocal",
        ("fodo03", "SW_PLOT_BOOLEAN_01"): "KashyyykPazaakPlayedLocal",
        ("game_", "SW_PLOT_BOOLEAN_02"): "KashyyykLostLastGameLocal",
        ("mattowner", "SW_PLOT_BOOLEAN_02"): "MattonShopLocal",
        ("mattstore", "SW_PLOT_BOOLEAN_02"): "MattonShopLocal",
        ("mattpaid", "SW_PLOT_BOOLEAN_03"): "MattonGaveReward",
        ("paz_rese", "SW_PLOT_BOOLEAN_01"): "KashyyykPazaakPlayedLocal",
        ("paz_rese", "SW_PLOT_BOOLEAN_02"): "KashyyykLostLastGameLocal",
        ("played_", "SW_PLOT_BOOLEAN_02"): "KashyyykLostLastGameLocal",
        ("scaresci", "SW_PLOT_BOOLEAN_01"): "ScientistThreatenedLocal",
    }
    owner = next(
        (name for (prefix, flag), name in owners.items() if stem.startswith(prefix) and slot == flag),
        None,
    )
    if owner:
        return ("Get" if re.search(r"\breturn\s+\w+\(", body) else "Set") + owner


def taris_dance_caller(s, path, library):
    """Keep the scene choreography and restore its shipped utility dependency."""
    if not (
        path.parent.name.lower().endswith("tar_m03ae")
        and path.stem.startswith("k_ptar_dance")
        and '"TAR_DANCEGOOD"' in s
        and "k_inc_utility" in library.files
    ):
        return
    code = mask(s)
    if "#include" in code:
        return
    definitions = list(functions(code))
    if len(definitions) not in (2, 3):
        return
    dance, main = definitions[-2:]
    if (
        not re.fullmatch(r"sub\d+", dance[0])
        or dance[1] != ("void", ())
        or main[:2] != ("main", ("void", ()))
        or f"AssignCommand(GetFirstPC(), {dance[0]}())" not in main[2]
    ):
        return
    globals = GLOBAL.findall(code[:definitions[0][3]])
    if len(globals) != 27 or [value for _, value in globals] != [
        value for _, value in GLOBAL.findall(library.files["k_inc_utility"])[:27]
    ]:
        return
    names = {dance[0]: "PerformDanceStep", "object1": "oDancer"}
    if len(definitions) == 3:
        helper, sig, body, _ = definitions[0]
        if (
            not re.fullmatch(r"sub\d+", helper)
            or sig != ("int", ("int", "int", "object"))
            or ("k_inc_utility", "UT_AbilityCheck")
            not in library.index[signature(sig, body, set())]
        ):
            return
        names[helper] = "UT_AbilityCheck"
    body = replace(s[dance[3]:].lstrip(), names)
    body = re.sub(r"(UT_AbilityCheck\(\d+, )1(?=,)", r"\1ABILITY_DEXTERITY", body)
    return '#include "k_inc_utility"\n\n' + body


def star_forge_party_scene(s, path, library):
    """Restore shipped scene helpers and keep Star Forge-specific actions."""
    if not path.parent.name.lower().endswith("sta_m45ac") or "#include" in s:
        return
    stem = path.stem
    local_names = {
        "k_psta_door": {"sub3": "RemovePartyFromDeck"},
        "k_psta_mlkparty": {},
        "k_psta_saber": {"sub2": "HasLightsaberEquipped", "sub3": "EquipFallbackLightsaber"},
    }.get(stem)
    if local_names is None:
        return
    code = mask(s)
    names = dict(local_names)
    include_names = ["k_inc_utility"]
    kept = []
    for name, sig, body, pos in functions(code):
        end = code.index("{", pos) + len(body) + 2
        if name == "main" or name in local_names:
            out = s[pos:end].strip()
            if stem == "k_psta_saber":
                out = replace(
                    out,
                    {
                        "objectParam1": "oTarget",
                        "int1": "nShortSaber",
                        "int2": "nDoubleSaber",
                        "int3": "nLightsaber",
                        "oSta_bastila": "oBastila",
                    },
                )
                out = re.sub(
                    r"(GetItemInSlot\()([45])(?=,)",
                    lambda m: m[1] + ("INVENTORY_SLOT_RIGHTWEAPON" if m[2] == "4" else "INVENTORY_SLOT_LEFTWEAPON"),
                    out,
                )
                out = replace(out, {
                    "10": "BASE_ITEM_SHORT_LIGHTSABER",
                    "9": "BASE_ITEM_DOUBLE_BLADED_LIGHTSABER",
                    "8": "BASE_ITEM_LIGHTSABER",
                })
            kept.append(out)
        elif (
            re.findall(r"RemovePartyMember\((\d+)\);", body) == list("012345678")
            and len(CALL.findall(body)) == 9
        ):
            names[name] = "STA_RemoveActiveParty"
            include_names.append("k_inc_sta_party")
        else:
            hits = library.index[signature(sig, body, set())]
            shipped = next(
                (
                    (inc, f) for inc, f in hits
                    if f in ("UT_ActionPauseConversation", "Db_PostString")
                ),
                None,
            )
            if shipped is None:
                return
            inc, fn = shipped
            names[name] = fn
            if inc not in include_names:
                include_names.append(inc)
    if not names or not kept or any(inc not in library.files for inc in include_names):
        return
    out = replace("\n\n".join(kept), names)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
        return
    return "".join(f'#include "{inc}"\n' for inc in include_names) + "\n" + out + "\n"


def star_forge_local_scene(s, path, library):
    """Recover shipped dependencies while retaining each Deck 3 scene's actions."""
    if not path.parent.name.lower().endswith("sta_m45ac") or "#include" in s:
        return
    if not re.search(r"\bsub\d+\(", s):
        return
    code = mask(s)
    funcs = {f: s[pos:code.index("{", pos) + len(body) + 2].strip()
             for f, _, body, pos in functions(code)}
    if "main" not in funcs:
        return
    stem = path.stem
    if stem == "k_sta_bastexe" and all(
        token in s for token in ('"sta_temp_saber"', '"STUNT_50a"', "intGLOB_103")
    ):
        includes = ("k_inc_generic", "k_inc_utility")
        kept = ("sub4", "sub3", "main")
        names = {
            "sub1": "UT_ActionPauseConversation", "sub2": "GN_SetSpawnInCondition",
            "sub3": "RemoveTemporaryLightsaber", "sub4": "EndBastilaExecution",
            "intGLOB_103": "SW_FLAG_AI_OFF", "object1": "oTemporaryLightsaber",
            "int1": "nAttackAnimation", "float1": "fFadeDelay",
        }
    elif stem == "k_psta_startxxxx" and '"test_droid_spawn"' in s:
        includes = ("k_inc_utility",)
        kept = ("sub1", "main")
        names = {
            "sub1": "SpawnTestDroid", "locationParam1": "lSpawn",
            "location1": "lSpawn", "oTest_droid": "oTestDroid",
        }
    elif stem == "k_psta_bastcombt" and "ActionCastSpellAtObject(sub1()" in s:
        includes = ()
        kept = ("sub1", "main")
        names = {
            "sub1": "RollControlPower", "int1": "nRoll", "int3": "nPower",
            "oNPC": "oFirstPartyMember", "object5": "oSecondPartyMember", "object7": "oThirdPartyMember",
        }
    else:
        return
    if any(f not in funcs for f in kept) or any(inc not in library.files for inc in includes):
        return
    out = replace("\n\n".join(funcs[f] for f in kept), names)
    if stem == "k_psta_bastcombt":
        out = out.replace("nPower = 9;", "nPower = FORCE_POWER_CHOKE;")
        out = out.replace("nPower = 29;", "nPower = FORCE_POWER_HOLD;")
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
        return
    prefix = "".join(f'#include "{inc}"\n' for inc in includes)
    return (prefix + "\n" if prefix else "") + out + "\n"


def star_forge_encounter(s, path, library):
    """Restore the target selection routine shared by the encounter callers."""
    if (
        path.stem not in ("k_psta_ud_encoun", "k_psta_ud_encxxx")
        or not path.parent.name.lower().endswith(("sta_m45ab", "sta_m45ac"))
        or "#include" in s
        or "k_inc_sta_target" not in library.files
    ):
        return
    code = mask(s)
    fs = {name: (sig, body, pos) for name, sig, body, pos in functions(code)}
    if "main" not in fs or "sub1" not in fs:
        return
    sig, target, _ = fs["sub1"]
    if (
        sig != ("object", ("int",))
        or "GetSoloMode()" not in target
        or "GetPartyMemberByIndex(2)" not in target
        or "d100(1)" not in target
    ):
        return
    combat = "START DETERMINE COMBAT ROUND" in s
    names = {
        "sub1": "STA_GetEncounterTarget", "intGLOB_138": "HOSTILE_RETREAT",
        "int1": "nEvent", "object1": "oTarget",
    }
    if combat:
        names.update(sub2="GN_DetermineCombatRound", sub80="UT_ReturnToBase")
    else:
        names["sub2"] = "UT_ReturnToBase"
    out = replace(s[fs["main"][2]:].strip(), names)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
        return
    for ai in ("k_inc_generic", "k_inc_generic_v1") if combat else ("k_inc_generic",):
        if ai in library.files and "k_inc_utility" in library.files:
            yield (
                f'#include "{ai}"\n#include "k_inc_utility"\n'
                '#include "k_inc_sta_target"\n\n' + out + "\n"
            )


def nar_party_cleanup(s, path, folder):
    """Restore the shipped tag lookup while retaining each Nar Shaddaa scene."""
    if (
        "#include" in s
        or not path.parent.name.startswith(("301NAR_", "303NAR_", "304NAR_"))
        or '"visasmarr"' not in s
    ):
        return
    header = folder / "k_inc_glob_party.nss"
    if not header.is_file():
        return
    declarations = header.read_text("latin1")
    start = declarations.find("string GetNPCTag(")
    end = declarations.find("string GetPuppetTag(", start)
    if start < 0 or end < start:
        return
    expected = re.findall(r'return\s+"([^"]+)"', declarations[start:end])
    code = mask(s)
    bodies = {
        name: (sig, s[pos:code.index("{", pos)+len(body)+2].strip())
        for name, sig, body, pos in functions(code)
    }
    lookups = [
        name for name,(sig,body) in bodies.items()
        if sig == ("string", ("int",))
        and re.fullmatch(r"sub\d+",name)
        and re.findall(r'return\s+"([^"]+)"',body) == expected
    ]
    if len(expected) != 13 or len(lookups) != 1 or "main" not in bodies:
        return
    lookup = lookups[0]
    names = {lookup:"GetNPCTag"}
    raw = []
    for name, (_, body) in bodies.items():
        if name == lookup:
            continue
        if not re.fullmatch(r"sub\d+",name) and name != "main":
            return
        if name != "main":
            if 'SpawnAvailableNPC(' in body:
                names[name] = "SpawnPartyMemberAtWaypoint"
                body = replace(body, {"intParam1":"nNPC", "stringParam2":"sWaypoint", "string1":"sSpawnTag",
                                      "string2":"sMemberTag", "object1":"oWaypoint", "object3":"oMember"})
            elif 'ActionJumpToLocation(' in body and '"WP_move_"' in body:
                names[name] = "StagePartyMember"
                body = replace(body, {"intParam1":"nNPC", "string1":"sMemberTag", "string3":"sWaypoint", "object1":"oMember"})
            elif re.fullmatch(r'void sub\d+\(\)\s*\{\s*RemoveNPCFromPartyToBase\(0\);\s*\}',body):
                names[name] = "ReturnAttonToBase"
                body = body.replace("RemoveNPCFromPartyToBase(0)", "RemoveNPCFromPartyToBase(NPC_ATTON)")
            elif lookup+"(" in body and "DestroyObject(" in body:
                if "RemoveNPCFromPartyToBase(" in body:
                    names[name] = "ClearPartyMemberExceptAtton"
                elif "IsObjectPartyMember(" in body:
                    names[name] = "RemoveInactivePartyMember"
                else:
                    names[name] = "RemovePartyMemberObject"
                body = replace(body, {"intParam1":"nNPC", "string1":"sMemberTag", "object1":"oMember"})
            else:
                return
        elif re.search(r"int int1 = \d+;\s*while \(\(int1 < 12\)\)",body):
            body = replace(body, {"int1":"nNPC"})
        raw.append(body)
    out = replace("\n\n".join(raw),names)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b",mask(out)):
        return
    return '#include "k_inc_glob_party"\n\n' + out + "\n"


def scene_helpers(s, folder):
    """Keep scene-specific routines when extracting common party helpers."""
    if (
        not re.search(r"\bsub\d+\(", s)
        or "#include" in s
        or not ("EffectResurrection(100)" in s or "WP_ATTON_FUTZ1" in s)
    ):
        return
    code = mask(s)
    raw = {
        f: s[pos : code.index("{", pos) + len(body) + 2].strip()
        for f, _, body, pos in functions(code)
    }
    if "main" not in raw:
        return
    names = {}
    roots = []
    keep = []
    for f, text in raw.items():
        if f == "main":
            continue
        if "EffectResurrection(100)" in text and "GetPartyMemberByIndex(" in text:
            if "EffectHeal(" in text:
                names[f] = "RestoreParty"
                keep.append(replace(text, {"int1": "nIndex"}))
            else:
                names[f] = "RevivePartyMembers"
                roots.append("k_inc_revive")
        elif "SetSoloMode(0)" in text and "StartNewModule(" in text:
            names[f] = "LeaveModule"
            keep.append(
                replace(text, {"stringParam1": "sModule", "stringParam2": "sWaypoint"})
            )
        elif (
            "WP_ATTON_FUTZ1" in s and "CancelCombat(" in text and "wp_homebase" in text
        ):
            names[f] = "UT_ReturnToBase"
            names["intGLOB_149"] = "HOSTILE_RETREAT"
            roots.extend(["k_inc_generic", "k_inc_utility"])
        elif "WP_ATTON_FUTZ1" in s and "BarkString(" in text:
            names[f] = "PlayAttonBark"
            keep.append(replace(text, {"intParam1": "nBark"}))
        else:
            return
    if not names or not all((folder / (inc + ".nss")).is_file() for inc in roots):
        return
    main = rename_locals(raw["main"])
    if "TelosShuttle" in main:
        main = replace(main, {"int1": "bCanBoard"})
    if (
        s.startswith("// Byte code does not match")
        and "switch (GetUserDefinedEventNumber())" in main
    ):
        main = re.sub(r"(?m)^(\t+)return;(?=\n\t+\})", r"\1break;", main)
    keep.append(main)
    out = replace("\n\n".join(keep), names)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
        return
    return (
        "".join('#include "' + inc + '"\n' for inc in roots)
        + ("\n" if roots else "")
        + out
        + "\n"
    )


def ajunta_pall_sword(s, path, folder):
    """Restore the statue and dialogue helpers shared by Ajunta Pall's tomb."""
    if (
        not path.parent.name.lower().endswith("korr_m37aa")
        or "#include" in s
        or not (folder / "k_inc_kor37.nss").is_file()
        or not re.search(r"\bint intGLOB_(?:28|145) = 24;", s)
    ):
        return
    correct = "GetStatueSwordCorrect"
    get_spoken = "GetTombTalkedTo"
    set_correct = "SetStatueSwordCorrect"
    received = "GetStatueSwordReceived"
    set_received = "SetStatueSwordReceived"
    set_flag = "UT_SetPlotBooleanFlag"
    reveal = "RevealSwordStatue"
    trigger = ("GetTombTriggerFired", None, "SetTombTriggerFired")
    maps = {
        "k37_frd_rightswo": (correct, None, get_spoken),
        "k37_frd_wrongswd": (correct, None, get_spoken),
        "k37_frd_spoken": ("SetTombTalkedTo",),
        "k37_ud_freedon": (correct,),
        "k37_sta_takefak1": (received, None, set_flag, set_correct, set_received, reveal),
        "k37_sta_takefak2": (received, None, set_flag, set_correct, set_received, reveal),
        "k37_sta_taketrue": (received, None, set_correct, set_flag, set_received, reveal),
        "k37_statue_sword": (get_spoken, None, received, None, set_correct, None, set_received),
        "k_pkor_ajufirst": (get_spoken,),
        "k_pkor_dest_tuka": trigger,
        "k_pkor_spn_shaar": (*trigger, None, "SpawnTombCreature"),
    }
    stems = maps.get(path.stem)
    if stems is None:
        return
    code = mask(s)
    defs = {f: (body, pos) for f, _, body, pos in functions(code)}
    entry = defs.get("main") or defs.get("StartingConditional")
    if not entry or any(f"sub{i}" not in defs for i,n in enumerate(stems,1) if n):
        return
    names = {f"sub{i}": n for i,n in enumerate(stems,1) if n}
    names["intGLOB_1"] = "SW_PLOT_BOOLEAN_01"
    body = s[entry[1]:].strip()
    if "StartingConditional" in defs:
        body = replace(body, {"int1": "bResult"})
    if "SpawnTombCreature" in stems and "void SpawnTombCreature(" not in (
        folder / "k_inc_kor37.nss"
    ).read_text("latin1"):
        local, start = defs["sub5"]
        end = code.index("{", start) + len(local) + 2
        local = replace(
            s[start:end].strip(),
            {"intParam1": "nObjectType", "stringParam2": "sResRef", "locationParam3": "lSpawn", "object1": "oCreature"},
        )
        body = local + "\n\n" + body
    holders = {"oPC": "PC", "oNPC": "FirstCompanion"}
    for local in re.findall(r"\bobject (object\d+) = GetPartyMemberByIndex\(2\)", body):
        holders[local] = "SecondCompanion"
        names[local] = "oSecondCompanion"
    for local, holder, sword in re.findall(
        r'\bobject (object\d+) = GetItemPossessedBy\((\w+), "k37_itm_freedn?(f1|f2|t)"\)',
        body,
    ):
        suffix = {"f1": "FirstFalseSword", "f2": "SecondFalseSword", "t": "TrueSword"}[sword]
        names[local] = "o" + holders.get(holder, "") + suffix
    if path.stem == "k_pkor_spn_shaar":
        names["location1"] = "lShaardanSpawn"
    body = rename_locals(replace(body, names))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    prefix = ""
    if path.stem == "k37_ud_freedon":
        if not (folder / "k_inc_generic.nss").is_file():
            return
        body = replace(body, {"int1": "nEvent"})
        prefix = '#include "k_inc_generic"\n'
    return prefix + '#include "k_inc_kor37"\n\n' + body + "\n"


def ajunta_pall_actors(s, path, folder):
    """Restore the tomb actors' shipped helpers and shared spawn routine."""
    if (
        not path.parent.name.lower().endswith("korr_m37aa")
        or not (folder / "k_inc_kor37.nss").is_file()
    ):
        return
    stem = path.stem
    code = mask(s)
    defs = {name: s[pos:code.index("{", pos) + len(body) + 2].strip()
            for name, _, body, pos in functions(code)}
    if "main" not in defs:
        return
    main = defs["main"]
    prefix = '#include "k_inc_kor37"\n\n'
    names = {}
    retained = []
    if stem == "k_pkor_spn_shaar" and '#include "k_inc_kor37"' in s:
        header = (folder / "k_inc_kor37.nss").read_text("latin1")
        if defs.get("SpawnTombCreature", "missing") not in header:
            return
    elif '#include' in code:
        return
    elif stem == "k37_plc_strtconv" and '"k37_trg_ajunta"' in main:
        names = {
            "sub1": "UT_GetPlotBooleanFlag", "sub2": "UT_GetTalkedToBooleanFlag",
            "sub3": "UT_SetPlotBooleanFlag", "sub4": "UT_NPC_InitConversation",
            "intGLOB_1": "SW_PLOT_BOOLEAN_01", "intGLOB_2": "SW_PLOT_BOOLEAN_02",
            "object3": "oUser", "object9": "oFreedon",
        }
    elif stem == "k37_ud_shaardan" and '"KOR33_SHAARDAN"' in defs.get("sub1", ""):
        names = {"sub1": "SetShaardanStateGlobal", "int1": "nEvent"}
        retained.append(replace(defs["sub1"], {"intParam1": "nState"}))
        prefix = '#include "k_inc_generic"\n' + prefix
    elif stem == "k_pkor_diretuka" and '"k37_enc_dire"' in main and "CreateObject(" in defs.get("sub5", ""):
        names = {
            "sub1": "SpawnDireTukataEncounter", "sub2": "UT_GetPlotBooleanFlag",
            "sub3": "UT_SetPlotBooleanFlag", "sub4": "Db_PostString",
            "sub5": "SpawnTombCreature", "intGLOB_1": "SW_PLOT_BOOLEAN_01",
        }
        retained.append(replace(defs["sub1"], {
            "stringParam1": "sCreature", "stringParam2": "sFirstWaypoint",
            "stringParam3": "sSecondWaypoint", "object5": "oFirstWaypoint",
            "object7": "oSecondWaypoint", "location1": "lFirstSpawn",
            "location3": "lSecondSpawn",
        }))
        prefix = '#include "k_inc_debug"\n' + prefix
    else:
        return
    body = caller_locals(rename_locals(replace("\n\n".join([*retained, main]), names)))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return prefix + body + "\n"


def peragus_fuel_depot_scene(s, path, folder, reference):
    """Name the remaining local Fuel Depot scene routines and restore utility."""
    if not path.parent.name.upper().startswith("103PER_") or "#include" in s:
        return
    main_names = {
        "a_101perjump": ("StopAmbushRumble", {"nParam1": "nTransition"}),
        "a_cheat_t3m4": ("SwitchToT3M4", {}),
        "a_delhk50ambush": ("RestorePlayerCharacter", {}),
        "a_t3ambushend": (
            "PlayAmbushRumble",
            {"effect1": "efDroidStun", "efVisual": "efIonRay", "effect5": "efDroidExplosion"},
        ),
        "k_desairlock": (
            "DestroyAirlockConsole",
            {"oDroCon": "oConsole", "oAirlockInv": "oAirlockDummy",
             "oMainInv": "oCombatDummy", "location1": "lConsole", "efVisual": "efExplosion"},
        ),
    }
    config = main_names.get(path.stem)
    if not config or not re.search(r"(?m)^void sub1\(\) \{", s):
        return
    helper, names = config
    include = ""
    if path.stem == "a_t3ambushend":
        if not utility_prefix(reference) or not (folder / "k_inc_utility.nss").is_file():
            return
        include = '#include "k_inc_utility"\n\n'
    start = s.index("void sub1()")
    out = replace(s[start:], {"sub1": helper, **names})
    for original, symbolic in (
        ("IsAvailableCreature(8)", "IsAvailableCreature(NPC_T3_M4)"),
        ("AddAvailableNPCByTemplate(8,", "AddAvailableNPCByTemplate(NPC_T3_M4,"),
        ("SwitchPlayerCharacter(8)", "SwitchPlayerCharacter(NPC_T3_M4)"),
        ("SwitchPlayerCharacter(0xFFFFFFFF)", "SwitchPlayerCharacter(NPC_PLAYER)"),
        ("SetNPCSelectability(8, 0)", "SetNPCSelectability(NPC_T3_M4, FALSE)"),
        ("EffectVisualEffect(2049, 0)", "EffectVisualEffect(VFX_BEAM_ION_RAY_01, FALSE)"),
        ("EffectVisualEffect(4034, 0)", "EffectVisualEffect(VFX_COM_DROID_EXPLOSION_1, FALSE)"),
        ("EffectVisualEffect(3003, 0)", "EffectVisualEffect(VFX_FNF_GRENADE_FRAGMENTATION, FALSE)"),
    ):
        out = out.replace(original, symbolic)
    return include + out

def tsl_healer_spawn(s, path, folder):
    """Restore the TSL healer spawn variants and their archive-specific setup."""
    if (
        path.stem not in {"k_def_spawn_heal", "k_fab_healer_si"}
        or "#include" in s
        or not (folder / "k_inc_generic.nss").is_file()
    ):
        return
    code = mask(s)
    main = next((s[start:].lstrip() for name, _, _, start in functions(code) if name == "main"), "")
    if not main.startswith(
        "void main() {\n\tsub1(intGLOB_93, 1);\n\tsub1(intGLOB_92, 1);\n"
    ):
        return
    treasure_call = "sub2(OBJECT_SELF, (Random(4) - 2), 0);"
    has_treasure = treasure_call in main
    calls = (
        "GN_SetHealPercentage",
        "GN_SetHealThreshold",
        "GN_SetDayNightPresence",
        "GN_SetListeningPatterns",
        "GN_WalkWayPoints",
    )
    indices = (12, 13, 14, 15, 18) if has_treasure else (2, 3, 4, 5, 8)
    percent, threshold, ambient, listening, waypoints = indices
    setup = (
        rf"SetNPCAIStyle\(OBJECT_SELF,6\);sub{percent}\(\d+\);sub{threshold}\(\d+\);"
        rf"sub{ambient}\(intGLOB_84\);sub{listening}\(\);sub{waypoints}\(\);"
    )
    if not re.search(setup, re.sub(r"\s+", "", mask(main))):
        return
    header = '#include "k_inc_generic"\n'
    names = {f"sub{index}": call for index, call in zip(indices, calls)}
    if has_treasure:
        if not (folder / "k_inc_tres_old.nss").is_file():
            return
        header += '#include "k_inc_tres_old"\n'
        names["sub2"] = "PlaceTreasureDroid"
    names.update({
        "sub1": "GN_SetSpawnInCondition",
        "intGLOB_93": "SW_FLAG_EVENT_ON_HEARTBEAT",
        "intGLOB_92": "SW_FLAG_EVENT_ON_DEATH",
        "intGLOB_84": "AMBIENT_PRESENCE_ALWAYS_PRESENT",
    })
    main = replace(main, names)
    main = re.sub(r"(GN_SetSpawnInCondition\(SW_FLAG_EVENT_ON_\w+, )1\);", r"\1TRUE);", main)
    if re.search(r"\b(?:sub\d+|intGLOB_\d+)\b", mask(main)):
        return
    return header + "\n" + main


def tsl_generic_waypoint_spawn(s, folder):
    """Recover the generic waypoint graph and the older optional spawn treasure call."""
    if "#include" in s or not (folder / "k_inc_generic.nss").is_file():
        return
    code = mask(s)
    defs = {
        name: (sig, s[code.index("{", start) + 1:code.index("{", start) + 1 + len(body)], start)
        for name, sig, body, start in functions(code)
    }
    if "main" not in defs:
        return
    main = s[defs["main"][2]:].lstrip()
    if "intGLOB_84" not in main:
        return
    calls = set(re.findall(r"\b(sub\d+)\(", mask(main)))
    names = {}
    for name in calls:
        sig, body, _ = defs.get(name, (None, "", 0))
        compact = re.sub(r"\s+", "", mask(body))
        if sig == ("void", ("int", "int")) and compact == "SetLocalBoolean(OBJECT_SELF,intParam1,intParam2);":
            names[name] = "GN_SetSpawnInCondition"
        elif sig == ("void", ("int",)) and compact == "SetLocalNumber(OBJECT_SELF,intGLOB_51,intParam1);":
            names[name] = "GN_SetWalkWayPointsSeries"
        elif sig == ("void", ("int",)) and not compact and f"{name}(intGLOB_84)" in main:
            names[name] = "GN_SetDayNightPresence"
        elif sig == ("void", ()) and all(
            evidence in body for evidence in ('"GEN_I_WAS_ATTACKED"', '"GEN_I_AM_DEAD"', "SetListening(")
        ):
            names[name] = "GN_SetListeningPatterns"
        elif sig == ("void", ()) and all(
            evidence in body for evidence in ('"POST_"', '"WP_"', "GetLocalNumber(OBJECT_SELF, intGLOB_49)")
        ):
            names[name] = "GN_WalkWayPoints"
    if "GN_WalkWayPoints" not in names.values() or "GN_SetDayNightPresence" not in names.values():
        return

    flags = {
        52: "AMBIENT_ANIMATIONS", 54: "WAYPOINT_START_AT_NEAREST", 55: "WAYPOINT_WALK_ONCE",
        56: "WAYPOINT_WALK_CIRCULAR", 57: "WAYPOINT_WALK_PATH", 58: "WAYPOINT_WALK_RANDOM",
        59: "WAYPOINT_WALK_RUN", 62: "WAYPOINT_PAUSE_SHORT", 64: "WAYPOINT_PAUSE_RANDOM",
        65: "WAYPOINT_WALK_STOP", 67: "WAYPOINT_WALK_STOP_RANDOM", 92: "EVENT_ON_DEATH",
        93: "EVENT_ON_HEARTBEAT", 112: "COMMONER_BEHAVIOR",
    }
    names.update({f"intGLOB_{index}": "SW_FLAG_" + flag for index, flag in flags.items()})
    names["intGLOB_84"] = "AMBIENT_PRESENCE_ALWAYS_PRESENT"
    main = replace(main, names)
    header = '#include "k_inc_generic"\n'
    unresolved = set(re.findall(r"\b(?:sub\d+|intGLOB_\d+)\b", mask(main)))
    if not unresolved:
        yield header + "\n" + main
    elif len(unresolved) == 1 and (folder / "k_inc_tres_old.nss").is_file():
        treasure = next(iter(unresolved))
        sig, _, _ = defs.get(treasure, (None, "", 0))
        if sig == ("void", ("object", "int", "int")) and re.search(
            rf"\b{treasure}\(OBJECT_SELF, \(Random\(\d+\) [+-] \d+\), 0\);", main,
        ):
            header += '#include "k_inc_tres_old"\n'
            for name in ("PlaceCritterTreasure", "PlaceTreasureDroid"):
                yield header + "\n" + replace(main, {treasure: name})


def peragus_hk50_events(s, path, folder):
    """Restore shipped generic and utility calls in the Fuel Depot HK-50 handler."""
    if (
        not path.parent.name.upper().startswith("103PER_")
        or path.stem != "k_hk50_ud"
        or "#include" in s
        or not all((folder / f"{header}.nss").is_file() for header in ("k_inc_generic", "k_inc_utility"))
    ):
        return
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    main = defs.get("main", "")
    home = defs.get("sub8", "")
    if '"k_hk50_ud: let\'s walk around"' not in main or '"wp_homebase"' not in home:
        return
    local = replace(home, {"sub8": "ReturnHome", "stringParam1": "sWaypoint", "object1": "oHK50"})
    main = replace(main, {
        "int1": "nUserEvent", "sub1": "GN_SetSpawnInCondition",
        "sub2": "GN_SetWalkWayPointsSeries", "sub3": "GN_WalkWayPoints",
        "sub8": "ReturnHome", "intGLOB_58": "SW_FLAG_WAYPOINT_WALK_RANDOM",
        "intGLOB_54": "SW_FLAG_WAYPOINT_START_AT_NEAREST", "intGLOB_149": "HOSTILE_RETREAT",
    })
    return '#include "k_inc_generic"\n#include "k_inc_utility"\n\n' + local + "\n\n" + main + "\n"


def tsl_mine_damage(s, path, folder):
    """Restore the shipped mine source and grenade save helper used in two modules."""
    grenade = '#include "k_inc_grenade"'
    if grenade in s or not (folder / "k_inc_grenade.nss").is_file():
        return
    area = path.parent.name.upper()
    stem = path.stem
    if area.startswith("404DXN_") and stem == "a_destroy_all":
        code = mask(s)
        defs = {
            f: s[pos:code.index("{", pos)+len(body)+2].strip()
            for f, _, body, pos in functions(code)
        }
        if defs.keys() != {"sub1", "sub2", "main"} or "GetHasFeat(56," not in defs["sub2"]:
            return
        names = {
            "sub1": "DetonateCacheDroid", "sub2": "GR_GetGrenadeDC",
            "objectParam1": "oDroid", "intParam2": "nDelay", "intParam3": "nDamage",
            "int2": "nBaseDC", "int3": "nReflexDC", "int5": "nFaction", "int9": "nDamageDealt",
            "location1": "lDroid", "location3": "lExplosion", "struct2": "vExplosion",
            "oShapeObject": "oTarget",
        }
        detonate = replace(defs["sub1"], names)
        detonate = detonate.replace("GetHasFeat(125,", "GetHasFeat(FEAT_EVASION,")
        main = replace(defs["main"], {
            "sub1": "DetonateCacheDroid", "nParam1": "nDelay", "nParam2": "nDamage",
            "int5": "nDroid", "oUtildroid_mk1": "oUtilityDroid",
        })
        return grenade + "\n\n" + detonate + "\n\n" + main + "\n"

    if stem == "k_fmine_die" and area == "SCRIPTS":
        template = s
    elif area.startswith("103PER_") and stem in ("k_fmine_die10", "k_fmine_die20"):
        basis = folder / "k_fmine_die.nss"
        if not basis.is_file():
            return
        template = basis.read_text("latin1")
    else:
        return
    declaration = "int GR_GetGrenadeDC(object oTarget);"
    marker = "//Get the DC for the grenade based on the targets feats."
    if "#include \"k_inc_gensupport\"" not in template or "SW_NUMBER_HEALERAI_THRESHOLD" not in template:
        return
    if marker in template and declaration in template:
        template = template.split(marker, 1)[0].replace(declaration, grenade)
    if grenade not in template:
        return
    if stem != "k_fmine_die":
        default = stem.removeprefix("k_fmine_die")
        template, count = re.subn(
            r"(?m)^(\s*nDamage\s*=\s*)50;[^\n]*",
            rf"\g<1>{default}; // Default damage when the local number is unset.",
            template,
        )
        if count != 1:
            return
    return template.rstrip() + "\n"


def telos_academy_scene(s, path, folder):
    """Restore the shared Traya spawn and name the remaining Atris scene helpers."""
    if not path.parent.name.upper().startswith("262TEL_"):
        return
    stem = path.stem
    include = "k_inc_atris"
    maps = {
        "a_atrend1": {"sub1": "StartAtrisFight", "objectParam1": "oFighter"},
        "a_atrend3": {
            "sub1": "StartAtrisFight", "objectParam1": "oFighter",
            "object14": "oMedChamber", "object18": "oFirstCompanion",
            "object20": "oSecondCompanion", "int3": "nHolocron",
            "object28": "oLeader", "object30": "oFirstCompanion",
            "object32": "oSecondCompanion", "object37": "oMedChamber",
        },
        "a_kreatris": {"sub1": "SwitchToHandmaiden", "sub2": "StageSisters", "sub3": "SpawnTraya"},
        "a_shutdowncells": {"sub1": "StartBaoDurCageConversation"},
        "a_sisend": {"sub1": "SpawnTrayaAtAtrisWaypoint"},
        "c_inf_dif_vh": {
            "sub1": "GetInfluenceDifference", "intParam1": "nFirstNPC",
            "intParam2": "nSecondNPC", "int1": "nFirstInfluence", "int3": "nSecondInfluence",
        },
        "a_atrend2": {},
    }
    names = maps.get(stem)
    if names is None:
        return
    code = mask(s)
    parsed = list(functions(code))
    keep = []
    shared = stem in ("a_kreatris", "a_atrend2")
    if shared and (not (folder / (include + ".nss")).is_file() or f'#include "{include}"' in s):
        return
    if not shared and "sub1" not in {name for name, _, _, _ in parsed}:
        return
    for f, _, body, start in parsed:
        raw = s[start:code.index("{", start) + len(body) + 2].strip()
        if shared and f == ("sub3" if stem == "a_kreatris" else "SpawnTraya"):
            if '"n_darthtraya001"' not in raw or '"sp_traya"' not in raw:
                return
            continue
        keep.append(raw)
    if not keep:
        return
    directives = re.findall(r'(?m)^\s*(#include\s+"[^"]+")', s)
    if shared:
        directives.append(f'#include "{include}"')
    body = "\n\n".join(keep)
    body = replace(body, names | {"nParam1": "nScene"})
    if stem == "c_inf_dif_vh":
        body = body.replace("GetInfluenceDifference(9, 4)", "GetInfluenceDifference(NPC_VISAS, NPC_HANDMAIDEN)")
    if stem == "a_kreatris":
        body = body.replace("SwitchPlayerCharacter(4)", "SwitchPlayerCharacter(NPC_HANDMAIDEN)")
        body = body.replace("SetNPCSelectability(4, 1)", "SetNPCSelectability(NPC_HANDMAIDEN, 1)")
    if stem in ("a_atrend1", "a_atrend3"):
        body = body.replace("ChangeToStandardFaction(oFighter, 1)",
                            "ChangeToStandardFaction(oFighter, STANDARD_FACTION_HOSTILE_1)")
    prefix = "\n".join(directives) + "\n\n" if directives else ""
    return prefix + caller_locals(rename_locals(body)) + "\n"


def telos_dojo_events(s, path, folder):
    """Recover the Secret Academy dojo and Atris event include boundaries."""
    if (
        not path.parent.name.upper().startswith("262TEL_")
        or "#include" in s
        or not (folder / "k_inc_262.nss").is_file()
    ):
        return
    shared = (
        "FinishDojoFight", "ResetDojoSister", "RestoreCircleParty",
        "GN_SetSpawnInCondition",
    )
    configs = {
        "k_262_ud": (("k_inc_switch", "k_inc_262"), shared, ()),
        "k_dojo_ud": (
            ("k_inc_utility", "k_inc_262"),
            ("Circle_Lose", *shared, "Circle_Win", "UT_ReturnToBase"),
            (),
        ),
        "tr_dojo_out": (("k_inc_262",), (*shared, "Circle_Lose", "Circle_Win"), ()),
        "k_traya2_ud": (
            ("k_inc_generic", "k_inc_utility"),
            ("EndAtrisFight", "GN_SetSpawnInCondition", "RestorePlayer",
             "StartAtrisEndingDialogue", "StartAtrisEscapeDialogue", "UT_ReturnToBase"),
            ("sub1", "sub3", "sub4", "sub5"),
        ),
    }
    config = configs.get(path.stem)
    if not config:
        return
    includes, symbols, locals_to_keep = config
    if not all((folder / (name + ".nss")).is_file() for name in includes):
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{", pos) + len(body) + 2].strip()
            for f, _, body, pos in functions(code)}
    bindings = {f"sub{i}": name for i, name in enumerate(symbols, 1)}
    if "main" not in defs or defs.keys() - {"main"} != bindings.keys():
        return
    locals_ = {
        "k_262_ud": {"int1": "nEvent", "object3": "oOpponent"},
        "k_dojo_ud": {"int1": "nEvent", "intGLOB_21": "HOSTILE_RETREAT"},
        "tr_dojo_out": {"object3": "oOpponent"},
        "k_traya2_ud": {
            "int1": "nEvent", "int9": "nHealthRatio", "intGLOB_114": "SW_FLAG_AI_OFF",
            "intGLOB_149": "HOSTILE_RETREAT", "effect3": "efAtrisHeal",
            "effect5": "efLeaderHeal",
        },
    }[path.stem]
    if path.stem == "k_traya2_ud":
        defs["sub4"] = replace(defs["sub4"], {"object3": "oHandmaiden"})
        defs["main"] = replace(defs["main"], {"object3": "oLeader"})
    main = caller_locals(rename_locals(replace(
        "\n\n".join([*(defs[f] for f in locals_to_keep), defs["main"]]),
        bindings | locals_,
    )))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(main)):
        return
    return "".join(f'#include "{name}"\n' for name in includes) + "\n" + main + "\n"


def telos_b4d4(s, path, folder):
    """Match the two B-4D4 switch helpers shared across Citadel Station modules."""
    include = "k_inc_tel_b4d4"
    header = folder / (include + ".nss")
    if not path.parent.name.upper().startswith(("203TEL_", "208TEL_", "209TEL_")):
        return
    if not header.is_file() or "#include" in s:
        return
    code = mask(s)
    parsed = list(functions(code))
    if len(parsed) != 2 or parsed[1][:2] != ("main", ("void", ())):
        return
    helper, sig, body, start = parsed[0]
    if not re.fullmatch(r"sub\d+", helper) or sig != ("void", ()):
        return
    if not re.fullmatch(r"\s*void\s+" + helper + r"\s*\(\s*\)\s*;\s*", code[:start]):
        return
    offset = code.index("{", start) + 1
    original = replace(s[offset:offset + len(body)], {"o203_b4d4": "oB4D4"})

    def tokens(text):
        return re.findall(r'"(?:\\.|[^"\\])*"|\w+|\S', text)

    text = header.read_text("latin1")
    target = mask(text)
    for name, signature, candidate, position in functions(target):
        if signature != sig:
            continue
        offset = target.index("{", position) + 1
        if tokens(original) != tokens(text[offset:offset + len(candidate)]):
            continue
        main = s[parsed[1][3]:].strip()
        main = replace(main, {helper: name, "nParam1": "nDatapadAction"})
        return f'#include "{include}"\n\n' + main + "\n"


def dxun_clear_player_party(s, path, folder):
    """Restore the shipped party cleanup helper in the Dxun transition scripts."""
    if (
        not path.parent.name.upper().startswith("403DXN_")
        or "#include" in s
        or not (folder / "k_inc_glob_party.nss").is_file()
    ):
        return
    names_by_script = {
        "a_second_visit": {
            "sub2": "StageSecondVisitParty", "oNpc_kelborn": "oCompanion",
            "oWp_end_kelborn": "oDestination",
        },
        "a_to_tomb": {
            "sub4": "TravelToFreedonNaddTomb", "sub2": "ClearSpawnedCompanions",
            "int1": "nNPC", "int2": "bIsXbox", "string1": "sCompanionTag",
            "object1": "oCompanion", "effect1": "eParalyze", "oNPC": "oLeader",
            "nParam1": "nTransition", "nGlobal": "nFirstCompanion",
            "int5": "nSecondCompanion", "int7": "nThirdCompanion", "int9": "nNPC",
        },
    }
    names = names_by_script.get(path.stem)
    if not names:
        return
    code = mask(s)
    for helper, sig, body, start in functions(code):
        if not re.fullmatch(r"sub\d+", helper) or sig != ("void", ()):
            continue
        if not re.fullmatch(
            r"SetPartyLeader\(0xFFFFFFFF\);int(\w+)=0;"
            r"while\(\(\1<12\)\)\{if\(IsNPCPartyMember\(\1\)\)"
            r"\{RemoveNPCFromPartyToBase\(\1\);\}\(\1\+\+\);\}",
            re.sub(r"\s+", "", body),
        ):
            continue
        prefix, count = re.subn(
            rf"(?m)^void\s+{helper}\s*\(\s*\)\s*;[^\S\n]*\n", "", s[:start],
        )
        if count != 1:
            return
        end = code.index("{", start) + len(body) + 2
        source = prefix.rstrip() + '\n\n#include "k_inc_glob_party"\n\n' + s[end:].lstrip()
        if path.stem == "a_to_tomb":
            expected_tags = (
                "atton", "baodur", "mand", "disciple", "g0t0", "handmaiden",
                "hanharr", "hk47", "kreia", "mira", "t3m4", "visasmarr",
            )
            expected_cases = list(zip("0 1 2 11 3 4 10 5 6 7 8 9".split(), expected_tags))
            source_code = mask(source)
            for name, signature, tag_body, tag_start in functions(source_code):
                if not re.fullmatch(r"sub\d+", name) or signature != ("string", ("int",)):
                    continue
                body_start = source_code.index("{", tag_start) + 1
                raw = source[body_start:body_start + len(tag_body)]
                cases = re.findall(r'case (\d+):\s*return "(\w+)";\s*break;', raw)
                if cases != expected_cases:
                    return
                header = '#include "k_inc_glob_party"\n\n'
                source = source[:tag_start] + source[body_start + len(tag_body) + 1:].lstrip("\n")
                source = re.sub(rf"(?m)^string {name}\(int \w+\);\n", "", source)
                source = header + source.replace(header, "")
                names = {**names, name: "GetNPCTag"}
                break
        return replace(source, {**names, helper: "ClearPlayerParty"})


def telos_west_b4d4(s, path, folder):
    """Restore shipped party helpers in the later Telos B-4D4 scripts."""
    if (
        not path.parent.name.upper().startswith("204TEL_")
        or "#include" in s
        or '"204_B4D4_PARTY_1"' not in s
        or not (folder / "k_inc_glob_party.nss").is_file()
    ):
        return
    names_by_script = {
        "a_b4d4control": (
            "SwitchToB4D4", "GetNPCConstant", "ClearPlayerParty",
        ),
        "a_czerkapad": (
            "RestorePlayerAndParty", "SetPlayerParty", "ClearPlayerParty",
            "SpawnIndividualPartyMember", "GetNPCTag",
        ),
    }
    shared = names_by_script.get(path.stem)
    if not shared:
        return
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    bindings = {f"sub{i}": name for i, name in enumerate(shared, 1)}
    if "main" not in defs or defs.keys() - {"main"} != bindings.keys():
        return
    if path.stem == "a_b4d4control":
        bindings.update({
            "oNPC": "oFirstCompanion", "object3": "oSecondCompanion",
            "int3": "nFirstCompanion", "int6": "nSecondCompanion",
            "o204_b4d4": "oB4D4", "o204_habat": "oHabat",
        })
    else:
        bindings.update({
            "nGlobal": "nFirstCompanion", "int4": "nSecondCompanion",
            "nParam1": "nDatapadAction",
        })
    text = replace("\n\n".join([defs["sub1"], defs["main"]]), bindings)
    return '#include "k_inc_glob_party"\n\n' + text + "\n"


def dune_sea_scene(s, path, folder):
    """Restore the Dune Sea's disguise, combat and dialogue include boundaries."""
    if not path.parent.name.lower().endswith("tat_m18aa") or "#include" in s:
        return
    stem = path.stem
    combat = "GN_DetermineCombatRound"
    standard = ("k_inc_tat_combat",)
    flags = "k_inc_tat_dune_flags"
    disguise = "k_inc_tat_disguise"
    configs = {
        "k_ptat18aa_acqui": (("k_inc_tat", disguise), ("RemoveSandpeopleDisguiseEarly",), ()),
        "k_ptat_anchorhed": (("k_inc_tat", disguise), ("RemoveSandpeopleDisguiseEarly",), ()),
        "k_ptat_ambtrig": (standard, (combat,), ()),
        "k_ptat_komaenemy": (standard, (combat,), ()),
        "k_ptat_minertrig": (standard, (combat,), ()),
        "k_ptat_tuskenc03": (standard, (combat,), ()),
        "k_ptat_gammenem2": (standard, ("SetGammoreansDeadGlobal", combat), ("sub1",)),
        "k_ptat_tuskamb": ((*standard, flags), ("SetTuskenAmbushLocal", "UT_SetPlotBooleanFlag", combat), ("sub1",)),
        "k_ptat_droidspk": (
            (*standard, flags),
            ("GN_GetSpawnInCondition", "UT_GetTalkedToBooleanFlag", "SetTanisShoutLocal",
             "UT_SetPlotBooleanFlag", "GN_MyPrintString", "GN_RespondToShout"), ("sub7", "sub6", "sub3")),
    }
    config = configs.get(stem)
    if not config:
        return
    includes, aliases, retained = config
    if not all((folder / (inc + ".nss")).is_file() for inc in includes):
        return
    code = mask(s)
    if "int intGLOB_21 = 1100;" not in code or "string stringGLOB_1" not in s:
        return
    defs = {f: s[pos:code.index("{",pos)+len(body)+2].strip()
            for f, _, body, pos in functions(code)}
    names = {f"sub{i}": name for i, name in enumerate(aliases,1)}
    if "main" not in defs or not names.keys() <= defs.keys():
        return
    locals_ = {
        "intGLOB_1": "SW_PLOT_BOOLEAN_01", "intGLOB_5": "SW_PLOT_BOOLEAN_05",
        "intGLOB_107": "SW_FLAG_EVENT_ON_DIALOGUE", "intGLOB_130": "SW_FLAG_AI_OFF",
        "intParam1": "bValue",
    }
    if stem == "k_ptat_droidspk":
        defs["sub6"] = replace(defs["sub6"], {
            "sub22": "GN_GetWeaponType", "sub9": combat, "sub8": "GN_ReturnDebugName",
            "sub7": "GN_MyPrintShoutString", "objectParam1": "oShouter",
            "intParam2": "nShout", "int1": "nUnused", "float1": "fMoveDistance",
            "intGLOB_36": "SW_NUMBER_LAST_COMBO", "intGLOB_38": "SW_NUMBER_COMBAT_ZONE",
            "intGLOB_128": "SW_FLAG_COMMONER_BEHAVIOR",
            "intGLOB_129": "SW_FLAG_SPECTATOR_STATE",
        })
        defs["sub7"] = replace(defs["sub7"], {
            "sub7": "GN_MyPrintShoutString", "stringParam1": "sMessage",
        })
        locals_.update(objectParam2="oTanis", int1="nListenPattern", oTat18_10tanis_01="oTanis")
    if stem == "k_ptat18aa_acqui":
        locals_["object3"] = "oAcquiredItem"
    if stem == "k_ptat_tuskenc03":
        locals_.update(oNearestTat18_tusken05="oFirstTusken", object3="oSecondTusken",
                       oNearestTat18_tusken06="oThirdTusken")
    if stem == "k_ptat_tuskamb":
        locals_.update({f"location{2*i-1}": f"lAmbusher{i}" for i in range(1,7)})
        locals_.update(oTat18_tusken04="oFirstAmbusher", object23="oSecondAmbusher",
                       object25="oThirdAmbusher", object27="oFourthAmbusher")
    main = replace("\n\n".join([*(defs[f] for f in retained), defs["main"]]), names | locals_)
    main = caller_locals(rename_locals(re.sub(r"(?m)^ +(?=[\t}])", "", main)))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(main)):
        return
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + main + "\n"


def taris_upper_city_scene(s, path, folder):
    """Restore shipped movement, dialogue and actor-cleanup calls in Upper City scenes."""
    area = path.parent.name.lower()
    if not area.endswith(("tar_m02ab", "tar_m02ac")) or "#include" in s:
        return
    stem = path.stem
    cleanup = "TAR_SetActorForCleanup"
    move = "TAR_PlotMoveObject"
    set_flag = "UT_SetPlotBooleanFlag"
    get_flag = "UT_GetPlotBooleanFlag"
    debug = "Db_PostString"
    conversation = "UT_NPC_InitConversation"
    revive = "UT_RestorePartyToOneHealth"
    cleanup_move = (cleanup, set_flag, move)
    dispatch = {
        "k_ptar_bulmerc01": (cleanup_move, ()),
        "k_ptar_bulmerc05": ((move,) if area.endswith("tar_m02ab") else cleanup_move, ()),
        "k_ptar_drunkesc2": ((move,), ()),
        "k_ptar_ithbruesc": (cleanup_move, ()),
        "k_ptar_ithbrut03": ((debug, *cleanup_move), ()),
        "k_ptar_ithbrut04": ((debug, *cleanup_move), ()),
        "k_ptar_gana_ud": ((debug, *cleanup_move), ()),
        "k_ptar_zelkarmxx": ((move,), ()),
        "k_ptar_incdrd_hb": ((debug, get_flag, set_flag, "PlayDisabledDroidAnimation"), ("sub4",)),
        "k_ptar_killt3h8": ((
            "UT_TeleportWholeParty", revive, "UT_TeleportPartyMember", "PlayDroidDestruction",
        ), ("sub4",)),
        "k_ptar_drunk_ud": ((
            get_flag, set_flag, "PlayDrunkIdle", conversation, revive, move,
        ), ("sub3",)),
        "k_ptar_gorton_ud": ((
            get_flag, set_flag, debug, "PlayGortonIdle", conversation, revive,
        ), ("sub4",)),
        "k_ptar_ithori_ud": ((
            get_flag, set_flag, "PlayIthorianIdle", "GN_SetSpawnInCondition",
        ), ("sub3",)),
        "k_ptar_racist_ud": ((get_flag, set_flag, "PlayBullyIdle"), ("sub3",)),
        "k_ptar_bulmer_ud": ((get_flag, set_flag, cleanup, debug, move), ()),
    }.get(stem)
    if not dispatch:
        return
    symbols, keep = dispatch
    code = mask(s)
    defs = {
        f: s[pos:code.index("{",pos)+len(body)+2].strip()
        for f, _, body, pos in functions(code)
    }
    bindings = {f"sub{i}": name for i, name in enumerate(symbols,1)}
    if "main" not in defs or defs.keys() - {"main"} != bindings.keys():
        return
    includes = ["k_inc_tar"] if move in symbols else ["k_inc_utility"]
    if "int intGLOB_138 = 1100;" in code:
        includes.insert(0, "k_inc_generic")
    if cleanup in symbols:
        includes.append("k_inc_tar_scene")
    if debug in symbols and move not in symbols:
        includes.append("k_inc_debug")
    if not all((folder / (name + ".nss")).is_file() for name in includes):
        return
    names = {
        "intGLOB_1": "SW_PLOT_BOOLEAN_01", "intGLOB_118": "SW_PLOT_BOOLEAN_01",
        "intGLOB_119": "SW_PLOT_BOOLEAN_02", "intGLOB_120": "SW_PLOT_BOOLEAN_03",
        "intGLOB_82": "SW_FLAG_EVENT_ON_HEARTBEAT",
    }
    if "GetUserDefinedEventNumber(" in defs["main"]:
        names["int1"] = "nEvent"
    if stem == "k_ptar_bulmer_ud":
        names["int6"] = "nPartyIndex"
    if stem == "k_ptar_drunkesc2":
        names.update(oTar02_wpdrunk3="oExitWaypoint", oDrunk023="oDrunk")
    if stem == "k_ptar_drunk_ud":
        names["string1"] = "sDrunkTag"
    if stem == "k_ptar_gana_ud":
        names["object1"] = "oGana"
    if stem == "k_ptar_bulmerc01":
        names["oBulliedmer021"] = "oActor"
    body = caller_locals(rename_locals(replace(
        "\n\n".join([*(defs[f] for f in keep), defs["main"]]), bindings | names
    )))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def taris_bounty_hunter_combat(s, path, folder):
    """Restore the older combat include used by the South City bounty hunters."""
    if (
        not path.parent.name.lower().endswith("tar_m02ac")
        or path.stem != "k_ptar_bulmerc02"
        or "#include" in s
        or "int intGLOB_21 = 1100;" not in s
    ):
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{",pos)+len(body)+2].strip()
            for f, _, body, pos in functions(code)}
    main = defs.get("main", "")
    if '"BAD PC"' not in main or "START DETERMINE COMBAT ROUND" not in defs.get("sub4", ""):
        return
    body = replace(main, {
        "sub1": "Db_PostString", "sub2": "TAR_SetActorForCleanup",
        "sub4": "GN_DetermineCombatRound",
    })
    for variant in ("k_inc_gen_early", "k_inc_gen_mid", "k_inc_generic"):
        includes = ("k_inc_debug", "k_inc_tar_scene", variant)
        if all((folder / (name + ".nss")).is_file() for name in includes):
            yield "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def taris_estate_scene(s, path, folder):
    """Recover the effect, console and scene includes used in Davik's Estate."""
    if not path.parent.name.lower().endswith("tar_m08aa") or "#include" in s:
        return
    stem = path.stem
    layout = {
        "k_ptar_08aa_hb": (("k_inc_utility", "k_inc_tar_estate"), ("DamagePartyNearExplosion", "FireExplosion"), ("sub1",)),
        "k_ptar_davturn": (("k_inc_utility", "k_inc_tar_estate"), ("FireExplosion", "SpawnRubble"), ()),
        "k_ptar_expstarta": (("k_inc_utility", "k_inc_tar_estate"), ("FireExplosion",), ()),
        "k_ptar_davslav01": (("k_inc_tar",), ("TAR_PlotMoveObject",), ()),
        "k_ptar_davtour1": (("k_inc_tar",), ("TAR_PlotMovePath",), ()),
        "k_ptar_hudfree": (
            ("k_inc_utility", "k_inc_debug"),
            ("Db_PostString", "DeactivateHudrowCage", "UT_NPC_InitConversation", "UT_RestorePartyToOneHealth"),
            ("sub2",),
        ),
        "k_ptar_unlockdrs": (
            ("k_inc_utility", "k_inc_debug"),
            ("Db_MyPrintString", "UT_DeterminesItemCost", "UT_RemoveComputerSpikes", "UT_SetPlotBooleanFlag"),
            (),
        ),
    }
    if stem not in layout:
        return
    includes, symbols, keep = layout[stem]
    if not all((folder / (name + ".nss")).is_file() for name in includes):
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{",pos) + len(body) + 2].strip()
            for f, _, body, pos in functions(code)}
    bindings = {f"sub{i}": name for i, name in enumerate(symbols,1)}
    if "main" not in defs or defs.keys() - {"main"} != bindings.keys():
        return
    if stem == "k_ptar_08aa_hb":
        defs["sub1"] = replace(defs["sub1"], {"int1": "nPartyIndex", "objectParam1": "oExplosion"})
    locals_ = {
        "k_ptar_08aa_hb": {"int3": "nExplosion", "oTar08_wpexplosion": "oExplosion"},
        "k_ptar_davturn": {"object4": "oOtherRubble", "oNearestTar08_ceilingfall": "oRubble"},
        "k_ptar_expstarta": {"int1": "nUnused", "object1": "oUnused", "oDavik082": "oDavik"},
        "k_ptar_hudfree": {"oHudrow081": "oHudrow", "oTar08_tortcage": "oCagePlaceable", "oTotureCage": "oCageSound"},
        "k_ptar_unlockdrs": {"int1": "nSpikeCost", "intGLOB_12": "SW_PLOT_COMPUTER_OPEN_DOORS"},
    }.get(stem, {})
    body = caller_locals(rename_locals(replace(
        "\n\n".join([*(defs[name] for name in keep), defs["main"]]), bindings | locals_
    )))
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def taris_estate_combat(s, path, folder):
    """Try the archived combat revisions for Davik's alarm and guard event."""
    if (
        not path.parent.name.lower().endswith("tar_m08aa")
        or "#include" in s
        or not re.search(r"\bint intGLOB_(?:21|138) = 1100;", s)
    ):
        return
    stem = path.stem
    if stem not in ("k_ptar_davalarm", "k_ptar_davgst_ud"):
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{",pos) + len(body) + 2].strip()
            for f, _, body, pos in functions(code)}
    if "main" not in defs:
        return
    if stem == "k_ptar_davalarm":
        if "START DETERMINE COMBAT ROUND" not in defs.get("sub3", "") or "GUARD1 SUMMONED" not in defs["main"]:
            return
        names = {
            "sub1": "Db_PostString", "sub2": "SummonGuard", "sub3": "GN_DetermineCombatRound",
            "oNearestDavikguard02": "oGuard", "oPtar_thronedoor": "oThroneDoor",
        }
        body = defs["sub2"] + "\n\n" + defs["main"]
    else:
        if "START DETERMINE COMBAT ROUND" not in defs.get("sub1", ""):
            return
        names = {
            "sub1": "GN_DetermineCombatRound", "sub79": "UT_ReturnToBase",
            "intGLOB_138": "HOSTILE_RETREAT", "int1": "nEvent",
        }
        body = defs["main"]
    body = caller_locals(rename_locals(replace(body, names)))
    for variant in ("k_inc_gen_early", "k_inc_gen_mid", "k_inc_generic"):
        if not (folder / (variant + ".nss")).is_file():
            continue
        includes = ["k_inc_debug", variant, "k_inc_utility"]
        if "int intGLOB_21 = 1100;" in s:
            includes = ["k_inc_debug", "k_inc_utility", variant]
        yield "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def taris_estate_effect_caller(s, path, folder):
    """Reuse effect helpers already named in the manual Estate reconstructions."""
    if (
        not path.parent.name.lower().endswith("tar_m08aa")
        or '#include "k_inc_tar_estate"' in s
        or not (folder / "k_inc_tar_estate.nss").is_file()
    ):
        return
    source = {
        "k_ptar_expstart": "RunEvent", "k_ptar_expstartd": "RunEvent",
        "k_ptar_calocut": "SpawnRubble", "k_ptar_calofade": "FireExplosion",
    }.get(path.stem)
    if not source:
        return
    code = mask(s)
    for f, _, body, start in functions(code):
        if f != source or "EventUserDefined(2000)" not in body:
            continue
        end = code.index("{", start) + len(body) + 2
        prefix = s[:start].rstrip() + '\n#include "k_inc_tar_estate"\n\n'
        target = "FireExplosion" if source == "RunEvent" else source
        return prefix + replace(s[end:].lstrip("\n"), {source: target})


def taris_cantina_scene(s, path, folder):
    """Recover Taris cantina and Lower City scene movement and cleanup helpers."""
    if (
        not path.parent.name.lower().endswith(("tar_m02ae", "tar_m03aa"))
        or "#include" in s
        or "int intGLOB_27 = 0;" not in s
        or "int intGLOB_28" in s
    ):
        return
    cleanup = "TAR_SetActorForCleanup"
    move = "TAR_PlotMoveObject"
    debug = "Db_PostString"
    removals = (cleanup, "UT_SetPlotBooleanFlag", move)
    maps = {
        "k_ptar_benprep": removals,
        "k_ptar_candjav": removals,
        "k_ptar_christy2x": removals,
        "k_ptar_jerg2x": removals,
        "k_ptar_jerg3": removals,
        "k_ptar_marlext": removals,
        "k_ptar_calostret": removals,
        "k_ptar_candext": (move,),
        "k_ptar_christy1y": (move,),
        "k_ptar_christy1x": (debug, move),
        "k_ptar_candexit": (debug, move),
        "k_ptar_candcs_ex": ("UT_SetTalkedToBooleanFlag", move),
        "k_ptar_gerlon": ("UT_ActionPauseConversation", "PlayDuelCrowdReaction"),
        "k_ptar03_candsp": ("StageCanderous", cleanup, "UT_SetPlotBooleanFlag"),
        "k_ptar_spawnkand": (
            debug, "UT_GetTalkedToBooleanFlag", "UT_SetTalkedToBooleanFlag",
            "SpawnKandon", "UT_NPC_InitConversation", "UT_RestorePartyToOneHealth",
        ),
    }
    symbols = maps.get(path.stem)
    if not symbols:
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{", pos) + len(body) + 2].strip()
            for f, _, body, pos in functions(code)}
    bindings = {f"sub{i}": name for i, name in enumerate(symbols, 1)}
    if "main" not in defs or defs.keys() - {"main"} != bindings.keys():
        return
    includes = ["k_inc_tar"] if move in symbols else ["k_inc_utility"]
    if cleanup in symbols:
        includes.append("k_inc_tar_scene")
    if debug in symbols and move not in symbols:
        includes.append("k_inc_debug")
    if not all((folder / (name + ".nss")).is_file() for name in includes):
        return
    local_helpers = {"k_ptar_gerlon": "sub2", "k_ptar03_candsp": "sub1", "k_ptar_spawnkand": "sub4"}
    local = local_helpers.get(path.stem)
    keep = [defs[local]] if local else []
    locals_by_owner = {
        "k_ptar_gerlon": {"oTar_duel_crowd2": "oCrowd", "oGerlonTwof021": "oGerlon"},
        "k_ptar03_candsp": {"oCanderous033": "oCanderous"},
        "k_ptar_candcs_ex": {"oCanderous033": "oCanderous"},
        "k_ptar_candexit": {"object1": "oCanderous"},
        "k_ptar_marlext": {"object1": "oMarl"},
        "k_ptar_jerg2x": {"object2": "oJergan", "oTar02_angrywom21": "oAngryWoman"},
        "k_ptar_spawnkand": {"oTar10_kandona001": "oKandon"},
    }
    names = bindings | locals_by_owner.get(path.stem, {})
    body = caller_locals(rename_locals(replace("\n\n".join([*keep, defs["main"]]), names)))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return "".join(f'#include "{name}"\n' for name in includes) + "\n" + body + "\n"


def taris_gang_scene(s, path, folder):
    """Restore the earlier fake-combat functions used by the Lower City gangs."""
    include = "k_inc_fakecombat"
    if (
        not path.parent.name.lower().endswith("tar_m03aa")
        or "#include" in s
        or not (folder / (include + ".nss")).is_file()
        or "int intGLOB_130 = 62;" not in s
    ):
        return
    symbols = {
        "k_ptar_gangcs1": ("FAI_PerformFakeTalent", "DoFakeTalent", "FAI_PerformFakeAttack", "DoFakeAttack"),
        "k_ptar_gangcs1a": ("FAI_PerformFakeAttack", "DoFakeAttack", "FAI_PerformFakeTalent", "DoFakeTalent"),
        "k_ptar_gangcs1b": ("FAI_PerformFakeAttack", "DoFakeAttack", "FAI_PerformFakeTalent", "DoFakeTalent"),
        "k_ptar_gangcs2": ("FAI_DisableFakeMode",),
    }.get(path.stem)
    if not symbols:
        return
    defs = list(functions(mask(s)))
    numbered = {f"sub{i}": name for i, name in enumerate(symbols, 1)}
    if not defs or defs[-1][0] != "main" or {f for f, *_ in defs[:-1]} != numbered.keys():
        return
    locals_ = {
        "int1": "nActor" if path.stem == "k_ptar_gangcs2" else "nUnused",
        "object1": "oVulkar",
        "oTar03_bekcs0": "oBek", "oTar03_vulkcut0": "oVulkar",
        "oTar03_bekcs1": "oBek", "oTar03_vulkcut1": "oVulkar",
        "oTar03_bekcs2": "oBek", "oTar03_vulkcut2": "oVulkar",
    }
    if path.stem == "k_ptar_gangcs1a":
        locals_["oTar03_vulkcut0"] = "oSecondVulkar"
    body = caller_locals(rename_locals(replace(s[defs[-1][3]:].strip(), numbered | locals_)))
    return '#include "k_inc_utility"\n#include "k_inc_fakecombat"\n\n' + body + "\n"


def taris_party_movement(s, path, folder):
    """Restore the party movement shared by the Undercity gate and Davik's estate."""
    scene = (path.parent.name.lower().rsplit("_", 1)[-1], path.stem)
    shared = {
        ("m04aa", "k_ptar_opengate"): ("Db_PostString", "UT_SetPlotBooleanFlag", "TAR_MovePartyMember"),
        ("m08aa", "k_ptar_moveparty"): ("TAR_MovePartyMember",),
    }.get(scene)
    if not shared or "#include" in s or not (folder / "k_inc_tar_move.nss").is_file():
        return
    code = mask(s)
    defs = list(functions(code))
    names = {f"sub{i}": name for i, name in enumerate(shared, 1)}
    if not defs or defs[-1][0] != "main" or {f for f, *_ in defs[:-1]} != names.keys():
        return
    move = next(body for f, _, body, _ in defs if names.get(f) == "TAR_MovePartyMember")
    if not all(call in move for call in ("SetCommandable(", "ClearAllActions(", "ActionMoveToObject(")):
        return
    includes = ["k_inc_tar_move"]
    if len(shared) > 1:
        names.update(intGLOB_1="SW_PLOT_BOOLEAN_01")
        includes = ["k_inc_utility", "k_inc_debug", *includes]
        locals_ = {"oTar04_maingate": "oMainGate", "oHendarsfate": "oHendar",
                   "oOutcastMan046": "oOutcast"}
    else:
        locals_ = {"int1": "nCompanion", "oNPC": "oCompanion"}
    body = caller_locals(rename_locals(replace(s[defs[-1][3]:].strip(), names | locals_)))
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def korriban_valley_scene(s, path, folder):
    """Restore the Valley's academy flags, return route and spawn helpers."""
    include = "k_inc_kor36"
    if (
        not path.parent.name.lower().endswith("korr_m36aa")
        or "#include" in s
        or not (folder / (include + ".nss")).is_file()
        or "int intGLOB_27 = 0;" not in s
    ):
        return
    saved = ("GetAcademyTriggerFiredLocal", "UT_GetPlotBooleanFlag")
    spawn = "SpawnValleyCreature"
    mark = "SetAcademyTriggerFiredLocal"
    routes = {
        "k_pkor_2ndchal01": ("GetTestState",),
        "k_pkor_cantina": ("GetDakLeaveGlobal",),
        "k_pkor_dakleave": ("SetDakLeaveGlobal", "LeaveForSithAcademy"),
        "k_pkor_guard01": ("GetYuthuraState1", "GetJoinSith"),
        "k_pkor_lashleave": ("LeaveForSithAcademy",),
        "k_pkor_sithally": ("GetYuthuraState1",),
        "k_pkor_sithenemy": ("GetYuthuraState1",),
        "k_pkor_tddfcell": ("SetKnowsDFCellGlobal",),
        "k_pkor_endacadem": (*saved, spawn, mark, "UT_SetPlotBooleanFlag"),
        "k_pkor_init_end": (
            *saved, mark, "UT_SetPlotBooleanFlag", "UT_NPC_InitConversation",
            "UT_RestorePartyToOneHealth",
        ),
        "k_pkor_shywyrm": (
            "SpawnShyrackEncounter", "UT_GetPlotBooleanFlag", "UT_SetPlotBooleanFlag",
            "Db_PostString", spawn,
        ),
    }
    symbols = routes.get(path.stem)
    if not symbols:
        return
    code = mask(s)
    defs = {f: s[pos:code.index("{", pos) + len(body) + 2].strip()
            for f, _, body, pos in functions(code)}
    entry = defs.get("main") or defs.get("StartingConditional")
    names = {f"sub{i}": name for i, name in enumerate(symbols, 1)}
    if not entry or defs.keys() - {"main", "StartingConditional"} != names.keys():
        return
    locals_ = {}
    local = []
    includes = [include]
    if "StartingConditional" in defs:
        locals_["int1"] = "bResult"
    if path.stem == "k_pkor_guard01":
        locals_["object3"] = "oSithPass"
    if path.stem in ("k_pkor_endacadem", "k_pkor_init_end", "k_pkor_shywyrm"):
        locals_["oNPC"] = "oLeader"
    if path.stem == "k_pkor_endacadem":
        locals_.update(location1="lFirstSith", location3="lSecondSith", location5="lThirdSith")
    if path.stem == "k_pkor_shywyrm":
        includes.insert(0, "k_inc_debug")
        local.append(defs["sub1"])
        locals_.update({
            "intGLOB_1": "SW_PLOT_BOOLEAN_01",
            "stringParam1": "sEncounterResRef", "stringParam2": "sFirstWaypoint",
            "stringParam3": "sSecondWaypoint", "object5": "oFirstWaypoint",
            "object7": "oSecondWaypoint", "location1": "lFirstSpawn", "location3": "lSecondSpawn",
        })
    body = caller_locals(rename_locals(replace("\n\n".join([*local, entry]), names | locals_)))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return "".join(f'#include "{name}"\n' for name in includes) + "\n" + body + "\n"


def endar_scene(s, path, folder):
    """Restore shipped helpers used by Endar Spire tutorial scenes."""
    include = folder / "k_inc_end.nss"
    if (
        not path.parent.name.lower().endswith(("end_m01aa", "end_m01ab"))
        or "#include" in s
        or not include.is_file()
    ):
        return
    code = mask(s)
    parsed = list(functions(code))
    if not parsed or parsed[-1][0] not in ("main", "StartingConditional"):
        return
    prefix = s[:parsed[0][3]]
    if '"end_trask"' not in prefix or not re.search(r"\bintGLOB_175 = 31;", prefix):
        return
    header = include.read_text("latin1")
    declarations = GLOBAL.findall(mask(header.split("object GetTrask();", 1)[0]))
    actual = [(n, value) for n, value in GLOBAL.findall(mask(prefix))
              if n.startswith("intGLOB_") and int(n.removeprefix("intGLOB_")) > 144]
    if len(actual) != len(declarations) or [v for _, v in actual] != [v for _, v in declarations]:
        return
    names = {old: new for (old, _), (new, _) in zip(actual, declarations)}
    names.update(intGLOB_21="HOSTILE_RETREAT", intGLOB_130="SW_FLAG_AI_OFF")
    main = s[parsed[-1][3]:].strip()
    aliases, retained = {}, {}
    for f, sig, body, start in parsed[:-1]:
        offset = code.index("{", start) + 1
        raw = s[offset:offset + len(body)]
        calls = tuple(CALL.findall(body))
        if sig == ("object", ()) and re.fullmatch(
            r"\s*return\s+GetObjectByTag\(stringGLOB_1,\s*0\);\s*", raw
        ):
            aliases[f] = "GetTrask"
        elif sig == ("int", ()) and re.fullmatch(
            r'\s*return\s+GetGlobalNumber\("END_TRASK_DLG"\);\s*', raw
        ):
            aliases[f] = "GetTraskState"
        elif sig == ("void", ("int",)) and re.fullmatch(
            r'\s*SetGlobalNumber\("END_TRASK_DLG",\s*intParam1\);\s*', raw
        ):
            aliases[f] = "SetTraskState"
        elif sig == ("void", ("int", "int")) and re.fullmatch(
            r"\s*SetLocalBoolean\(OBJECT_SELF,\s*intParam1,\s*intParam2\);\s*", raw
        ):
            aliases[f] = "GN_SetSpawnInCondition"
        elif sig == ("void", ("float",)) and calls == (
            "ActionPauseConversation", "DelayCommand", "ActionResumeConversation",
        ) and re.search(r"\bDelayCommand\(floatParam1,\s*ActionResumeConversation\(\)\);", raw):
            aliases[f] = "UT_ActionPauseConversation"
        elif sig == ("void", ("object", "int", "int")) and "GiveXPToCreature(" in body and "SetLocalBoolean(" in body:
            aliases[f] = "UT_SetPlotBooleanFlag"
        elif sig == ("int", ("object", "int")) and "GetLocalBoolean(" in body and "GetIsObjectValid(" in body:
            aliases[f] = "UT_GetPlotBooleanFlag"
        elif sig == ("int", ()) and re.search(r"\bsub\d+\(OBJECT_SELF, intGLOB_10, 1\);", raw):
            aliases[f] = "HasNeverTriggered"
        elif sig == ("void", ("int",)) and re.search(r"\bsub\d+\(sub\d+\(\), intGLOB_3, intParam1\);", raw):
            aliases[f] = "SetTraskWillInitiate"
        elif sig == ("object", ("int",)) and '"end01_sceneobj0"' in raw:
            aliases[f] = "GetCutsceneObject"
        elif sig == ("void", ()) and re.fullmatch(r"\s*RemovePartyMember\(0\);\s*", body):
            aliases[f] = "RemoveTraskFromParty"
            retained[f] = s[start:offset + len(body) + 1].strip()
        elif sig == ("void", ("string", "int", "int", "float")) and not body.strip():
            aliases[f] = "PrintDebugMessage"
            retained[f] = replace(s[start:offset + len(body) + 1].strip(), {
                "stringParam1": "sText", "intParam2": "nX", "intParam3": "nY", "floatParam4": "fDuration",
            })
        elif sig == ("void", ()) and re.search(
            r"\bNoClicksFor\(0\.5\);\s*DelayCommand\(0\.1, SignalEvent\(\w+, EventUserDefined\(50\)\)\);", raw
        ):
            aliases[f] = "TalkTrask"
        elif sig == ("void", ("string",)) and '"wp_homebase"' in raw and "GetCommandable(" in body:
            aliases[f] = "UT_ReturnToBase"
        elif sig == ("void", ("object", "object", "object")) and calls.count("GetFacing") == 3:
            aliases[f] = "UT_TeleportWholeParty"
        elif sig == ("void", ("object", "location")) and "ActionJumpToLocation(" in body:
            aliases[f] = "UT_TeleportPartyMember"
        elif sig == ("void", ()) and "EffectResurrection(" in body and "GetPartyMemberByIndex(" in body:
            aliases[f] = "UT_RestorePartyToOneHealth"
    if len(aliases) != len(parsed) - 1:
        return
    locals_ = {
        "k_pend_cut03": {"oEnd_droid03": "oDroid"},
        "k_pend_cut1_end": {
            "object1": "oTrask", "oEnd_sith2": "oSith2", "oEnd_sith3": "oSith3",
            "oNPC": "oPartyLeader",
        },
        "throw": {"object1": "oTrask", "string1": "sDebug"},
        "k_pend_screenchg": {"int1": "nTraskState", "int3": "nScreen", "object3": "oTrask"},
        "k_pend_room3_01": {"object1": "oTrask", "int11": "nTraskMaxHP"},
        "k_pend_ud_cut1a": {
            "string3": "sSith2", "string4": "sSith3", "string5": "sSoldier1",
            "string6": "sSoldier2", "int3": "nCamera", "object5": "oTrask",
            "int10": "nTraskMaxHP",
        },
        "k_pend_room5_01": {"int3": "nRoomDead"},
        "k_pend_jump": {
            "object5": "oTrask", "location1": "lPCJump", "location3": "lTraskJump",
            "oNearestEnd_door10_cut2": "oCutsceneDoor",
        },
    }.get(path.stem, {})
    body = "\n\n".join([*retained.values(), main])
    main = caller_locals(rename_locals(replace(body, names | aliases | locals_)))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(main)):
        return
    return '#include "k_inc_end"\n\n' + main + "\n"


def endar_door_feedback(s, path, folder):
    """Reattach the three door barks shared by the Starboard Section scripts."""
    if not path.parent.name.lower().endswith("end_m01ab"):
        return
    include = "k_inc_end_bark"
    if not (folder / (include + ".nss")).is_file() or "#include" in s:
        return
    declarations = [
        ("intGLOB_1", "32220"), ("intGLOB_2", "10235"), ("intGLOB_3", "10236"),
    ]
    code = mask(s)
    if GLOBAL.findall(code) != declarations:
        return
    parsed = list(functions(code))
    if len(parsed) != 1 or parsed[0][0] != "main" or "BarkString(" not in parsed[0][2]:
        return
    names = {
        "intGLOB_1": "END_DOOR_DAMAGED",
        "intGLOB_2": "END_DOOR_ACCESS_CODE_REQUIRED",
        "intGLOB_3": "END_DOOR_HOSTILES_NEARBY",
    }
    main = replace(s[parsed[0][3]:].strip(), names)
    return f'#include "{include}"\n\n' + main + "\n"


def academy_entrance(s, path, folder):
    """Recover the shared Mekel and Belaya routines at the Academy entrance."""
    if not path.parent.name.lower().endswith("korr_m33ab") or "#include" in s:
        return
    flags = ("GetMekelFightFailedLocal", "UT_GetPlotBooleanFlag")
    belaya = (
        "GetBelayaTriggerFiredLocal", "UT_GetPlotBooleanFlag",
        "SetBelayaTriggerFiredLocal", "UT_SetPlotBooleanFlag",
    )
    maps = {
        "k33_acg_mdlknwn": ("SetMedallionGlobal",),
        "k_pkor_tdyuthura": ("SetKnowsYuthuraGlobal",),
        "k33_mek_!tlkfght": ("GetMekelTalkedToLocal", "UT_GetTalkedToBooleanFlag"),
        "k33_mekel_tlkclb": ("GetMekelTalkedToLocal", "UT_GetTalkedToBooleanFlag"),
        "k33_mek_fghtfail": flags,
        "k33_mek_setfail": ("SetMekelFightFailedLocal", "UT_SetPlotBooleanFlag"),
        "k33_mek_talked": ("GetMekelRevealGlobal",),
        "k33_mekel_reveal": ("SetMekelRevealGlobal",),
        "k_pkor_doorstart": ("GetMekelRevealGlobal",),
        "k33_mek_tlkfight": ("MarkMekelTalkedTo", "UT_SetTalkedToBooleanFlag"),
        "k_pkor_init_bela": (
            *belaya,
            "UT_NPC_InitConversation", "UT_RestorePartyToOneHealth",
        ),
        "k_pkor_trgspnbly": (*belaya, "SpawnBelaya"),
    }
    names = maps.get(path.stem)
    if names is None:
        return
    includes = {
        "k33_acg_mdlknwn": ("k_inc_utility", "k_inc_kor33"),
        "k_pkor_tdyuthura": ("k_inc_utility", "k_inc_kor33"),
        "k33_mek_tlkfight": ("k_inc_utility",),
    }.get(path.stem, ("k_inc_kor33b",))
    if not all((folder / (inc + ".nss")).is_file() for inc in includes):
        return
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    entry = defs.get("main") or defs.get("StartingConditional")
    numbered = {f"sub{i}": name for i, name in enumerate(names, 1)}
    if not entry or set(defs) - {"main", "StartingConditional"} != numbered.keys():
        return
    local_helpers = {"k33_mek_tlkfight": "sub1", "k_pkor_trgspnbly": "sub5"}
    local = local_helpers.get(path.stem)
    retained = [defs[local]] if local else []
    locals_ = {"int1": "bResult"} if "StartingConditional" in defs else {}
    if path.stem == "k_pkor_trgspnbly":
        locals_.update({
            "location1": "lBelayaSpawn", "intParam1": "nObjectType",
            "stringParam2": "sResRef", "locationParam3": "lSpawn",
            "object1": "oBelaya",
        })
    if path.stem in ("k_pkor_trgspnbly", "k_pkor_init_bela"):
        locals_["oNPC"] = "oLeader"
    body = caller_locals(rename_locals(
        replace("\n\n".join([*retained, entry]), numbered | locals_)
    ))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + body + "\n"


def academy_entrance_combat(s, path, folder):
    """Restore the earlier combat include used when Mekel attacks the guard."""
    includes = ("k_inc_debug", "k_inc_gen_early", "k_inc_utility")
    if (
        not path.parent.name.lower().endswith("korr_m33ab")
        or path.stem != "k33_mek_attackgu"
        or "#include" in s
        or "int intGLOB_138 = 1100;" not in s
        or not all((folder / (inc + ".nss")).is_file() for inc in includes)
    ):
        return
    code = mask(s)
    defs = {name: (body, start) for name, _, body, start in functions(code)}
    if not {"main", "sub1", "sub2", "sub3"} <= defs.keys():
        return
    body, start = defs["main"]
    main = s[start:code.index("{", start) + len(body) + 2].strip()
    combat, start = defs["sub3"]
    combat_source = s[start:code.index("{", start) + len(combat) + 2]
    if '"k33_academyguard"' not in main or "START DETERMINE COMBAT ROUND" not in combat_source:
        return
    names = {
        "sub1": "UT_SetPlotBooleanFlag", "sub2": "Db_PostString",
        "sub3": "GN_DetermineCombatRound", "intGLOB_119": "SW_PLOT_BOOLEAN_02",
        "oK33_academyguard": "oAcademyGuard", "object3": "oPistol",
    }
    main = replace(main, names)
    main = main.replace("ChangeToStandardFaction(OBJECT_SELF, 2)",
                        "ChangeToStandardFaction(OBJECT_SELF, STANDARD_FACTION_FRIENDLY_1)")
    main = main.replace("ChangeToStandardFaction(oAcademyGuard, 4)",
                        "ChangeToStandardFaction(oAcademyGuard, STANDARD_FACTION_FRIENDLY_2)")
    main = main.replace("ActionEquipItem(oPistol, 4, 0)",
                        "ActionEquipItem(oPistol, INVENTORY_SLOT_RIGHTWEAPON, 0)")
    return "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + main + "\n"


def tomb_helpers(s, folder):
    """The tomb's debug strings preserve both names and the original library hint."""
    if not all(
        "k_inc_korriban: " + name + "() entered" in s
        for name in ("QuestSuccess", "QuestFail")
    ):
        return
    journal = 'AddJournalQuestEntry("hidden_power", 40' in s
    inc = "k_inc_kor_jrnl" if journal else "k_inc_kor_quest"
    if not (folder / (inc + ".nss")).is_file():
        return
    code = mask(s)
    names = {"intGLOB_149": "HOSTILE_RETREAT"}
    main = None
    for f, _, body, pos in functions(code):
        raw = s[pos : code.index("{", pos) + len(body) + 2]
        if f == "main":
            main = raw.strip()
        elif "QuestSuccess() entered" in raw:
            names[f] = "QuestSuccess"
        elif "QuestFail() entered" in raw:
            names[f] = "QuestFail"
        elif '"wp_homebase"' in raw and "CancelCombat(" in body:
            names[f] = "UT_ReturnToBase"
    if not main:
        return
    main = rename_locals(replace(main, names))
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(main)):
        return
    includes = []
    if '#include "k_inc_ai_old"' in s:
        includes.append("k_inc_ai_old")
    elif "intGLOB_155" in code:
        includes.append("k_inc_generic")
    includes.extend(["k_inc_utility", inc])
    return "".join('#include "' + i + '"\n' for i in includes) + "\n" + main + "\n"


class Library:
    def __init__(self, folder):
        self.files = {
            p.stem: mask(p.read_text("latin1"))
            for p in sorted(folder.glob("k_inc_*.nss"))
        }
        self.defs = {n: list(functions(s)) for n, s in self.files.items()}
        self.names = {f for fs in self.defs.values() for f, *_ in fs}
        self.headers = {}
        self.raw = {}
        for inc, fs in self.defs.items():
            text = (folder / (inc + ".nss")).read_text("latin1")
            self.headers[inc] = text
            self.raw[inc] = {
                f: text[start : start + len(body) + text[start:].index("{") + 1]
                for f, _, body, start in fs
            }
        self.index = defaultdict(list)
        for inc, fs in self.defs.items():
            if inc.endswith(("_early", "_mid")) or inc in (
                "k_inc_gen_base",
                "k_inc_tres_old",
                "k_inc_tat_old",
                "k_inc_man_old",
                "k_inc_land_old",
                "k_inc_tusken",
                "k_inc_map_old",
                "k_inc_util_old",
                "k_inc_plot_old",
            ):
                continue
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
        self.generic_scalars = [name for name in generic_names if name is not None]
        initializer_values = dict(
            pair
            for inc in ("gensupport", "walkways", "drop", "generic")
            for pair in GLOBAL.findall(self.files.get("k_inc_" + inc, ""))
        )
        self.generic_scalar_values = [
            initializer_values.get(name) for name in self.generic_scalars
        ]
        self.events = GLOBAL.findall(self.files.get("k_inc_switch", ""))

    def narrow(self, hits, body, mapping, path, source):
        """Disambiguate matching call sequences with preserved arguments and area notes."""
        if len(hits) < 2:
            return hits
        slots = {
            mapping[k] for k in re.findall(r"\bintGLOB_\d+\b", body) if k in mapping
        }
        faction = re.search(r"ChangeToStandardFaction\(\w+, (\d+)\)", body)
        if faction:
            name = {
                "1": "HOSTILE_1",
                "2": "FRIENDLY_1",
                "4": "FRIENDLY_2",
                "5": "NEUTRAL",
            }.get(faction[1])
            if name:
                slots.add("STANDARD_FACTION_" + name)
        if slots:
            matches = [
                (inc, f)
                for inc, f in hits
                if slots <= set(re.findall(r"\b\w+\b", mask(self.raw[inc][f])))
            ]
            if matches:
                hits = matches
        if len(hits) < 2:
            return hits
        if len(slots) == 1:
            owner = kashyyyk_plot_owner(path, next(iter(slots)), body)
            if ("k_inc_kas", owner) in hits:
                return [("k_inc_kas", owner)]
        # A local boolean belongs to an area or to a particular object.
        if any(name.startswith("SW_PLOT_BOOLEAN_") for name in slots):
            target = "GetArea(" if "GetArea(" in body else "OBJECT_SELF"
            matches = [
                (inc, f)
                for inc, f in hits
                if target in mask(self.raw[inc][f])
                and ("GetArea(" in body) == ("GetArea(" in mask(self.raw[inc][f]))
            ]
            if matches:
                hits = matches
            # Identical Bantha and Griff callers were copied between areas.
            # Their resource names and debug strings distinguish reused flags.
            stem = path.stem.lower()
            preferred = None
            if "banth" in stem or "komad" in stem:
                if "GetArea(" in body:
                    preferred = (
                        {
                            "SW_PLOT_BOOLEAN_05": "BanthaLured",
                            "SW_PLOT_BOOLEAN_06": "KomadReady",
                        }.get(next(iter(slots)))
                        if len(slots) == 1
                        else None
                    )
            if "griff" in stem and "SW_PLOT_BOOLEAN_01" in slots:
                if "Griff Spawn = " in source:
                    preferred = "GriffSpawn"
                elif "grifftlkm" in stem or "griffmiss" in stem:
                    preferred = "GriffSawMission"
            if preferred:
                specific = [(inc, f) for inc, f in hits if f[3:] == preferred + "Local"]
                if len(specific) == 1:
                    return specific
            area = re.match(r"m(\d\d[a-z]{2})_", path.parent.name.lower())
            if area:
                marked = [
                    (inc, f)
                    for inc, f in hits
                    if re.search(r"\b\w+_m?" + area[1] + r"\b", self.raw[inc][f], re.I)
                ]
                if marked:
                    hits = marked
            if len(hits) > 1:
                # Only accept a unique owner token from a documented area.
                tokens = set(re.findall(r"[a-z]{4,}", path.stem.lower().split("_")[-1]))
                owners = []
                for inc, f in hits:
                    words = re.findall(r"\b[a-z]{4,}\b", self.raw[inc][f].lower())
                    if any(
                        word in token
                        for word in words
                        for token in tokens
                        if word
                        not in ("area", "this", "uses", "local", "with", "from", "that")
                    ):
                        owners.append((inc, f))
                if len(owners) == 1:
                    hits = owners
        return hits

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
                171: (
                    ["k_inc_debug", "k_inc_treas_k2"] + generic
                    if globals[0][1] == "0"
                    else generic + ["k_inc_debug", "k_inc_treas_k2"]
                ),
                117: generic,
                144: utility + generic if globals[0][1] == "0" else generic + utility,
                151: ["k_inc_tat"],
                156: ["k_inc_dan"],
                175: ["k_inc_end"],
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
        # A 30-slot event table followed by the TSL combat globals has
        # the same length as the K1 Manaan layout. Compare every event value.
        event_prefix = (
            n == 158
            and len(self.events) == 30
            and [v for _, v in globals[:30]] == [v for _, v in self.events]
        )
        if event_prefix:
            roots = ["k_inc_switch", "k_inc_generic"]
        if events:
            roots = ["k_inc_switch"]
        if roots is None or any(root not in self.files for root in roots):
            return
        mapping = {}
        if n in (156, 175):
            # String globals are numbered independently from the combat record.
            raw = self.headers[roots[0]]
            strings = re.findall(r'(?m)^string\s+(\w+)\s*=\s*("[^"\n]*")\s*;', raw)
            actual = re.findall(
                r'(?m)^[ \t]*string\s+(stringGLOB_\d+)\s*=\s*("[^"\n]*")\s*;',
                s[: entry[2]],
            )
            if not strings or [v for _, v in actual] != [v for _, v in strings]:
                return
            mapping.update({a: b for (a, _), (b, _) in zip(actual, strings)})
        if n:
            generic_names, util_names = self.layouts
            scalar_first = False
            if n in (117, 144):
                # Flat sources can list the integer declarations before the
                # combat record fields. Align the full scalar initializer run.
                start = 27 if n == 144 and globals[0][1] == "0" else 0
                scalar_count = len(self.generic_scalars)
                scalar_values = [v for _, v in globals[start : start + scalar_count]]
                scalar_first = (
                    len(globals) == n - 9 and scalar_values == self.generic_scalar_values
                )
                if scalar_first:
                    generic_names = self.generic_scalars
            names = (
                util_names + generic_names
                if globals[0][1] == "0"
                else generic_names + util_names
            )
            if scalar_first and n == 117:
                names = generic_names
            if n == 171 and globals[0][1] == "0":
                # Treasure pulls in utility and the crystal globals before AI.
                names = util_names + [None] * (43 - len(util_names)) + generic_names
            if events:
                names = [k for k, _ in self.events]
            if event_prefix:
                names = [k for k, _ in self.events] + generic_names
            elif n in (151, 156, 158, 175):
                names += [k for k, v in GLOBAL.findall(self.files[roots[0]])]
            for i, name in enumerate(names[:n], 1):
                if name:
                    source_name = globals[i - 1][0] if scalar_first else "intGLOB_" + str(i)
                    mapping[source_name] = name
        used = set()
        for f in CALL.findall(entry[1]):
            if not re.fullmatch("sub[0-9]+", f):
                continue
            if f not in fs:
                return
            sig, body, _ = fs[f]
            hits = self.index[signature(sig, body, fs)]
            if n == 27 and path.parent.name.lower().endswith("korr_m33aa"):
                owner = next(
                    (
                        name
                        for prefix, name in (
                            ("k_pkor_talkmech", "Mechanic"),
                            ("k_pkor_talkport", "PortAuthority"),
                        )
                        if path.stem.lower().startswith(prefix)
                    ),
                    None,
                )
                if owner:
                    preferred = "Get" if sig[0] == "int" else "Set"
                    hit = ("k_inc_kor33", preferred + owner + "TalkedToLocal")
                    if hit in hits:
                        hits = [hit]
            if path.parent.name.lower().endswith("tar_m03ae") and n in (27, 144):
                if len(hits) > 1:
                    taris = [
                        (inc, name)
                        for inc, name in hits
                        if inc == "k_inc_tar"
                        and name in ("TAR_PlotMoveObject", "TAR_MarkForCleanup")
                    ]
                    if taris:
                        hits = taris
                spawn_flag = ("k_inc_walkways", "GN_SetSpawnInCondition")
                if (
                    "k_inc_generic" in roots
                    and spawn_flag in hits
                    and re.fullmatch(
                        r"\s*SetLocalBoolean\(OBJECT_SELF, \w+, \w+\);\s*", body
                    )
                ):
                    hits = [spawn_flag]
            if (
                n == 27
                and path.parent.name.lower().endswith("sta_m45ac")
                and "GetSkillRank(" in code
                and ("k_inc_debug", "Db_MyPrintString") in hits
            ):
                hits = [("k_inc_debug", "Db_MyPrintString")]
            if n == 151 and len(hits) > 1:
                preferred = area_plot_name(path, body, sig)
                if "intGLOB_26" in body and sig == ("void", ("object",)):
                    preferred = "UT_LightMed"
                if preferred:
                    hits = [(i, h) for i, h in hits if h == preferred]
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
                    and n in (27, 144, 151, 156, 158, 175)
                    or i[6:] in Path(path).parent.name.lower().split("_")
                ]
            hits = self.narrow(hits, body, mapping, Path(path), s)
            if len(hits) != 1:
                return
            inc, name = hits[0]
            mapping[f] = name
            used.add(inc)
        covered = set(roots)
        if n in (144, 151, 156, 158, 175):
            covered.update(utility + generic)
        if "k_inc_treas_k2" in covered:
            covered.update(["k_inc_q_crystal", "k_inc_utility", "k_inc_treasure"])
        if "k_inc_generic" in covered:
            covered.update(["k_inc_gensupport", "k_inc_walkways", "k_inc_drop"])
        roots = roots + sorted(used - covered)
        # A module helper can already import the immediately preceding
        # header. Keep the initialization order when dropping that duplicate.
        if len(roots) >= 2 and roots[-1] in used:
            first_line = self.headers[roots[-1]].lstrip().splitlines()[0]
            if first_line == f'#include "{roots[-2]}"':
                del roots[-2]
        if "k_inc_tar" in roots and path.parent.name.lower().endswith("tar_m03ae"):
            if roots[0] == "k_inc_utility":
                roots = ["k_inc_tar"] + [
                    inc for inc in roots if inc not in {"k_inc_tar", "k_inc_utility"}
                ]
            roots = [inc for inc in roots if inc != "k_inc_debug"]
        if "k_inc_utility" in roots and any(
            i in roots for i in ("k_inc_tar", "k_inc_lev", "k_inc_kas", "k_inc_unk")
        ):
            roots.remove("k_inc_utility")
        # Both area headers load utility before generic. A separate generic
        # prefix reverses their globals, even when the NCS length is unchanged.
        if (
            n == 144
            and globals[0][1] == "0"
            and set(roots) & {"k_inc_kas", "k_inc_unk"}
        ):
            roots = [inc for inc in roots if inc != "k_inc_generic"]
        if "k_inc_unk" in roots:
            roots = [inc for inc in roots if inc != "k_inc_debug"]
        if (
            n == 158
            and "k_inc_man_old" in self.files
            and [dict(globals).get(f"intGLOB_{i}") for i in range(152, 156)]
            == ["2382", "2325", "2250", "2248"]
        ):
            roots = ["k_inc_man_old" if inc == "k_inc_man" else inc for inc in roots]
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
        if (
            n == 151
            and [v for _, v in globals[-3:]] == ["2390", "2329", "2251"]
            and "k_inc_tat_old" in self.files
        ):
            roots = ["k_inc_tat_old" if inc == "k_inc_tat" else inc for inc in roots]
            out = re.sub(r"(?m)^ (?=\})", "", out)
        if "k_inc_circle" in used:
            if "CircleCommon(" in out:
                out = replace(out, {"object3": "oOpponent"})
            if "sith_ass_405" in out and "sith_ass_406" in out:
                out = replace(
                    out,
                    {
                        "int6": "nAssassins405",
                        "int7": "nAssassins406",
                        "string3": "sSpawn405",
                        "string5": "sSpawn406",
                        "float1": "fDelay",
                    },
                )
            if "GetTag(OBJECT_SELF)" in out:
                out = replace(out, {"string2": "sTag"})
        out = rename_locals(out)
        return "".join('#include "' + i + '"\n' for i in roots) + "\n" + out + "\n"


# Common spellings in K1's shipped scripts.bif source, grouped by initializer.
NAMES = {
    "GetItemActivator": "oActivator",
    "GetListenPatternNumber": "nPattern",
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
    """Restore the scope of facing vectors in flat switch cases."""
    if not s.startswith("// Byte code does not match") or "switch" not in s:
        return None
    code = mask(s)
    if len(re.findall(r"\bvoid\s+main\s*\(", code)) != 1:
        return None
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
        found.append((case.start(2), case.end(2), block))
    if not found:
        return None
    for start, end, block in reversed(found):
        s = s[:start] + block + s[end:]
    return (
        replace(
            s.split("\n", 1)[1].lstrip("\n"),
            {
                "effect1": "eSlow",
                "struct4": "vSionFacing",
            },
        )
        if '"WP_sion_left"' in s
        else s.split("\n", 1)[1].lstrip("\n")
    )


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


def utility_initializers():
    """Encode all 27 K1 utility initializers."""
    code = bytearray()
    for value in [*range(20), 1100, -6, -5, -4, -2, -1, 0]:
        # RSADDI, CONSTI, optional NEGI, CPDOWNSP and MOVSP.
        code.extend(b"\x02\x03\x04\x03" + abs(value).to_bytes(4, "big"))
        if value < 0:
            code.extend(b"\x19\x03")
        code.extend(bytes.fromhex("01 01 ff ff ff f8 00 04 1b 00 ff ff ff fc"))
    return bytes(code)


def utility_prefix(reference):
    code = utility_initializers() + b"\x2a\x00"
    return any(reference.startswith(code, offset) for offset in (21, 23))


def restore_flattened_utility(s, folder, reference):
    """Map a complete flattened utility table back to shipped declarations."""
    library = folder / "k_inc_utility.nss"
    if "#include" in s or not utility_prefix(reference) or not library.is_file():
        return
    code = mask(s)
    first_function = next(functions(code), None)
    if not first_function:
        return
    globals_ = list(GLOBAL.finditer(code[:first_function[3]]))
    names = list(GLOBAL.finditer(mask(library.read_text("latin1"))))[:27]
    if len(globals_) != len(names) or len(names) != 27:
        return
    for i, (flat, stock) in enumerate(zip(globals_, names), 1):
        if flat[1] != f"intGLOB_{i}" or flat[2] != stock[2]:
            return
    end = globals_[-1].end()
    if GLOBAL.sub("", code[:end]).strip():
        return
    binding = {flat[1]: stock[1] for flat, stock in zip(globals_, names)}
    body = replace(s[end:].lstrip(), binding)
    if re.search(r"\b\w+GLOB_\d+\b", mask(body)):
        return
    return '#include "k_inc_utility"\n\n' + body


def recover_tsl_scene_helpers(s, path, folder):
    """Restore shipped Nar Shaddaa and Peragus scene helpers."""
    stem = path.stem
    area = path.parent.name[:6]
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    main = defs.get("main", "")
    if not main:
        return
    if area == "303NAR" and stem in {"a_hanharrconv", "a_miraconv"}:
        if '#include "k_inc_utility"' in s and "GetGoodEvilValue(GetPCSpeaker())" in defs.get("sub3", ""):
            return '#include "k_inc_utility"\n\n' + replace(main, {"sub1": "IsDark"}) + "\n"
    if area == "301NAR" and stem == "k_301_heartbeat":
        party = folder / "k_inc_glob_party.nss"
        if "#include" in s or not party.is_file() or '"WP_gspawn_"' not in defs.get("sub3", ""):
            return
        kept = "\n\n".join((defs["sub2"], defs["sub1"], main))
        names = {
            "sub1": "IsPartyInCombat", "sub2": "StartVisquisCall",
            "sub3": "SpawnIndividualPartyMember", "int1": "nMember",
        }
        return '#include "k_inc_glob_party"\n\n' + replace(kept, names) + "\n"
    if area != "101PER" or "#include" in s:
        return
    local = {
        "a_106perjump": ("TravelToHangarBay", {"effect1": "efParalyze", "oNPC": "oLeader"}),
        "a_hatchopen": ("RemoveT3FromParty", {}),
        "a_kreia_med": ("PlayKreiaMeditation", {}),
        "a_kreiaspch1": ("StartKreiaSpeech", {"oWP_player_speech": "oPlayerWaypoint"}),
        "a_transformpc": ("RestorePlayerCharacter", {}),
    }.get(stem)
    if local and defs.keys() == {"sub1", "main"}:
        name, bindings = local
        out = replace(defs["sub1"] + "\n\n" + main, {"sub1": name, **bindings})
        for numeric, symbolic in (
            ("AddAvailableNPCByObject(8,", "AddAvailableNPCByObject(NPC_T3_M4,"),
            ("RemoveAvailableNPC(8)", "RemoveAvailableNPC(NPC_T3_M4)"),
            ("SetNPCSelectability(8,", "SetNPCSelectability(NPC_T3_M4,"),
            ("SwitchPlayerCharacter(0xFFFFFFFF)", "SwitchPlayerCharacter(NPC_PLAYER)"),
        ):
            out = out.replace(numeric, symbolic)
        return out + "\n"
    if not (folder / "k_inc_generic.nss").is_file():
        return
    generic = '#include "k_inc_generic"\n\n'
    if stem == "k_fm_spawn_cust" and '"G_PC_LEVEL"' in main and "intGLOB_90" in main:
        names = {
            "sub1": "GN_SetSpawnInCondition", "sub2": "GN_SetDayNightPresence",
            "sub3": "GN_SetListeningPatterns", "sub6": "GN_WalkWayPoints",
            "sub10": "GN_SetHealThreshold", "sub11": "GN_SetHealPercentage",
            "intGLOB_90": "SW_FLAG_EVENT_ON_COMBAT_ROUND_END",
            "intGLOB_84": "AMBIENT_PRESENCE_ALWAYS_PRESENT",
            "nGlobal": "nPCLevel", "int3": "nHealThreshold",
        }
        if not all((folder / f"{name}.nss").is_file() for name in ("k_inc_utility", "k_inc_treasure")):
            return
        includes = '#include "k_inc_generic"\n#include "k_inc_utility"\n#include "k_inc_treasure"\n\n'
        return includes + replace(main, names) + "\n"
    if stem == "k_hk50_user" and "intGLOB_114" in main and "EffectDeath(" in defs.get("sub2", ""):
        detonate = replace(defs["sub2"], {
            "sub2": "DetonateHK50", "objectParam1": "oDroid", "location1": "lDroid",
            "int1": "nReflexDC", "int2": "nUnused", "int3": "nDamage", "int4": "nDemolitions",
            "float1": "fRadius", "oShapeObject": "oTarget",
        })
        main = replace(main, {"sub1": "GN_SetSpawnInCondition", "sub2": "DetonateHK50",
                              "intGLOB_114": "SW_FLAG_AI_OFF", "int1": "nUserEvent"})
        return generic + detonate + "\n\n" + main + "\n"


def restore_palace_execution(s, path, folder):
    """Recover the execution helper shared by two Royal Palace callers."""
    if path.parent.name != "506OND_Onderon_Royal_Palace" or "#include" in s:
        return
    if not (folder / "k_inc_exec.nss").is_file():
        return
    helpers = {
        "a_execution": ("sub2", "sub1"),
        "a_throne_cs": ("sub9", "sub8"),
    }.get(path.stem)
    if not helpers:
        return

    perform, queue = helpers
    code = mask(s)
    definitions = {
        name: (signature, body, start, code.index("{", start) + len(body) + 2)
        for name, signature, body, start in functions(code)
    }
    attack = definitions.get(perform)
    schedule = definitions.get(queue)
    if (
        not attack or not schedule
        or attack[0] != ("void", ("object", "talent", "int"))
        or schedule[0] != ("void", ("object", "object", "talent", "int"))
        or "EffectAssuredHit()" not in attack[1]
        or f"ActionDoCommand({perform}(" not in schedule[1]
        or code[attack[3]:schedule[2]].strip()
        or attack[3] > schedule[2]
    ):
        return

    prototypes = s.find("// Prototypes\n")
    if prototypes < 0 or prototypes >= attack[2]:
        return
    source = s[prototypes:attack[2]].rstrip() + "\n\n" + s[schedule[3]:].lstrip()
    source = re.sub(rf"(?m)^void (?:{perform}|{queue})\([^\n]*\);\n", "", source)
    includes = '#include "k_inc_exec"\n\n'
    names = {perform: "PerformExecution", queue: "QueueExecution", "nParam1": "nScene"}
    if path.stem == "a_execution":
        source = source.removeprefix("// Prototypes\n").lstrip()
        names.update({
            "int3": "nSoldier", "int4": "nSoldier", "object13": "oVaklu",
            "object15": "oKadron", "object17": "oSoldier",
            "oRo_sold_gunThrone": "oSoldier",
        })
    else:
        if (
            not (folder / "k_inc_generic.nss").is_file()
            or "intGLOB_114 = 87;" not in code[:prototypes]
            or set(re.findall(r"\b\w+GLOB_\d+\b", mask(source))) != {"intGLOB_114"}
        ):
            return
        includes = '#include "k_inc_generic"\n' + includes
        names.update({
            "sub7": "GetThroneCombatVisual", "sub6": "StageHeavyTrooperCombat",
            "sub5": "StageRifleTrooperCombat", "sub4": "ChooseAttackAnimation",
            "sub3": "RollSceneAttackResult", "sub2": "QueueCombatExchange",
            "sub1": "SpawnThroneActor", "intGLOB_114": "SW_FLAG_AI_OFF",
            "nGlobal": "bSideWithVaklu",
            "int5": "nTrooper", "int6": "nTrooper", "int7": "nTrooper",
            "int8": "nTrooper", "int12": "nVisualEffect", "int14": "nLethalAttacks",
            "int15": "nTrooper", "int16": "nTrooper", "int17": "nTrooper",
            "int18": "nTrooper", "object19": "oRoyalRifleTrooper",
            "object23": "oVakluRifleTrooper", "object33": "oVakluReinforcement",
            "object37": "oRoyalReinforcement", "object47": "oFirstCompanion",
            "object49": "oSecondCompanion", "object55": "oPC",
            "object57": "oFirstCompanion", "object59": "oSecondCompanion",
            "object71": "oRoyalHeavyTrooper", "object75": "oVakluHeavyTrooper",
            "object77": "oVakluHeavyTrooper", "object78": "oVakluRifleTrooper",
            "object79": "oRoyalHeavyTrooper", "object80": "oRoyalRifleTrooper",
            "object85": "oVakluHeavyTrooper", "object86": "oVakluRifleTrooper",
            "object87": "oRoyalHeavyTrooper", "object88": "oRoyalRifleTrooper",
            "oVa_sold_hvyThrone": "oVakluHeavyTrooper",
            "oVa_sold_gunThrone": "oVakluRifleTrooper",
            "oRo_sold_hvyThrone": "oRoyalHeavyTrooper",
            "oRo_sold_gunThrone": "oRoyalRifleTrooper",
            "oVa_sold_gun002": "oVakluRifleTrooper",
            "oRo_sold_gun001": "oRoyalRifleTrooper",
            "oRo_sold_hvy001": "oRoyalHeavyTrooper",
            "oVa_speaker_004": "oVakluReinforcement",
        })

        # DeNCS reuses the same local names in different functions.
        troopers = {"intParam1": "nExchanges", "intParam2": "bSideWithVaklu", "int1": "nTrooper"}
        locals_by_function = {
            "sub7": {"int1": "nVisualEffect"},
            "sub6": troopers,
            "sub5": troopers,
            "sub4": {"intParam1": "bHeavyWeapon"},
            "sub3": {"int1": "nAttackResult"},
            "sub2": {
                "objectParam1": "oFirstCombatant", "objectParam2": "oSecondCombatant",
                "intParam3": "nExchanges", "intParam4": "bHeavyWeapon",
                "int1": "nExchange", "float1": "fDelay",
            },
            "sub1": {"stringParam1": "sTemplate", "intParam2": "nSpawnPoint", "string1": "sWaypoint"},
        }
        code = mask(source)
        for name, _, body, start in reversed(list(functions(code))):
            if name in locals_by_function:
                end = code.index("{", start) + len(body) + 2
                source = source[:start] + replace(source[start:end], locals_by_function[name]) + source[end:]
        for name, local_names in locals_by_function.items():
            source = re.sub(
                rf"(?m)^\w+ {name}\([^\n]*\);$",
                lambda match: replace(match[0], local_names),
                source,
            )
    return includes + replace(source, names)


def restore_manaan_worker_route(s, path, folder):
    """Restore the repeated waypoint getters used by the two kolto work crews."""
    source_name = re.fullmatch(r"k_pman_(kolr|kols)_d[12]", path.stem)
    if "#include" in s or not source_name or not path.parent.name.startswith("M26AC_"):
        return
    crew = source_name[1]
    include = f"k_inc_{crew}"
    if not (folder / f"{include}.nss").is_file():
        return
    waypoint = "wp_repkol_" if crew == "kolr" else "wp_sithkol_"
    if not all(f'GetObjectByTag("{waypoint}{suffix}", 0)' in s for suffix in ("start", "end")):
        return
    entry = s.find("void main() {")
    if entry < 0 or "GetUserDefinedEventNumber() == 100" not in s[entry:]:
        return
    main = replace(s[entry:], {"sub1": "GetKoltoStart", "sub2": "GetKoltoEnd"})
    return f'#include "{include}"\n\n' + main


def restore_manaan_calo_encounter(s, path, folder):
    """Preserve the local Calo and Bandon templates after the earlier Manaan include."""
    if (
        path.stem != "k_pman_enemy01" or not path.parent.name.startswith("M28AA_")
        or "#include" in s or 'intGLOB_152 = 3012;' not in s
        or 'stringGLOB_4 = "n_calonord";' not in s or 'stringGLOB_5 = "g_bandon";' not in s
        or not (folder / "k_inc_man_early.nss").is_file()
    ):
        return
    s = re.sub(r"(?m)^ ", "", s)
    start = s.find("void sub2(string stringParam1) {")
    if start < 0:
        return
    scene = replace(s[start:], {
        "sub1": "OpenEncounterDoor", "sub2": "SpawnEncounterAllies",
        "stringParam1": "sAttackerTemplate", "string1": "sFirstAllyTemplate",
        "string2": "sSecondAllyTemplate", "oMan28aa_door02": "oDoor",
        "stringGLOB_4": "CALO_TEMPLATE", "nGlobal": "nEncounterStage", "object1": "oCalo",
    })
    return (
        '#include "k_inc_man_early"\n\n'
        'string CALO_TEMPLATE = "n_calonord";\n'
        'string BANDON_TEMPLATE = "g_bandon";\n\n'
        + scene
    )


def restore_manaan_encounters(s, path, folder):
    """Restore calls sharing the earlier Manaan declaration block."""
    include = "k_inc_man_old" if path.stem in {"k_pman_persua_s2", "k_pman_swoop_y_1"} else "k_inc_man_early"
    race_time = 2382 if include == "k_inc_man_old" else 3012
    if (
        "#include" in s or f"intGLOB_152 = {race_time};" not in s
        or '"man27_visstm0"' not in s or '"man26_repdip"' not in s
        or not (folder / f"{include}.nss").is_file()
    ):
        return
    plot_getter = "GetManaanMainPlotVariable"
    configs = {
        "k_pman_persua_s2": ({
            "sub1": "SetPlayerPersuadedOnceLocal", "sub2": "UT_SetPlotBooleanFlag",
            "intParam1": "bValue",
        }, ("sub1",)),
        "k_pman_swoop_y_1": ({
            "sub1": "GetManaanRaceStateGlobal", "sub2": "GetPlayerPersuadedOnceLocal",
            "sub3": "UT_GetPlotBooleanFlag", "sub4": "SetPlayerPersuadedOnceLocal",
            "sub5": "UT_SetPlotBooleanFlag", "intParam1": "bValue",
        }, ("sub2", "sub4")),
        "k_pman_kolto03": ({"sub1": plot_getter}, ("sub1",)),
        "k_pman_kolto04": ({"sub1": plot_getter}, ("sub1",)),
        "k_pman_28b_area": ({"sub1": plot_getter}, ("sub1",)),
        "k_pkor_mikkolto": ({"sub1": plot_getter, "int1": "bResult"}, ("sub1",)),
        "k_pman_merc01": ({"sub1": "GN_DetermineCombatRound"}, ()),
        "k_pman_starmap05": ({"sub1": "GetStarMapOpenAnimation", "int1": "nUserEvent"}, ("sub1",)),
        "k_pman_safe01": ({
            "sub1": plot_getter, "sub2": "MarkSafeEncounterOnce",
            "sub3": "UT_GetPlotBooleanFlag", "sub4": "UT_SetPlotBooleanFlag",
        }, ("sub1", "sub2")),
        "k_pman_dthbyfish": ({"sub1": plot_getter, "sub2": "UT_NPC_InitConversation"}, ("sub1",)),
        "k_pman_roland03": ({
            "sub1": "UT_GetPlotBooleanFlag", "sub2": plot_getter, "sub3": "MarkRolandEncounterOnce",
            "sub4": "UT_SetPlotBooleanFlag", "sub5": "UT_NPC_InitConversation",
        }, ("sub2", "sub3")),
    }
    setup = configs.get(path.stem)
    if not setup:
        return
    if s.startswith("// Byte code does not match\n"):
        s = re.sub(r"(?m)^ ", "", s.split("\n", 1)[1])
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    entry = "main" if "main" in defs else "StartingConditional"
    names, locals_ = setup
    if entry not in defs or not all(name in defs for name in locals_):
        return
    body = "\n\n".join([*(body for name, body in defs.items() if name in locals_), defs[entry]])
    body = replace(body, {
        "intGLOB_119": "SW_PLOT_BOOLEAN_02", "intGLOB_120": "SW_PLOT_BOOLEAN_03",
        "intGLOB_127": "SW_PLOT_BOOLEAN_10", "intGLOB_156": "PLOT_HARVEST_STOPPED",
        "intGLOB_157": "PLOT_KOLTO_DESTROYED", **names,
    })
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return f'#include "{include}"\n\n' + body + "\n"


def restore_k1_dantooine_revision(s, path, folder):
    """Recover scene calls that use distinct earlier Dantooine declaration layouts."""
    stem = path.stem
    if "#include" in s:
        return
    if stem in {"k_pdan_romance51", "k_pman_scene05"} and path.parent.name.startswith("M14AD_"):
        if (
            "void sub1() {" in s and s.count("DestroyObject(") == 8
            and all(f'"dan14ad_drd0{i}"' in s for i in range(1, 5))
        ):
            return replace(s, {"sub1": "RemoveRomanceSceneActors"})
        return
    settings = {
        "k_pdan_14juh_d": ("M14AC_", ("k_inc_man_early",), ("sub82", "sub81", "main"), {
            "sub1": "GN_DetermineCombatRound", "sub79": "UT_GetPlotBooleanFlag",
            "sub80": "UT_SetPlotBooleanFlag", "sub81": "RemoveJuhaniEffect",
            "sub82": "RestoreCompanionAI", "intGLOB_122": "SW_PLOT_BOOLEAN_05",
        }, ('"man27_visstm0"', '"man26_repdip"', "GetStringByStrRef(32289)")),
        "dan_ud_droid": ("M14AB_", ("k_inc_generic", "k_inc_utility"), ("sub3", "main"), {
            "sub1": "UT_GetTalkedToBooleanFlag", "sub2": "UT_SetTalkedToBooleanFlag",
            "sub3": "StopEncounterCombat", "sub4": "UT_ReturnToBase", "intGLOB_138": "HOSTILE_RETREAT",
            "int1": "nUserEvent", "objectParam1": "oZuulan",
            "oNPC": "oLeader", "object3": "oFirstCompanion", "object5": "oSecondCompanion",
        }, ('"dan_cut_droid1"', '"dan_cut_droid2"', '"wp_homebase"')),
    }
    if stem not in settings:
        return
    module, includes, kept, mapping, anchors = settings[stem]
    if not path.parent.name.startswith(module) or not all(marker in s for marker in anchors):
        return
    if not all((folder / f"{name}.nss").is_file() for name in includes):
        return
    if s.startswith("// Byte code does not match\n"):
        s = re.sub(r"(?m)^ ", "", s.split("\n", 1)[1])
    code = mask(s)
    defs = {
        name: s[start:code.index("{", start) + len(body) + 2].strip()
        for name, _, body, start in functions(code)
    }
    if not all(name in defs for name in kept):
        return
    body = replace("\n\n".join(defs[name] for name in kept), mapping)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(body)):
        return
    return "".join(f'#include "{name}"\n' for name in includes) + "\n" + body + "\n"


def restore_dantooine_scene(s, path, folder):
    """Restore the shipped Dantooine include and recognizable scene helpers."""
    header = folder / "k_inc_dan.nss"
    if "#include" in s or '"dan_wanderhound";' not in s or not header.is_file():
        return
    if s.startswith("// Byte code does not match\n"):
        s = re.sub(r"(?m)^ ", "", s.split("\n", 1)[1])
    stock = header.read_text("latin1")
    stock_globals = re.findall(r'(?m)^(int|string) (\w+) = ([^;]+);', stock.split("void PlaceNPC(", 1)[0])
    table = re.search(r"(?ms)^// Globals\n(.*?)^// Prototypes\n", s)
    if not table:
        return
    decl = re.findall(r'(?m)^\s*(int|string) (\w+GLOB_\d+) = ([^;]+);', table[1])
    if len(decl) != 135 + len(stock_globals):
        return
    if [(kind, value) for kind, _, value in decl[135:]] != [(kind, value) for kind, _, value in stock_globals]:
        return
    names = {flat[1]: original[1] for flat, original in zip(decl[135:], stock_globals)}
    utility = folder / "k_inc_utility.nss"
    if utility.is_file():
        stock_utility = GLOBAL.findall(mask(utility.read_text("latin1")))[:27]
        utility_slots = decl[108:135]
        if [value.strip("()") for _, _, value in utility_slots] == [value for _, value in stock_utility]:
            names.update({flat[1]: original[0] for flat, original in zip(utility_slots, stock_utility)})
    body = replace(s[table.end():], names)
    code = mask(body)
    combat_header = "k_inc_dan_mid" if path.stem == "k_pdan_sher01" else "k_inc_dan_early"
    combat = {}
    if (folder / f"{combat_header}.nss").is_file():
        for name, sig, helper, start in functions(code):
            if sig == ("void", ("object",)):
                end = code.index("{", start) + len(helper) + 2
                if "START DETERMINE COMBAT ROUND" in body[start:end]:
                    combat[name] = "GN_DetermineCombatRound"
    names = dict(combat)
    spans = []
    for name, sig, helper, start in functions(code):
        if not re.fullmatch(r"sub\d+", name):
            continue
        compact = re.sub(r"\s+", "", helper)
        tag = re.fullmatch(r"returnGetObjectByTag\(s(Bastila|Carth)Tag,0\);", compact)
        if name in combat:
            pass
        elif sig == ("object", ()) and tag:
            names[name] = "Get" + tag[1]
        elif sig == ("void", ("string", "int", "int", "int")) and all(
            call in helper for call in ("abs(", "ActionForceMoveToObject(", "SetCommandable(", "IntToString(")
        ):
            names[name] = "PlotMove"
        elif sig == ("void", ("object", "int", "int")) and set(CALL.findall(helper)) == {
            "if", "GetHitDice", "GetFirstPC", "GiveXPToCreature", "GetIsObjectValid", "SetLocalBoolean",
        } and "SW_PLOT_COMPUTER_OPEN_DOORS" in helper:
            names[name] = "UT_SetPlotBooleanFlag"
        elif sig == ("int", ("object", "int")) and set(CALL.findall(helper)) == {
            "if", "GetIsObjectValid", "GetLocalBoolean",
        } and "intParam2 >= 0" in helper and "intParam2 <= 19" in helper:
            names[name] = "UT_GetPlotBooleanFlag"
        elif sig == ("void", ("object", "int")) and set(CALL.findall(helper)) == {
            "if", "GetIsObjectValid", "SetLocalBoolean",
        } and "SW_PLOT_HAS_TALKED_TO" in helper:
            names[name] = "UT_SetTalkedToBooleanFlag"
        elif path.stem == "k_pdan_addcarth" and sig == ("void", ("int",)) and "SetNPCSelectability(" in helper:
            names.update({name: "SetPartySelectability", "intParam1": "bSelectable", "int1": "nNPC"})
            continue
        else:
            continue
        spans.append((start, code.index("{", start) + len(helper) + 2))
        prototype = re.search(rf"(?m)^\w+ {name}\([^\n]*\);[^\S\n]*\n", code)
        if prototype:
            spans.append(prototype.span())
    header_name = "k_inc_dan"
    if combat:
        # Keep only local functions reachable from main once the shipped calls are restored.
        parsed = {name: (helper, start) for name, _, helper, start in functions(code)}
        if "main" not in parsed:
            return
        substituted = {name for name, mapped in names.items() if mapped.startswith(("UT_", "GN_")) or mapped in {"GetCarth", "GetBastila", "PlotMove"}}
        reachable = {"main"}
        pending = ["main"]
        while pending:
            caller = pending.pop()
            for callee in CALL.findall(parsed[caller][0]):
                if callee in parsed and callee not in substituted and callee not in reachable:
                    reachable.add(callee)
                    pending.append(callee)
        definitions = {}
        for name, (helper, start) in parsed.items():
            if name in reachable:
                end = code.index("{", start) + len(helper) + 2
                definitions[name] = body[start:end].strip()
        prototypes = [
            m[0].strip() for m in re.finditer(r"(?m)^\w+ (sub\d+)\([^\n]*\);", code)
            if m[1] in reachable
        ]
        body = "\n\n".join(["\n".join(prototypes), *definitions.values()]).lstrip() + "\n"
        spans.clear()
        header_name = combat_header
        if path.stem == "k_pdan_14juh_02":
            names["sub1"] = "StartFightOnce"
        elif path.stem == "k_pdan_mand53":
            names["sub79"] = "ReturnToHomeWaypoint"
    for start, end in sorted(spans, reverse=True):
        body = body[:start] + "\n" + body[end:]
    body = replace(re.sub(r"\n{3,}", "\n\n", body).lstrip(), names)
    if re.search(r"\b\w+GLOB_\d+\b", mask(body)):
        return
    if len(list(HEADER.finditer(mask(body)))) == 1:
        body = caller_locals(rename_locals(body))
    return f'#include "{header_name}"\n\n' + body


def restore_early_droid_panel(s, path, folder):
    """Restore the earlier generic combat dispatch used by droid activation panels."""
    if (
        path.stem != "k_pman_droid03" or "#include" in s
        or not (folder / "k_inc_gen_early.nss").is_file()
    ):
        return
    start = s.rfind("void main()")
    if start < 0:
        return
    main = s[start:]
    if not all(call in main for call in (
        "sub1(10, 0)", "sub2(int1)", "sub3(OBJECT_SELF, 5, 1)",
        'sub4("man28_pdroid")', 'sub5("man28_turret01")', "sub6(OBJECT_INVALID)",
    )):
        return
    main = replace(main, {
        "sub1": "UT_DeterminesItemCost", "sub2": "UT_RemoveComputerSpikes",
        "sub3": "UT_SetPlotBooleanFlag", "sub4": "UT_MakeFriendly1",
        "sub5": "UT_MakeFriendly2", "sub6": "GN_DetermineCombatRound",
        "int1": "nSpikeCost", "int3": "nIndex", "oNearestMan28_turret01": "oDroid",
    })
    return '#include "k_inc_utility"\n#include "k_inc_gen_early"\n\n' + main


def restore_k1_panel_calls(s, folder):
    """Restore shipped utility calls in flattened computer panel scripts."""
    utility = '#include "k_inc_utility"'
    if utility not in s or not any(token in s for token in ('"K_COMPUTER_SPIKE"', "EffectDroidStun(")):
        return
    if not (folder / "k_inc_utility.nss").is_file():
        return

    code = mask(s)
    names = {}
    spans = []
    for name, sig, body, start in functions(code):
        if not re.fullmatch(r"sub\d+", name):
            continue
        begin = code.index("{", start) + 1
        raw = s[begin:begin + len(body)]
        calls = set(CALL.findall(body)) - {"if", "return"}
        replacement = None
        if sig == ("int", ("int", "int")) and calls == {
            "FloatToInt", "GetPartyMemberByIndex", "GetSkillRank", "IntToFloat",
        } and all(token in body for token in ("/ 4.0", "<= (-3)")):
            replacement = "UT_DeterminesItemCost"
        elif sig == ("void", ("int",)) and '"K_COMPUTER_SPIKE"' in raw and calls == {
            "DestroyObject", "GetFirstPC", "GetIsObjectValid", "GetItemPossessedBy",
            "GetItemStackSize", "SetItemStackSize",
        }:
            replacement = "UT_RemoveComputerSpikes"
        elif sig == ("void", ("object", "int", "int")) and calls == {
            "GetFirstPC", "GetHitDice", "GetIsObjectValid", "GiveXPToCreature", "SetLocalBoolean",
        } and "SW_PLOT_COMPUTER_OPEN_DOORS" in body:
            replacement = "UT_SetPlotBooleanFlag"
        elif sig == ("void", ("object", "int")) and calls == {
            "GetIsObjectValid", "SetLocalBoolean",
        } and "SW_PLOT_HAS_TALKED_TO" in body:
            replacement = "UT_SetTalkedToBooleanFlag"
        elif sig == ("void", ("string",)) and calls == {
            "ApplyEffectToObject", "EffectDroidStun", "GetIsObjectValid",
            "GetNearestObjectByTag", "while",
        } and "ApplyEffectToObject(2, " in body:
            replacement = "UT_MakeNeutral" if '"MAN_' in s else "UT_StunDroids"
        elif sig == ("void", ("object",)) and calls == {
            "AssignCommand", "ActionAttack", "GetNearestCreature",
        } and "GetNearestCreature(3, 1," in body:
            replacement = "UT_StartCombat"
        elif sig == ("void", ("string",)) and "ChangeToStandardFaction(" in body:
            if calls == {"GetIsObjectValid", "GetNearestObjectByTag", "while", "ChangeToStandardFaction"}:
                if re.search(r"ChangeToStandardFaction\(\w+, 1\)", body):
                    replacement = "UT_MakeHostile1"
            elif re.search(r"ChangeToStandardFaction\(\w+, 6\)", body) and len(
                re.findall(r"\bsub\d+\(", body)
            ) == 1:
                replacement = "UT_MakeInsane"
        elif sig == ("void", ("string", "float", "int")) and all(
            marker in body for marker in ("EffectBeam(2038,", "EffectVisualEffect(3011,", "+ 0.17", "EffectDamage(")
        ):
            replacement = "UT_OverloadConduit"
        elif sig == ("void", ("string",)) and calls == {"ShipBuild", "PrintString"}:
            if (folder / "k_inc_debug.nss").is_file():
                replacement = "Db_MyPrintString"
        if not replacement:
            continue
        names[name] = replacement
        spans.append((start, begin + len(body) + 1))
        prototype = re.search(rf"(?m)^\w+ {name}\([^\n]*\);[^\S\n]*\n", code)
        if prototype:
            spans.append(prototype.span())

    if not set(names.values()) & {"UT_DeterminesItemCost", "UT_RemoveComputerSpikes", "UT_MakeNeutral", "UT_StunDroids"}:
        return
    for start, end in sorted(spans, reverse=True):
        s = s[:start] + "\n" + s[end:]
    if "Db_MyPrintString" in names.values() and '#include "k_inc_debug"' not in s:
        s = s.replace(utility, '#include "k_inc_debug"\n' + utility, 1)
    s = re.sub(r"(?m)^// Prototypes\s*\n(?=void \w+\([^\n]*\) \{)", "", s)
    s = replace(re.sub(r"\n{3,}", "\n\n", s), names)
    if len(list(HEADER.finditer(mask(s)))) == 1:
        if "int int1 = UT_DeterminesItemCost(" in s:
            s = replace(s, {"int1": "nSpikeCost"})
        s = caller_locals(rename_locals(s))
    return s


def restore_shipped_utility_calls(s, path, folder):
    """Recognize flattened Taris and utility functions with their shipped bodies."""
    utility = '#include "k_inc_utility"'
    if utility not in s or not (folder / "k_inc_utility.nss").is_file():
        return
    code = mask(s)
    defs = {}
    for name, sig, body, start in functions(code):
        if re.fullmatch(r"sub\d+", name):
            defs[name] = (sig, re.sub(r"\s+", "", body), start, code.index("{", start) + len(body) + 2)
    replacements = {}
    use_taris = False
    use_debug = False
    for name, (sig, body, _, _) in defs.items():
        if sig == ("void", ("object", "int")) and re.fullmatch(
            r"ActionForceMoveToObject\((\w+),(\w+),1\.0,30\.0\);"
            r"ActionDoCommand\(SetCommandable\(1,OBJECT_SELF\)\);SetCommandable\(0,OBJECT_SELF\);",
            body,
        ):
            replacements[name] = "UT_PlotMoveObject"
        if sig == ("void", ("object", "location")) and re.fullmatch(
            r"if\(\(!GetIsObjectValid\((\w+)\)\)\)\{return;\}"
            r"if\(\(GetCurrentHitPoints\(\1\)<1\)\)\{"
            r"ApplyEffectToObject\(0,EffectResurrection\(\),\1,0\.0\);"
            r"ApplyEffectToObject\(0,EffectHeal\(1\),\1,0\.0\);\}"
            r"SetCommandable\(1,\1\);AssignCommand\(\1,ClearAllActions\(\)\);"
            r"AssignCommand\(\1,ActionJumpToLocation\(\w+\)\);",
            body,
        ):
            replacements[name] = "UT_TeleportPartyMember"
        if sig == ("void", ("string", "int", "int", "float")) and re.fullmatch(
            r"if\(\(!ShipBuild\(\)\)\)\{AurPostString\(\w+,\w+,\w+,\w+\);\}", body,
        ):
            if (folder / "k_inc_debug.nss").is_file():
                replacements[name] = "Db_PostString"
                use_debug = True
        if sig == ("void", ("object",)) and (folder / "k_inc_tar.nss").is_file():
            mark = re.fullmatch(r"(sub\d+)\(\w+,SW_PLOT_BOOLEAN_10,1\);", body)
            if not mark or mark[1] not in defs:
                continue
            flag = mark[1]
            flag_sig, flag_body, _, _ = defs[flag]
            if (
                flag_sig == ("void", ("object", "int", "int"))
                and flag_body.startswith("intnLevel=GetHitDice(GetFirstPC());")
                and flag_body.count("GiveXPToCreature(") == 3
                and flag_body.count("SetLocalBoolean(") == 1
                and len(re.findall(rf"\b{flag}\s*\(", code)) == 3
            ):
                replacements[name] = "TAR_MarkForCleanup"
                replacements[flag] = "UT_SetPlotBooleanFlag"
                use_taris = True
    if not replacements:
        return

    spans = [(defs[name][2], defs[name][3]) for name in replacements]
    for name in replacements:
        prototype = re.search(rf"(?m)^void {name}\([^\n]*\);[^\S\n]*\n", code)
        if prototype:
            spans.append(prototype.span())
    for start, end in sorted(spans, reverse=True):
        s = s[:start] + "\n" + s[end:]
    if use_taris:
        s = s.replace(utility, '#include "k_inc_tar"', 1)
    elif use_debug:
        s = s.replace(utility, '#include "k_inc_debug"\n' + utility, 1)
    s = re.sub(r"(?m)^// Prototypes\s*\n(?=void \w+\([^\n]*\) \{)", "", s)
    names = {
        "k_ptar_racvic1a": {"sub1": "TransformRakghoulVictim", "sub3": "SpawnRakghoul",
                             "objectParam1": "oVictim", "locationParam1": "lSpawn",
                             "location1": "lVictim", "oPtar_wpgraveyard": "oGraveyard"},
        "k_ptar_victrans": {"sub1": "TransformRakghoulVictim", "objectParam1": "oVictim",
                           "location1": "lVictim", "oPtar_wpgraveyard": "oGraveyard"},
    }.get(path.stem, {})
    result = replace(re.sub(r"\n{3,}", "\n\n", s), {**names, **replacements})
    if len(list(HEADER.finditer(mask(result)))) == 1:
        result = caller_locals(rename_locals(result))
    return result


def ordered_globals(s, reference, folder=None):
    """Try K1 generic layouts, including utility pulled in by another include."""
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s)):
        return
    directives = list(re.finditer(r'(?m)^#include\s+"([^"]+)"[^\n]*\n', s))
    existing = {m[1] for m in directives}
    if {"k_inc_generic", "k_inc_generic_v1"} & existing or any(
        i.endswith(("_early", "_mid")) for i in existing
    ):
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
        # The Kashyyyk and Lehon headers already bring in utility, then
        # generic. Only an earlier generic directive can change that order.
        if both and first == 0 and existing & {"k_inc_kas", "k_inc_unk"}:
            return
        if directives and both and first == 0:
            dependencies = set(existing)
            if folder is not None:
                # Appending a header that is already included transitively cannot
                # change its initialization order.
                pending = list(existing)
                while pending and "k_inc_generic" not in dependencies:
                    name = pending.pop()
                    if not re.fullmatch(r"[A-Za-z0-9_]+", name):
                        continue
                    header = folder / (name + ".nss")
                    if not header.is_file():
                        continue
                    imports = set(re.findall(
                        r'(?m)^\s*#include\s+"([A-Za-z0-9_]+)"',
                        header.read_text("latin1"),
                    )) - dependencies
                    dependencies.update(imports)
                    pending.extend(imports)
            if "k_inc_generic" not in dependencies:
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
        r'(?m)^\s*#include\s+"k_inc_(?:generic|walkways|gen_early|gen_mid)"', s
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


def early_generic_combat(s, library):
    """Recognize the earlier combat graph and restore its shared include."""
    include = "k_inc_generic_v1"
    if "#include" in s or include not in library.defs or "START DETERMINE COMBAT ROUND" not in s:
        return
    code = mask(s)
    funcs = {f: (sig, body, pos) for f, sig, body, pos in functions(code)}
    if "main" not in funcs:
        return
    entry_pos = funcs["main"][2]
    main = s[entry_pos:].strip()
    source = {f: body for f, (_, body, _) in funcs.items()}
    target = {
        f: body
        for inc in ("k_inc_debug", "k_inc_drop", include, "k_inc_gensupport", "k_inc_walkways")
        for f, _, body, _ in library.defs.get(inc, [])
        if f not in ("if", "while", "return", "for", "switch")
    }
    anchor = "GN_DetermineCombatRound"
    for root in dict.fromkeys(CALL.findall(funcs["main"][1])):
        if root not in funcs or not re.fullmatch(r"sub\d+", root):
            continue
        _, body, pos = funcs[root]
        end = code.index("{", pos) + len(body) + 2
        if "START DETERMINE COMBAT ROUND" not in s[pos:end]:
            continue
        mapped = match_call_graph(source, target, root, anchor)
        if not mapped:
            continue
        names = {root: anchor}
        includes = [include]
        for call in dict.fromkeys(CALL.findall(funcs["main"][1])):
            if call == root or call not in funcs or not re.fullmatch(r"sub\d+", call):
                continue
            sig, body, _ = funcs[call]
            hits = library.index[signature(sig, body, funcs)]
            if ("k_inc_debug", "Db_PostString") in hits:
                names[call] = "Db_PostString"
                if "k_inc_debug" not in includes:
                    includes.append("k_inc_debug")
        out = replace(main, names)
        if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(out)):
            continue
        globals = [
            (name, value) for name, value in GLOBAL.findall(code[:entry_pos])
            if re.fullmatch(r"intGLOB_\d+", name)
        ]
        if len(globals) == 135:
            utility = "k_inc_utility"
            if utility not in library.files:
                continue
            if globals[0][1] == "0":
                includes.insert(0, utility)
            else:
                includes.insert(1, utility)
        elif len(globals) != 108:
            continue
        yield "".join(f'#include "{inc}"\n' for inc in includes) + "\n" + out + "\n"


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


def implicit_defaults(s):
    """An omitted -1 default emits CONSTI directly, without unary negation."""
    code = mask(s)
    spans = []
    for match in re.finditer(
        r"\b(ExecuteScript|RevealMap|ShowPartySelectionGUI)\s*\(", code
    ):
        depth = 1
        commas = []
        for i in range(match.end(), len(code)):
            if code[i] == "(":
                depth += 1
            elif code[i] == ")":
                depth -= 1
                if not depth:
                    break
            elif code[i] == "," and depth == 1:
                commas.append(i)
        if depth or not commas:
            continue
        start = i
        for comma in reversed(commas):
            if s[comma + 1 : start].strip() != "-1":
                break
            start = comma
            if match[1] != "ShowPartySelectionGUI":
                break
        if start < i:
            spans.append((start, i))
    for start, end in sorted(spans, reverse=True):
        s = s[:start] + s[end:]
    return s


def historical_sources(s, folder, reference, profile):
    if profile == "join" and s.startswith("// Original could not recompile"):
        call = re.fullmatch(
            r"void main\(\)\s*\{\s*AddPartyMember\(NPC_\w+, ([^;]+)\);\s*\}",
            s.split("\n", 1)[1].strip(),
        )
        if call:
            yield "void main() {\n\tAddPartyMember(" + call[1] + ");\n}\n"
    if profile == "party-gui" and (folder / "k_inc_plot_old.nss").is_file():
        entry = re.search(
            r"(?m)^void main\(\) \{\n\t(sub\d+)\(OBJECT_SELF, (\d), 1\);", s
        )
        if entry and "ShowPartySelectionGUI(" in s and "intGLOB_11 = 10;" in s:
            yield '#include "k_inc_plot_old"\n\n' + s[entry.start() :].replace(
                entry[1] + "(OBJECT_SELF, " + entry[2] + ", 1);",
                "UT_SetPlotBooleanFlag(OBJECT_SELF, " + entry[2] + ", TRUE);",
            )
    if (folder / "k_inc_util_old.nss").is_file() and any(
        reference.startswith(b"\x2a\x00", i) for i in (483, 485, 835, 837)
    ):
        restored = re.sub(
            r'(?m)^(\s*#include\s+)"k_inc_utility"', r'\1"k_inc_util_old"', s
        )
        if restored != s:
            yield restored
    if (
        s.startswith("// Byte code does not match")
        and "switch (GetUserDefinedEventNumber())" in s
    ):
        fixed = re.sub(
            r"(?m)^(\t+)return;(?=\n\t+(?:case |default:|\}))", r"\1break;", s
        )
        if fixed != s:
            yield fixed.split("\n", 1)[1].lstrip("\n")
    implicit = implicit_defaults(s)
    if implicit != s:
        yield implicit


def droid_upgrades(s):
    """Recover the two nested switches from the ordered award blocks."""
    if not s.startswith("// Could not recompile") or '"800DRO_Upg_T3M4_01"' not in s:
        return
    start = s.find("int StartingConditional() {")
    end = s.find("\t\tcase 1:", start)
    if start < 0 or end < 0 or s.count("switch (nParam2)") != 2:
        return
    checks = re.findall(r"int (int\d+) = (\(IsNPCPartyMember\(\d+\) && .*?\));", s)
    awards = re.findall(
        r"(?m)((?:^\t+(?:ApplyEffectToObject|SetGlobalNumber)\(.*\);\n)+)\t+return 1;",
        s,
    )
    if len(checks) != 6 or len(awards) != 12:
        return
    names = {
        "nParam1": "nUpgrade",
        "nParam2": "nSelection",
        "efAbilityInc": "eDexterity",
        "effect3": "eIntelligence",
    }
    text = s[start:end]
    for group in range(2):
        text += f"\t\tcase {group+1}: {{\n"
        # Both sets read the first upgrade flags, even when granting the second.
        flags = {}
        for _, expression in checks[group * 3 : group * 3 + 3]:
            match = re.search(r'"800DRO_Upg_(T3M4|G0T0|HK47)_01"', expression)
            if not match:
                return
            flag = "b" + match[1]
            flags[match[1]] = flag
            text += f"\t\t\tint {flag} = {expression};\n"
        if len(flags) != 3:
            return
        text += "\t\t\tswitch (nParam2) {\n"
        for index, block in enumerate(awards[group * 6 : group * 6 + 6], 1):
            tags = re.findall(r'GetObjectByTag\("(\w+)", 0\)', block)
            if len(tags) not in (1, 2) or not set(tags) <= flags.keys():
                return
            if len(tags) == 1:
                terms = [
                    flag if tag in tags else "!" + flag for tag, flag in flags.items()
                ]
            else:
                terms = [flags[tag] for tag in tags]
            text += f"\t\t\t\tcase {index}:\n\t\t\t\t\tif ({' && '.join(terms)}) {{\n"
            text += "".join(
                "\t" * 6 + line.strip() + "\n" for line in block.splitlines()
            )
            text += "\t\t\t\t\t\treturn TRUE;\n\t\t\t\t\t}\n\t\t\t\t\treturn FALSE;\n"
        text += "\t\t\t}\n\t\t\treturn FALSE;\n\t\t}\n"
    return replace(text + "\t}\n\treturn FALSE;\n}\n", names)


def scene_revisions(s, reference):
    """Check scene order and direct faction calls against a sibling revision."""
    first = '\t\tif ((GetGlobalNumber("000_Jedi_Found") == 4)) {'
    last = '\t\t\t\telse {\n\t\t\t\t\tif ((GetGlobalNumber("000_atriscs3") == 2)) {'
    if (
        first in s
        and last in s
        and 0 <= reference.find(b"000_atriscs3") < reference.find(b"000_Jedi_Found")
    ):
        a, b = s.index(first), s.index(last)
        c = s.find("\n\t\t\t\t}", b) + 1
        if a < b < c:
            branch = re.sub(r"(?m)^\t{3}", "", s[b + len("\t\t\t\telse {\n") : c])
            rest = re.sub(r"(?m)^", "\t", s[a:b].rstrip("\n"))
            yield replace(
                s[:a] + branch + "\t\telse {\n" + rest + "\n" + s[c:],
                {
                    "sub1": "RemovePartyMembers",
                    "int2": "nNPC",
                    "object52": "oFirstSister",
                    "object55": "oSecondSister",
                    "object68": "oAtrisCut",
                    "object71": "oFirstSister",
                    "object74": "oSecondSister",
                    "oP_kreia002": "oKreia",
                },
            )
    if '"a_force_combat"' in s and '"TwinSun1"' in s and '"TwinSun2"' in s:
        fixed, count = re.subn(
            r"AssignCommand\((oTwinSun[12]), ActionDoCommand\((ChangeToStandardFaction\(\1, 1\))\)\);",
            r"\2;",
            s,
        )
        if count == 2:
            yield replace(
                fixed,
                {
                    "object13": "oMainHand1",
                    "object15": "oOffHand1",
                    "object17": "oMainHand2",
                    "object19": "oOffHand2",
                },
            )


def counterpart_source(path, other):
    """Use a same-name source from another archive only as a compile candidate."""
    if path.name.lower() != other.name.lower() or other.suffix.lower() != ".nss":
        raise ValueError("counterpart must have the same NSS filename")
    s = other.read_text("latin1")
    if "\0" in s:
        raise ValueError("NSS counterpart contains NUL")
    if (
        '"wp_kreia_reunion"' in s
        and '"hk_random1"' in s
        and "RemoveNPCFromPartyToBase(" in s
    ):
        s = replace(
            s,
            {
                "sub1": "RemovePartyMembers",
                "sub2": "StartReunion",
                "sub3": "SpawnHKPatrol",
                "int2": "nNPC",
                "object1": "oKreia",
                "oTo_402": "oTransition",
                "object3": "oUnused1",
                "object4": "oUnused2",
            },
        )
    if (
        "int int2 = GetTrapBaseType(OBJECT_SELF);" in mask(s)
        and "GetReflexAdjustedDamage(int9, oShapeObject, int1," in mask(s)
        and "effect6 = EffectDamage(int14, 4096, 0);" in mask(s)
    ):
        # Each damage branch has its own scope and an unused integer slot.
        s = replace(
            s,
            {
                "int1": "nDC",
                "int2": "nTrapType",
                "int8": "nUnused",
                "int9": "nDamage",
                "int13": "nUnused",
                "int14": "nDamage",
                "effect6": "efDamage",
            },
        )
    original = path.read_text("latin1")
    if (
        '"bp_facing"' in original
        and '"bp_facing"' in s
        and "int intGLOB_21 = 1100;" in s
        and "intGLOB_22" not in s
        and "intGLOB_" not in original
    ):
        if '#include "k_inc_util_old"' in original:
            return
        if "#include" not in original:
            yield encode_source('#include "k_inc_util_old"\n\n' + original)
    if '"711KOR_Party_Count"' in original and '"wp_hanharr"' in s and '"wp_hk47"' in s:
        # The earlier scene has the original opening and the fuller party roster.
        if original.count("case 4:") == s.count("case 4:") == 1:
            scene = (
                original.partition("case 4:")[0] + "case 4:" + s.partition("case 4:")[2]
            )
            scene = re.sub(r"(?m)^(.*wp_hanharr.*\n)(.*wp_hk47.*\n)", r"\2\1", scene)
            for tag in ("G0T0", "HK47", "Hanharr"):
                scene = scene.replace(
                    'GetObjectByTag("' + tag + '"',
                    'GetObjectByTag("' + tag.lower() + '"',
                )
            scene = re.sub(r"(?m)^\t{4}(oP_\w+ = CreateObject)", r"\t\t\t\t\t\1", scene)
            if encode_source(scene) == encode_source(original):
                return
            yield encode_source(scene)
    if encode_source(s) != encode_source(original):
        yield encode_source(s)


def dojo_caller(s, folder):
    """Restore the combat and party calls in the Telos training scene."""
    if not (folder / "k_inc_dojo.nss").is_file() or not all(
        text in s
        for text in (
            '"262TEL_Echani_Fights"',
            '"403DXN_Battle_CNPCs"',
            "DelayCommand(0.6, sub4(OBJECT_INVALID));",
            "sub2(intGLOB_114, 1);",
            "void main() {",
        )
    ):
        return
    start = s.find("void sub3(object objectParam1) {")
    end = s.find("void sub2(", start)
    stop = s.find("void sub1() {", end)
    if not 0 <= start < end < stop < s.find("void main() {"):
        return
    body = s[start:end] + s[stop:]
    body = body.replace("void main() {", "void main() {\n\tRestoreDojoParty();", 1)
    body = replace(
        body,
        {
            "sub3": "StartDojoFight",
            "sub2": "GN_SetSpawnInCondition",
            "sub1": "StopDojoFight",
            "sub4": "GN_TelosDetermineCombatRound",
            "intGLOB_114": "SW_FLAG_AI_OFF",
            "objectParam1": "oSister",
            "object4": "oPartyMember",
            "nGlobal": "nFights",
            "nParam1": "nMode",
            "int5": "nPartyIndex",
            "int6": "nNPC",
            "int7": "nSpawnIndex",
            "int8": "nRemoveIndex",
            "int10": "nRespawnIndex",
            "int12": "nCleanupIndex",
            "int17": "nOpponent",
            "int18": "nSister",
            "object13": "oNewSister",
            "object29": "oOpponent",
            "object36": "oFighter",
            "oP_handmaiden010": "oSister",
        },
    )
    return '#include "k_inc_dojo"\n#include "k_inc_utility"\n\n' + body


def scene_scopes(s):
    """Move case locals and loop cleanup back to their lexical scope."""
    if "G_T_TRAP006" in s and "SetTrapDetectedBy(" in s and "intGLOB_" not in s:
        # The trap object is popped before the for-loop increment.
        pattern = (
            r"(?ms)^(\t\tobject oG_T_TRAP006 = .*?^\t\treturn;\n)(?=\t\t\(int3\+\+\);)"
        )
        fix = re.sub(
            pattern,
            lambda m: "\t\t{\n"
            + "".join("\t" + line for line in m[1].splitlines(True))
            + "\t\t}\n",
            s,
        )
        if fix != s:
            yield replace(
                fix, {"int3": "nIndex", "int4": "nMaxTraps", "oG_T_TRAP006": "oTrap"}
            )
    if s.startswith("// Byte code does not match\n"):
        s = s.split("\n", 1)[1].lstrip("\n")
    if (
        "WP_BaoDur_Prison" in s
        and "SetFacingPoint(vPosition)" in s
        and "spawning pms in prison" in s
        and "\n\t\t\t\t}\n\t\t\t\tobject oTO_" in s
    ):
        fix = re.sub(
            r"(\t\t\tvector vPosition = .*?;)\n\t\t\t\{\n", r"\t\t\t{\n\t\1\n", s
        )
        if fix != s:
            fix = replace(
                fix,
                {
                    "object5": "oBaoDur",
                    "object8": "oT3M4",
                    "object32": "oKreia",
                    "object34": "oAtton",
                    "object36": "oPC",
                },
            )
            # The first case also lost indentation inside the prison spawn check.
            start = fix.index("\n", fix.index("spawning pms in prison")) + 1
            end = fix.index("\n\t\t\t\t}\n\t\t\t\tobject oTO_", start)
            lines = fix[start:end].splitlines()
            depth = 5
            for i, line in enumerate(lines):
                if line.strip() == "}":
                    depth -= 1
                lines[i] = "\t" * depth + line.strip()
                if line.endswith("{"):
                    depth += 1
            yield fix[:start] + "\n".join(lines) + fix[end:]
    if "SetFacingPoint(struct2)" in s and "SetFacingPoint(struct6)" in s:
        pattern = (
            r"(?ms)^(\t\tcase \d+:\n)((?:\t\t\t(?!break;)[^{}\n]*\n)+?)(?=\t\t\tbreak;)"
        )

        def wrap(m):
            if "vector struct" not in m[2]:
                return m[0]
            return (
                m[1]
                + "\t\t\t{\n"
                + "".join("\t" + l for l in m[2].splitlines(True))
                + "\t\t\t}\n"
            )

        fixed = re.sub(pattern, wrap, s)
        if fixed != s:
            yield replace(
                fixed,
                {
                    "struct2": "vFacingPoint",
                    "struct6": "vFacingPoint",
                    "object7": "oTranthug2",
                },
            )
    if "GN_OldDetermineCombatRound(" in s and "sp_traya" in s:
        pattern = r"(?ms)^(\t\tcase \d+:\n)((?:\t\t\t[^{}\n]*\n)*?\t\t\teffect efDeath = [^{}\n]*\n(?:\t\t\t[^{}\n]*\n)*?\t\t\tbreak;\n)"
        fix = re.sub(
            pattern,
            lambda m: m[1]
            + "\t\t\t{\n"
            + "".join("\t" + l for l in m[2].splitlines(True))
            + "\t\t\t}\n",
            s,
        )
        if fix != s:
            yield replace(
                fix, {"sub102": "SpawnTraya", "object22": "oSpawnedHandmaiden"}
            )


def delay_precision(s, reference):
    """Recover a rounded DelayCommand duration from the adjacent binary32 value."""
    import struct

    # The first operand pushed for this ACTION is the duration, before
    # the two local loads for the target and the effect.
    for m in re.finditer(
        r"ApplyEffectToObject\(\s*DURATION_TYPE_TEMPORARY,\s*\w+,\s*\w+,\s*(\d{1,6}\.\d{1,9})\s*\)",
        mask(s),
    ):
        bits = int.from_bytes(struct.pack(">f", float(m[1])), "big")
        for value in re.findall(
            rb"\x04\x04(.{4})(?:\x03\x01.{6}){2}\x04\x03.{4}\x05\x00\x00\xdc\x04",
            reference,
            re.S,
        ):
            if abs(int.from_bytes(value, "big") - bits) == 1:
                yield s[: m.start(1)] + format(
                    struct.unpack(">f", value)[0], ".9g"
                ) + s[m.end(1) :]
    suffix = bytes.fromhex("05 00 00 07 02")
    for m in re.finditer(r"\bDelayCommand\(\s*(\d{1,6}\.\d{1,9})(?=\s*,)", mask(s)):
        bits = int.from_bytes(struct.pack(">f", float(m[1])), "big")
        if not bits or b"\x04\x04" + bits.to_bytes(4, "big") + suffix in reference:
            continue
        for neighbor in (bits - 1, bits + 1):
            raw = neighbor.to_bytes(4, "big")
            if b"\x04\x04" + raw + suffix not in reference:
                continue
            value = struct.unpack(">f", raw)[0]
            for digits in range(1, 10):
                spelling = f"{value:.{digits}f}"
                if struct.pack(">f", float(spelling)) == raw:
                    yield s[: m.start(1)] + spelling + s[m.end(1) :]
                    break


def missing_user_event(s, reference):
    """Restore the empty 1011 dispatch before custom user events."""
    if bytes.fromhex("0403000003f3 0b20 1f000000000c 1d00") not in reference:
        return
    code = mask(s)
    if "GetUserDefinedEventNumber()" not in code or "nUser == 1011" in code:
        return
    m = re.search(r"else if \(nUser == 1010\)\s*\{\s*\}", code)
    if not m or "nUser == HOSTILE_RETREAT" not in code[m.end() :]:
        return
    body = s[: m.end()] + "\n\telse if (nUser == 1011)\n\t\t{\n\t\t}" + s[m.end() :]
    body = re.sub(
        r"^// (?:Byte code does not match|Original could not recompile)[^\n]*\n+",
        "",
        body,
    )
    body = re.sub(r"(?m)^ (?=\S|\t)", "", body)
    if '#include "k_inc_generic"' not in body and reference.startswith(
        utility_initializers(), 2417
    ):
        body = '#include "k_inc_generic"\n' + body
    yield body

    # The Rulan combat scripts use the pre-patch combat AI before utility.
    includes = '#include "k_inc_utility"\n#include "k_inc_generic"'
    if (
        includes in body
        and "GN_DetermineCombatRound(" in mask(body)
        and reference.startswith(utility_initializers(), 2417)
    ):
        combat = body.replace(
            includes, '#include "k_inc_generic_v1"\n#include "k_inc_utility"'
        )
        yield combat
        if (
            b"c_terantank_bat1" in reference
            and b"v_pro_afflict" not in reference
            and '"rulan004"' in combat
            and combat.count('DelayCommand(0.1, PlaySound("v_pro_afflict"));') == 1
        ):
            combat = combat.replace(
                "PushParty(OBJECT_SELF);",
                'PushParty(OBJECT_SELF);\n\t\t\t\t\tPlaySound("c_terantank_bat1");',
                1,
            )
            combat = re.sub(
                r'(?m)^\s*DelayCommand\(0\.1, PlaySound\("v_pro_afflict"\)\);\n',
                "",
                combat,
            )
            combat = combat.replace(
                "DestroyObject(OBJECT_SELF))", "DestroyObject(OBJECT_SELF, 0.0, TRUE))"
            )
            yield combat.replace(
                '1.4, CreateNPC(OBJECT_TYPE_CREATURE, "rulan004"',
                '0.4, CreateNPC(OBJECT_TYPE_CREATURE, "rulan004"',
            )

    # In Zuulan's EndCombat the second droid's block tests party slot two.
    # Keep the original guard even though it looks like a copy/paste error.
    guard = "if (GetIsObjectValid(oDroid2))"
    if (
        '"dan_cut_zuulan"' in body
        and mask(body).count(guard) == 1
        and bytes.fromhex("0301fffffff40004 0500002a01 1f000000003d") in reference
    ):
        at = mask(body).index(guard)
        yield body[:at] + "if (GetIsObjectValid(oPM2))" + body[at + len(guard) :]


def encounter_conditions(s, reference):
    """Recover multiline party alternatives and paired validity/death checks."""
    if (
        not s.startswith("// Byte code does not match")
        or b"\x05\x00\x00\xcc\x0b" not in reference
    ):
        return
    clean = re.sub(r"^// Byte code does not match[^\n]*\n+", "", s)
    clean = re.sub(r"(?m)^ (?=\S|\t)", "", clean)
    # Leave strings and comments alone. Match only the consecutive predicates.
    pattern = r"&&\s+(IsNPCPartyMember\(\w+\) == TRUE(?:\s+\|\|\s+IsNPCPartyMember\(\w+\) == TRUE)+)"
    for m in re.finditer(pattern, mask(clean)):
        yield clean[: m.start(1)] + "(" + clean[m.start(1) : m.end(1)] + ")" + clean[
            m.end(1) :
        ]
    pair = r"!GetIsObjectValid\((\w+)\) \|\|\s+GetIsDead\(\1\)"
    matches = list(re.finditer(pair, mask(clean)))
    if len(matches) < 2 or any(
        clean[a.end() : b.start()].strip() != "&&" for a, b in zip(matches, matches[1:])
    ):
        return
    checks = " &&\n\t\t".join(
        f"(!GetIsObjectValid({m[1]}) || GetIsDead({m[1]}))" for m in matches
    )
    grouped = clean[: matches[0].start()] + checks + clean[matches[-1].end() :]
    yield grouped
    # A literal flag and a negated integer have different encodings from a
    # global read and NPC_PLAYER. Verify both in the same candidate.
    if "UT_SetPlotBooleanFlag(OBJECT_SELF, SW_PLOT_BOOLEAN_08, TRUE);" in mask(
        grouped
    ) and "SetPartyLeader(NPC_PLAYER);" in mask(grouped):
        yield replace(grouped, {"SW_PLOT_BOOLEAN_08": "7", "NPC_PLAYER": "-1"})


def short_circuit_variants(s):
    """Restore OR groups lost when a decompiler prints mixed boolean tests."""
    for line in re.finditer(r"(?m)^[ \t]*(?:if \(|int \w+ = )([^;\n]+)(?:;|$)", s):
        expr = line[1]
        if " || " not in expr or " && " not in expr:
            continue
        if line[0].lstrip().startswith("if ("):
            if not expr.endswith(")"):
                continue
            expr = expr[:-1]
        start = line.start(1)
        code = mask(expr)
        if "/*" in expr or "//" in expr:
            continue
        # Strip a single pair enclosing the complete assignment.
        if code.startswith("(") and code.endswith(")"):
            depth = 0
            for i, c in enumerate(code):
                depth += (c == "(") - (c == ")")
                if depth == 0:
                    break
            if i == len(code) - 1:
                start += 1
                expr = expr[1:-1]
                code = mask(expr)
        depth = 0
        ops = []
        for m in re.finditer(r"\(|\)| && | \|\| ", code):
            if m[0] == "(":
                depth += 1
            elif m[0] == ")":
                depth -= 1
            elif not depth:
                ops.append(m)
        if depth:
            continue
        if (
            len(ops) >= 2
            and ops[0][0] == " && "
            and all(op[0] == " || " for op in ops[1:])
        ):
            fixed = expr[: ops[0].end()] + "(" + expr[ops[0].end() :] + ")"
        elif len(ops) == 2 and ops[0][0] == " || " and ops[1][0] == " && ":
            fixed = "(" + expr[: ops[1].start()] + ")" + expr[ops[1].start() :]
        elif (
            len(ops) == 1
            and ops[0][0] == " || "
            and code.startswith("(")
            and code[: ops[0].start()].endswith(")")
            and code.count(" && ") == 1
        ):
            split = code.find(" && ")
            if split >= ops[0].start():
                continue
            left, right = expr[1:split], expr[split + 4 : ops[0].start() - 1]
            fixed = left + " && (" + right + expr[ops[0].start() :] + ")"
        else:
            continue
        yield s[:start] + fixed + s[start + len(expr) :]


def switch_variants(s, reference=None):
    """Try local scopes and switch exits lost in DeNCS output."""
    # A final break emits a JMP even when the next instruction ends the
    # switch. A return can also move the cleanup of the selector before it.
    code = mask(s)
    last = re.search(r"(?m)^[ \t]*(break|return);[ \t]*\n(?=\s*}\s*}\s*\Z)", code)
    if (
        last
        and reference
        and "void main()" in code
        and "switch (" in code
        and "case " in code
    ):
        # A final break is already correct if it jumps to the selector cleanup.
        # Case locals can add a skipped MOVSP before the selector cleanup.
        # Main's own locals may need a further MOVSP before RETN.
        # A reachable helper may have its own switch after main's RETN.
        _, main_end = scan_main(reference)
        ends_in_break = bool(
            re.search(
                rb"(?:\x1d\x00\x00\x00\x00\x06|\x1d\x00\x00\x00\x00\x0c\x1b\x00....)"
                rb"\x1b\x00\xff\xff\xff\xfc(?:\x1b\x00....)?\x20\x00\Z",
                reference[:main_end],
                re.S,
            )
        )
        if (last[1] == "break") == ends_in_break:
            last = None
    else:
        last = None
    if last:
        if last[1] == "break":
            yield s[: last.start()] + s[last.end() :]
        else:
            candidate = s[: last.start(1)] + "break" + s[last.end(1) :]
            yield re.sub(
                r"(?m)^ (?=\S|\t)",
                "",
                candidate.removeprefix("// Byte code does not match\n\n"),
            )
    if "Partial binary match." in s and "switch (" in mask(s):
        # Jump out before discarding the case local. Preserve the warning
        # about the original stack imbalance even when compilation matches.
        for m in re.finditer(r"(?m)^(\t+)\t}\n\1break;", s):
            out = s[: m.start()] + m[1] + "\t\tbreak;\n" + m[1] + "\t}" + s[m.end() :]
            yield out.replace(
                "Manual reconstruction. Partial binary match.",
                "Manual reconstruction.",
                1,
            )
    if not s.startswith("// Byte code does not match\n") or "switch (" not in s:
        return
    s = s.split("\n", 1)[1].lstrip("\n")
    code = mask(s)
    cases = re.finditer(
        r"(?m)^(\t+)case \d+:\n((?:\1\t(?!break;)[^{}\n]*\n)+?)\1\tbreak;\n", code
    )
    for case in cases:
        if not re.search(
            r"\b(?:object|effect|int|vector|location|float|string) \w+", case[2]
        ):
            continue
        begin, end = case.start(2), case.end()
        block = "".join("\t" + line for line in s[begin:end].splitlines(True))
        scoped = s[: begin - 1] + " {\n" + block + case[1] + "}\n" + s[end:]
        if '"MAL_TURNINTO_REMOTE"' in s and "SwitchPlayerCharacter((-1))" in code:
            scoped = replace(
                scoped,
                {
                    "sub1": "SwitchToPlayer",
                    "sub2": "ReturnToRemote",
                    "oPortcullis2": "oPortcullis",
                },
            )
        yield scoped

    # The BIF influence scripts supply the names. The module variant skips
    # the final assignment on every branch, so adding a default changes NCS.
    if "ModifyInfluence(nParam1," in code and "break;\n\t\t\tnParam2 = int3;" in code:
        yield replace(
            s.replace("nParam2 = int3;", "int8 = int2;"),
            {
                "int1": "nInfluenceLow",
                "int2": "nInfluenceMedium",
                "int3": "nInfluenceHigh",
                "nParam1": "nNPC",
                "nParam2": "nImpact",
                "int8": "nInfluenceChange",
            },
        )

    # Case zero and the default share a target. The assigned actions run
    # after the switch regardless of which character repaired the speeder.
    if '"airtaxi"' in s and "case 0:" in code and "oPC = GetFirstPC();" in code:
        start = code.find("\t\t\tAssignCommand(oPC, ClearAllActions());")
        end = code.find("\t\tdefault:\n\t}", start)
        if 0 < start < end:
            prefix = s[:start].replace("\t\tcase 0:", "\t\tdefault:\n\t\tcase 0:")
            actions = re.sub(r"(?m)^\t\t", "", s[start:end])
            out = prefix + "\t}\n" + actions + s[end + len("\t\tdefault:\n\t}\n") :]
            yield replace(out, {"int3": "nAnimation", "oPC": "oMechanic"})


def location_scene(s, reference):
    """Read straight-line TSL switch arms, including nested stored actions."""
    import struct

    if '"sp_pc_end1"' not in s or b"a_sithass_die" not in reference:
        return
    # Keep the scope of the two start locations across case labels. The
    # original second companion jumps to the start location again in case 1.
    names = iter(
        "nParam1 oNPC lPC lPM1 lPM2 lStart lStart2 oSion lSionStart lSionEnd lAssassinEnd lSpawn1 lMove1 lSpawn2 lMove2 oAssassin1 oAssassin2 lExit lExit1 lExit2 oSion oAssassin lTarget".split()
    )
    actions = {
        6: "AssignCommand",
        7: "DelayCommand",
        9: "ClearAllActions",
        10: "SetFacing",
        13: "SetPartyLeader",
        40: "ActionPlayAnimation",
        46: "PlaySound",
        133: "EffectDeath",
        142: "Vector",
        200: "GetObjectByTag",
        214: "ActionJumpToLocation",
        215: "Location",
        220: "ApplyEffectToObject",
        243: "CreateObject",
        313: "JumpToLocation",
        382: "ActionForceMoveToLocation",
        421: "SetLightsaberPowered",
        548: "GetFirstPC",
        577: "GetPartyMemberByIndex",
        719: "SetGlobalFadeIn",
        768: "GetScriptParameter",
    }

    def number(raw):
        value = struct.unpack(">f", raw)[0]
        for digits in range(1, 11):
            spelling = f"{value:.{digits}f}"
            if struct.pack(">f", float(spelling)) == raw:
                return spelling
        raise ValueError

    def read(pos, n):
        if pos < 0 or pos + n > len(reference):
            raise ValueError
        return int.from_bytes(reference[pos : pos + n], "big", signed=True)

    out = ["void main() {"]
    slots = []
    depth = 1

    def line(text):
        out.append("\t" * depth + text)

    def statements(i, end, level=0):
        nonlocal depth
        if level > 2:
            raise ValueError
        stored = level > 0
        values = []
        pending = {}
        deferred = []
        while i < end:
            op, ty = reference[i : i + 2]
            i += 2
            if op == 2:
                name = next(names)
                if name == "oSion":
                    line("{")
                    depth += 1
                pending[name] = {3: "int", 6: "object", 18: "location"}[ty]
                slots.append(name)
            elif op == 3:
                index = (read(i, 4) // 4) + len(values)
                if index >= 0 or read(i + 4, 2) != 4:
                    raise ValueError
                values.append(slots[index])
                i += 6
            elif op == 4:
                if ty == 5:
                    size = read(i, 2)
                    if size < 0:
                        raise ValueError
                    text = reference[i + 2 : i + 2 + size].decode("ascii")
                    if not re.fullmatch(r"\w+", text):
                        raise ValueError
                    values.append('"' + text + '"')
                    i += 2 + size
                elif ty in (3, 4):
                    values.append(
                        number(reference[i : i + 4]) if ty == 4 else str(read(i, 4))
                    )
                    i += 4
                else:
                    raise ValueError
            elif op == 44:
                jump = i + 8
                target = jump + read(jump + 2, 4)
                if (
                    target <= jump + 8
                    or target > end
                    or reference[jump : jump + 2] != b"\x1d\x00"
                ):
                    raise ValueError
                deferred.append(statements(jump + 6, target - 2, level + 1))
                i = target
            elif op == 5:
                action = read(i, 2)
                count = reference[i + 2]
                i += 3
                args = [values.pop() for _ in range(count - int(action in (6, 7)))]
                if action in (6, 7):
                    args.append(deferred.pop())
                if action == 13 and args == ["-1"]:
                    args = ["0xFFFFFFFF"]
                if action == 243 and args[0] == "1":
                    args[0] = "OBJECT_TYPE_CREATURE"
                if action == 220 and args[0] == "2":
                    args[0] = "DURATION_TYPE_PERMANENT"
                for index in {382: [1], 421: [1, 2, 3], 133: [0, 1, 2]}.get(action, []):
                    args[index] = {"1": "TRUE", "0": "FALSE"}[args[index]]
                call = actions[action] + "(" + ", ".join(args) + ")"
                if action in (133, 142, 200, 215, 243, 548, 577, 768):
                    values.append(call)
                elif stored and i == end:
                    return call
                else:
                    line(call + ";")
                    if action == 13 and reference[i : i + 6] == bytes.fromhex(
                        "1b00fffffffc"
                    ):
                        i += 6
            elif op == 1 and not stored:
                name = slots[read(i, 4) // 4 + len(values)]
                prefix = pending.pop(name) + " " if name in pending else ""
                line(prefix + name + " = " + values.pop() + ";")
                if reference[i + 6 : i + 12] != bytes.fromhex("1b00fffffffc"):
                    raise ValueError
                i += 12
            elif op == 27 and not stored and depth == 4:
                count = -read(i, 4) // 4
                if not 0 < count < len(slots):
                    raise ValueError
                del slots[-count:]
                depth -= 1
                line("}")
                i += 4
            else:
                raise ValueError
        if stored or values or pending or deferred or i != end:
            raise ValueError

    try:
        match = re.search(
            rb"\x03\x01....\x00\x04(?:\x03\x01\xff\xff\xff\xfc\x00\x04\x04\x03....\x0b\x20\x25\x00....){5}\x1d\x00....",
            reference,
            re.S,
        )
        if not match:
            return
        statements(21, match.start())
        line("switch (" + slots[read(match.start() + 2, 4) // 4] + ") {")
        slots.append("switch")
        labels = []
        for i in range(match.start() + 8, match.end() - 6, 22):
            labels.append((read(i + 10, 4), i + 16 + read(i + 18, 4)))
        if labels[0][1] != match.end():
            return
        ends = [p for _, p in labels[1:]] + [
            match.end() - 6 + read(match.end() - 4, 4) - 6
        ]
        for (value, start), end in zip(labels, ends):
            depth = 2
            line(f"case {value}:")
            depth = 3
            if reference[end - 6 : end - 4] != b"\x1d\x00":
                return
            statements(start, end - 6)
            line("break;")
        yield "\n".join(out + ["\t}", "}"]) + "\n"
    except (
        ValueError,
        IndexError,
        KeyError,
        StopIteration,
        struct.error,
        OverflowError,
        RecursionError,
    ):
        return


def academy_treasure(s, folder, reference):
    """Recover the academy's earlier reward table and its lightsaber quest caller."""
    if (
        '"cage_jedi"' not in s
        or "sub1(13, 140)" not in mask(s)
        or len(reference) < 1933
        or reference[21:977] != reference[977:1933]
        or not reference.startswith(utility_initializers(), 21)
        or b"d_tool_" not in reference
    ):
        return

    def source(stem):
        p = folder / (stem + ".nss")
        return p.read_text("latin1") if p.is_file() else ""

    quest = source("a_give_quest_ls")
    header = source("k_inc_treas_k2")
    if (
        'GetGlobalNumber("G_PC_LEVEL")-2+Random(5)' not in quest
        or "string GetTreasureSpecific (" not in header
        or "// determines the exact bundle" not in header
        or "// generates the base item tag" not in header
    ):
        return
    # The NCS initializes the entire table twice. The second set of names
    # is inferred, as include guards would otherwise suppress the duplicate.
    table = []
    for stem in ("k_inc_utility", "k_inc_treasure"):
        for name, value in re.findall(r"(?m)^int\s+(\w+)\s*=\s*([^;]+);", source(stem)):
            table.append(f"int {name}_Early = {value};")
    if len(table) != 43:
        return
    header = header.replace("d_utility_", "d_tool_")
    header = header[header.index("// generates the base item tag") :]
    header = (
        '#include "k_inc_q_crystal"\n#include "k_inc_treasure"\n\n'
        "// This revision initializes the same 43 globals twice.\n"
        + "\n".join(table)
        + "\n\n"
        + header
    )

    def selector(name, values):
        def roll(group):
            return (
                "switch (Random(3)) {\n"
                + "".join(
                    f'            case {i}: sItemLevel = "{v}"; break;\n'
                    for i, v in enumerate(group)
                )
                + "        }"
            )

        return f"""string {name}(string sItemLevel) {{
    int nRoll = Random(100) + 1;
    if (nRoll <= 50) {{
        sItemLevel = "0" + IntToString(Random(4) + 1);
    }}
    else if (nRoll > 50 && nRoll <= 80) {{
        {roll(values[:3])}
    }}
    else {{
        {roll(values[3:])}
    }}
    return sItemLevel;
}}

"""

    header = header[: header.index("// determines the exact bundle")]
    colors = [
        v.decode("ascii") for v in re.findall(rb"\x04\x05\x00\x02([0-9]{2})", reference)
    ]
    if len(colors) != 12:
        return
    helper = selector("GetSaberColor", colors[:6]) + selector(
        "GetCrystalColor", colors[6:]
    )
    header = header.replace(
        "// returns the tag of the item found.",
        helper + "// returns the tag of the item found.",
    )

    def case(m):
        n = int(m[1])
        s = m[0]
        if n in (141, 142, 143, 245):
            fn = "GetCrystalColor" if n == 245 else "GetSaberColor"
            s = f"case {n}:\n                                      sItemLevel = {fn}(sItemLevel);\n                                      break;"
        if n in (211, 212, 213, 221, 222, 223, 341, 342, 343, 344):
            s = s.replace(
                "sItemLevel = IntToString",
                "if(nItemLevel<1) nItemLevel = 1;\n                                      sItemLevel = IntToString",
            )
        if n in (241, 242, 243):
            s = s.replace("nItemLevel-6", "nItemLevel-5")
        if n == 441:
            s = s.replace("nItemLevel / 2;", "nItemLevel;").replace(
                "if(nItemLevel < 1) nItemLevel = 1;",
                "if(nItemLevel < 2) nItemLevel = 2;",
            )
        if n == 245:
            s += """\n                                case 321:
                                      if(nItemLevel<1) nItemLevel = 1;
                                      if(nItemLevel == 3) nItemLevel = 2;
                                      sItemLevel = IntToString(nItemLevel);
                                      if(nItemLevel < 10) sItemLevel = "0" + sItemLevel;
                                      break;"""
        return s

    i = header.index("string GetTreasureSpecific (")
    header = header[:i] + re.sub(
        r"case (\d{3}):.*?break;", case, header[i:], flags=re.S
    )
    body = quest.partition("void main()")[2].partition("{")[2].rpartition("}")[0]
    if not body or "\x00" in header + body:
        return
    caller = [
        '#include "k_inc_tres_702"',
        "",
        "void main() {",
        '\tobject oCage = GetObjectByTag("cage_jedi");',
        "\tif (!GetLocalBoolean(oCage, 40)) {",
        "\t\tSetLocalBoolean(oCage, 40, TRUE);",
    ]
    depth = 2
    for line in body.splitlines():
        text = line.strip()
        if not text:
            continue
        if text == "}":
            depth -= 1
        caller.append("\t" * depth + text)
        if text == "{":
            depth += 1
    caller.extend(["\t}", "}"])
    return encode_source(header.expandtabs(4).rstrip()), "\n".join(caller) + "\n"


def tsl_merchant_treasure(source, path, library):
    """Recover the treasure library without moving the store's inventory choices."""
    stock = "k_inc_treas_k2"
    if (
        not path.stem.startswith("a_stock")
        or "#include" in source
        or stock not in library.files
        or "CreateItemOnObject(" not in source
    ):
        return
    code = mask(source)
    defs = {f: (sig, body, pos) for f, sig, body, pos in functions(code)}
    if "main" not in defs:
        return
    names = {}
    locals = []
    for f, (sig, body, _) in defs.items():
        if f == "main":
            continue
        if not re.fullmatch(r"sub\d+", f):
            return
        hits = library.index[signature(sig, body, defs)]
        choices = [name for inc, name in hits if inc == stock]
        if set(choices) == {"GetTreasureNormal", "GetTreasureRare"}:
            choices = ["GetTreasureRare" if re.search(r"\+\s*5\b", body) else "GetTreasureNormal"]
        if len(choices) == 1:
            names[f] = choices[0]
        elif ("k_inc_quest_hk", "GiveHKPart") in hits and '"hkpart0"' in source:
            pos = defs[f][2]
            raw = source[pos : code.index("{", pos) + len(body) + 2].strip()
            if re.search(r'string \w+ = "";', raw):
                names[f] = "StockHKPartOnSelf"
                locals.append(replace(raw, {
                    "int1": "nPartIndex", "stringParam1": "sRequestedRecipient",
                    "string1": "sPartPrefix", "string2": "sPartResRef",
                    "string3": "sRecipientTag", "object1": "oPart",
                    "object2": "oRecipient",
                }))
            else:
                names[f] = "GiveHKPart"
        else:
            return
    main = replace(source[defs["main"][2]:].strip(),names)
    if not names or re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(main)):
        return
    numbered = {
        "int2": "nItemLevel", "int3": "nBundleMarker", "int4": "nStackSize",
        "string1": "sItemTemplate",
    }
    if all(re.search(r"\b" + name + r"\b", main) for name in numbered):
        if ("int2++" in main and "int3 = FindSubString(" in main and 'GetSubString(' in main):
            main = replace(main, numbered)
    if locals:
        main = replace("\n\n".join(locals), names) + "\n\n" + main
    if "GiveHKPart" in names.values():
        yield '#include "k_inc_quest_hk"\n\n' + main + "\n"
        if "k_inc_quest_hk_old" in library.files:
            yield '#include "k_inc_quest_hk_old"\n\n' + main + "\n"

    else:
        for include in (stock, "k_inc_tres_old"):
            if include in library.files:
                yield f'#include "{include}"\n\n' + main + "\n"


def tsl_treasure_header(folder):
    """Recover the revision before the three saber index corrections."""
    path = folder / "k_inc_treas_k2.nss"
    if not path.is_file():
        return
    s = path.read_text("latin1")
    if "\0" in s or "GetTreasureSpecific" not in s:
        return
    for item in (141, 142, 143):
        pattern = (
            rf"(?m)(^[ \t]*case {item}:\s*\n[ \t]*nItemLevel = \(nItemLevel - 3\)/3;\s*\n)"
            r"[ \t]*// no number 6[ \t]*\n[ \t]*if\(nItemLevel == 6\) nItemLevel = 5;[ \t]*\n"
        )
        s, count = re.subn(pattern, r"\1", s)
        if count != 1:
            return
    # The color crystal branch still skips cyan in the earlier scripts.
    if s.count("if(nItemLevel == 6) nItemLevel = 5;") != 1:
        return
    return encode_source(
        "// Reconstructed TSL treasure revision before the saber index corrections.\n"
        + s.expandtabs(4)
    )


def tsl_treasure_caller(s):
    directive = '#include "k_inc_treas_k2"'
    if directive in s:
        return s.replace(directive, '#include "k_inc_tres_old"')


def treasure_header(folder, reference):
    """Reconstruct the pre-March 15 treasure table from K1 roll comparisons."""
    stock = folder / "k_inc_treasure.nss"
    if not stock.is_file():
        return
    source = stock.read_text("latin1")
    if "removed parts and spikes from tables" not in source or "\0" in source:
        return
    # CONST string, CPDOWNSP, MOVSP, RSADDI, CONST upper, CONST lower.
    pattern = re.compile(
        rb"\x04\x05\x00(.) (\w+) \x01\x01.{6} \x1b\x00.{4} "
        rb"\x02\x03\x04\x03(.{4})\x04\x03(.{4})",
        re.S | re.X,
    )
    rolls = []
    for size, item, upper, lower in pattern.findall(reference):
        lo, hi = int.from_bytes(lower, "big"), int.from_bytes(upper, "big")
        if size[0] != len(item) or not 0 <= lo <= hi < 100:
            return
        rolls.append((item.decode("ascii"), lo, hi))
    if not rolls:
        return

    def restore(match):
        block = match[0][2:-2]
        if '"g_i_parts01"' not in block:
            return match[0]
        # The civilian block also contains unused clothing entries.
        if "G_A_CLOTHES" in block:
            start = block.find('sTemplate = "g_i_progspike01"')
            if start < 0:
                return match[0]
            block = block[start:]
        return block.strip()

    source = re.sub(r"/\*.*?\*/", restore, source, flags=re.S)
    entries = list(
        re.finditer(
            r'sTemplate\s*=\s*"(\w+)";\s*if\(SWTR_InRange\(iRoll,\s*(\d+,\s*\d+)\)',
            source,
        )
    )
    if [entry[1] for entry in entries] != [item for item, _, _ in rolls]:
        return
    for entry, (_, lo, hi) in reversed(list(zip(entries, rolls))):
        source = source[: entry.start(2)] + f"{lo},{hi}" + source[entry.end(2) :]
    source = re.sub(r'(?m)^[ \t]*sTemplate = "', '      sTemplate = "', source)
    source = source.replace(
        "//  March 15, 2003  J.B.\n//      removed parts and spikes from tables",
        "// Reconstructed before the March 15, 2003 removal of parts and spikes.",
    )
    return encode_source(source)


def treasure_caller(s):
    if "SWTR_PopulateTreasure(" not in mask(s) or '#include "k_inc_treasure"' not in s:
        return
    return s.replace('#include "k_inc_utility"', '#include "k_inc_util_old"').replace(
        '#include "k_inc_treasure"', '#include "k_inc_tres_old"'
    )


def early_combat(s, folder, reference):
    """Use diagnostic strings to distinguish two K1 combat revisions."""
    if (
        b"START DETERMINE COMBAT ROUND" not in reference
        or b"Spell Effect 22" in reference
    ):
        return
    diagnostics = [
        marker in reference
        for marker in (
            b"Terminating AI from Shields",
            b"Forcefield Search Fallthrough",
            b"Grenade AI Fall Through",
        )
    ]
    if any(diagnostics) and not all(diagnostics):
        return
    revision = "mid" if all(diagnostics) else "early"
    out = s
    for owner, short in (
        ("generic", "gen"),
        ("man", "man"),
        ("end", "end"),
        ("unk", "unk"),
        ("tat", "tat"),
    ):
        old = f'#include "k_inc_{owner}"'
        name = f"k_inc_{short}_{revision}"
        if old in out and (folder / (name + ".nss")).is_file():
            out = out.replace(old, f'#include "{name}"')
    if out == s:
        return
    warning = "Bytecode match for main function, mismatch in include functions due to changes in k_inc_generic during development."
    out = out.removeprefix("// Bytecode does not match. " + warning + "\n\n")
    out = out.removeprefix("// " + warning + "\n\n").replace(" " + warning, "")
    out = re.sub(r"(?m)^ +(?=\t|void main|})", "", out)
    out = out.replace(
        "// Byte code does not match. Original appears to use an earlier version of ActionStartConversation",
        "// Original appears to use an earlier version of ActionStartConversation",
        1,
    ).removeprefix("// Byte code does not match\n")
    out = re.sub(r"(?m)^[ \t]+$", "", out).lstrip("\n")
    yield out
    # Other Star Forge phase scripts retain the drain guard and alternate
    # between the two invisible speakers. Test each binding against NCS.
    if '"STA_MALAK_DRAIN"' in out and '"sta_jedi_conv"' in out:
        if "nDrain != FALSE" in mask(out):
            yield out.replace("nDrain != FALSE", "nDrain != TRUE")
        duplicate = 'object oInvis1 = GetObjectByTag("sta_invis_conv_2", 0);'
        if duplicate in out and "oInvis2" not in mask(out):
            fixed = out.replace(duplicate, duplicate.replace("oInvis1", "oInvis2"))
            calls = list(
                re.finditer(
                    r"AssignCommand\(oInvis1, ActionStartConversation\(oInvis1,",
                    mask(fixed),
                )
            )
            if 1 <= len(calls) <= 4:
                for choice in range(1 << len(calls)):
                    candidate = fixed
                    for index, call in enumerate(calls):
                        if choice & (1 << index):
                            candidate = (
                                candidate[: call.start()]
                                + call[0].replace("oInvis1", "oInvis2")
                                + candidate[call.end() :]
                            )
                    yield candidate
    if '#include "k_inc_gen_early"' in out and '#include "k_inc_utility"' not in out:
        for candidate in ordered_globals(
            s.replace('#include "k_inc_generic"\n', ""), reference
        ):
            if '#include "k_inc_utility"' in candidate:
                yield candidate.replace('"k_inc_generic"', '"k_inc_gen_early"')

    # Preserve the order of a group of locals when their initializers all
    # follow the change of faction in the reference.
    block = re.search(
        r"(?m)^((?:\tobject \w+ = [^;\n]+;\n)+)\n(\tChangeToStandardFaction\(OBJECT_SELF, [^;]+;\n)\n",
        out,
    )
    if block:
        yield out[: block.start()] + block[2] + "\n" + block[1] + "\n" + out[
            block.end() :
        ]

    # A decompiler may hoist a local above other actions. Try its first use
    # in the same block, keeping the declaration above any nested scopes.
    for name in ("oCarth", "oPC", "oSaber"):
        code = mask(out)
        decl = re.search(r"(?m)^\tobject " + name + r" = [^;\n]+;\n", code)
        if not decl:
            continue
        use = re.search(r"\b" + name + r"\b", code[decl.end() :])
        if not use:
            continue
        pos = code.rfind("\n", 0, decl.end() + use.start()) + 1
        if pos <= decl.end() or not re.match(r"\t(?:if |DelayCommand\()", code[pos:]):
            continue
        between = code[decl.end() : pos]
        if between.count("{") != between.count("}"):
            continue
        out = (
            out[: decl.start()]
            + out[decl.end() : pos].lstrip("\n")
            + out[decl.start() : decl.end()]
            + "\n"
            + out[pos:]
        )
        yield out


def pillar_main(s, folder, generic_first):
    """Identify reachable helper calls in a flattened Korriban encounter."""
    code = mask(s)
    names = {}
    main = None
    roots = ["k_inc_kor39"]
    if generic_first:
        roots.insert(0, "k_inc_generic")
    for name, sig, body, start in functions(code):
        opening = code.index("{", start)
        raw = s[opening + 1 : opening + 1 + len(body)]
        if name == "main":
            main = s[start : opening + len(body) + 2].strip()
        elif "START DETERMINE COMBAT ROUND" in raw and sig == ("void", ("object",)):
            names[name] = "GN_DetermineCombatRound"
        elif "AurPostString(" in body and "ShipBuild(" in body:
            names[name] = "Db_PostString"
        elif 'SetGlobalNumber("KOR39_SITH_HOSTILE",' in raw:
            names[name] = "SetSithHostile"
        elif 'return GetGlobalNumber("KOR39_SITH_HOSTILE");' in raw:
            names[name] = "GetSithHostile"
        elif 'return GetGlobalNumber("KOR_PILLARR");' in raw:
            names[name] = "GetRightPillar"
        elif (
            sig == ("void", ("string", "string", "object"))
            and "ActionStartConversation(" in body
            and "GetPartyMemberByIndex(" in body
        ):
            names[name] = "UT_NPC_InitConversation"
        elif re.fullmatch(r"\s*return sub\d+\(OBJECT_SELF, intGLOB_1\);\s*", body):
            names[name] = "GetFlag"
        elif re.fullmatch(r"\s*sub\d+\(OBJECT_SELF, intGLOB_1, intParam1\);\s*", body):
            names[name] = "SetFlag"
    if not main:
        return
    names.update(
        {
            "oKor39_yuthura": "oYuthura",
            "oKor39_utharwynn": "oUthar",
            "oKor39_kor36": "oDoorExit",
            "oKor39_dooracid": "oDoorAcid",
            "oK39_door_starmap": "oDoorStarMap",
            "oKor39_uthar": "oUthar",
            "oK39_door_trap3": "oDoor3",
            "oK39_door_trap4": "oDoor4",
        }
    )
    for var, item in re.findall(
        r'object (object\d+) = GetItemPossessedBy\(\w+, "(\w+)"\);', main
    ):
        label = {
            "G_W_DBLSBR002": "oUtharSaber",
            "g_w_lghtsbr02": "oYuthuraSaber",
            "g_w_shortsbr02": "oShortSaber",
        }.get(item)
        if label:
            names[var] = label
    for var in re.findall(
        r"object (object\d+) = GetItemInSlot\(4, oKor39_yuthura\);", main
    ):
        names[var] = "oYuthuraWeapon"
    if "GetUserDefinedEventNumber()" in main:
        names["int1"] = "nUser"
        for var, tag in re.findall(
            r'object (object\d+) = GetObjectByTag\("(kor39_kor36|kor39_dooracid|k39_door_starmap)", 0\);',
            main,
        ):
            names[var] = {
                "kor39_kor36": "oDoorExit",
                "kor39_dooracid": "oDoorAcid",
                "k39_door_starmap": "oDoorStarMap",
            }[tag]
        main = re.sub(r"SetLocked\((\w+), 0\);", r"SetLocked(\1, FALSE);", main)
    main = replace(main, names)
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+|object\d+)\b", mask(main)):
        return
    main = main.replace("GetFlag() == 0", "GetFlag() == FALSE").replace(
        "SetFlag(1);", "SetFlag(TRUE);"
    )
    main = re.sub(
        r"ChangeToStandardFaction\((\w+), 1\);",
        r"ChangeToStandardFaction(\1, STANDARD_FACTION_HOSTILE_1);",
        main,
    )
    main = re.sub(r"SetLocked\((\w+), 1\);", r"SetLocked(\1, TRUE);", main)
    if "Db_PostString(" in main:
        roots.append("k_inc_debug")
    variants = (
        ["k_inc_generic", "k_inc_gen_early", "k_inc_gen_mid"]
        if "GN_DetermineCombatRound(" in main
        else [None]
    )
    for variant in variants:
        includes = roots + ([variant] if variant else [])
        if all((folder / (inc + ".nss")).is_file() for inc in includes):
            yield "".join(
                f'#include "{inc}"\n' for inc in includes
            ) + "\n" + main + "\n"


def pillar_variants(s, folder, reference):
    """Match the tomb's ten initialized floats, independent of script names."""
    import struct

    header = folder / "k_inc_kor39.nss"
    if not header.is_file() or '#include "k_inc_kor39"' in s:
        return
    library = header.read_text("latin1")
    coords = re.findall(r"(?m)^float fPillar\w+ = ([\d.]+);", library)
    if len(coords) != 10:
        return
    init = b"".join(
        b"\x02\x04\x04\x04"
        + struct.pack(">f", float(x))
        + bytes.fromhex("01 01 ff ff ff f8 00 04 1b 00 ff ff ff fc")
        for x in coords
    )
    # The utility block and pillar floats are adjacent even when the
    # generic AI library contributes globals before both of them.
    offset = reference.find(utility_initializers() + init)
    if offset < 0:
        return
    generic_first = offset not in (21, 23)

    if "floatGLOB_1" in mask(s):
        yield from pillar_main(s, folder, generic_first)
        return

    # Compare complete simple accessor bodies, normalizing the parameter only.
    def accessors(text):
        code = mask(text)
        for name, sig, body, start in functions(code):
            opening = code.index("{", start)
            end = opening + len(body) + 2
            raw = text[opening + 1 : end - 1]
            if sig[1] == ("int",):
                arg = code[start:opening].split("(")[1].split(")")[0].split()[-1]
                raw = replace(raw, {arg: "nValue"})
            if (
                sig[1] in ((), ("int",))
                and raw.count(";") == 1
                and ("Global" in raw or name in ("SetFlag", "GetFlag"))
            ):
                yield (sig, raw.strip()), name, start, end

    shared = {key: name for key, name, _, _ in accessors(library)}
    names = {}
    for key, name, start, end in reversed(list(accessors(s))):
        if key in shared:
            names[name] = shared[key]
            s = s[:start] + "\n" + s[end:]
    s = replace(s, names)
    s = re.sub(r'(?m)^\s*#include "k_inc_utility"\s*$', "\n", s)
    s = s.removeprefix("// Byte code does not match\n")
    s = re.sub(r"(?m)^ (?=\S|\t)", "", s)
    if '"KOR_START_FINAL"' in s:
        s = replace(s, {"location1": "lUthar", "location3": "lYuthura"})
    if "GetPiillarStart" in mask(s):
        s = replace(s, {"GetPiillarStart": "GetPillarStarted", "int1": "nUnused"})
    s = s.strip()
    s = (
        '#include "k_inc_kor39"\n'
        + ("" if s.startswith("#include") else "\n")
        + s
        + "\n"
    )
    s = re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", s)
    yield s
    if "ActionPlayAnimation(ANIMATION_PLACEABLE_" in mask(s):
        yield replace(
            s,
            {
                "ANIMATION_PLACEABLE_ACTIVATE": "PILLAR_ANIM_IN",
                "ANIMATION_PLACEABLE_DEACTIVATE": "PILLAR_ANIM_OUT",
            },
        )

    # Adjacent scripts declare the door and waypoint handles at first use.
    lines = s.splitlines()

    def before(source, target):
        matches = [l for l in lines if l.strip().startswith(source)]
        targets = [l for l in lines if l.strip().startswith(target)]
        if len(matches) == len(targets) == 1 and matches[0] != targets[0]:
            lines.remove(matches[0])
            lines.insert(lines.index(targets[0]), matches[0])

    if '"KOR_FINAL_TEST"' in s:
        for name in ("oDoorExit", "oDoorAcid", "oDoorStarMap"):
            before("object " + name + " =", "SetLocked(" + name + ",")
        before("object oWP_Exit =", 'SetGlobalNumber("KOR_FINAL_TEST"')
    elif '"KOR_START_FINAL"' in s:
        before('Db_PostString("Final Started"', "object oDoor =")
        for name in ("oUthar", "oYuthura"):
            before("object " + name + " =", "if ((!GetIsObjectValid(" + name + ")")
    elif '"k39_itm_cersaber"' in s:
        for name in ("oSaber", "oWP_Uthar", "oWP_Yuthura"):
            before("object " + name + " =", "object oUthar =")
        before("SetFlag(1);", "object oDoor =")
    out = re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", "\n".join(lines) + "\n")
    if out != s:
        yield out


def hrakert_station(s, folder, reference):
    """Recover the Manaan include and the party loop at the Hrakert airlock."""
    if not (folder / "k_inc_man.nss").is_file():
        return
    if (
        reference[3362:3375] != b"man27_visstm0"
        or reference[3395:3407] != b"man26_repdip"
    ):
        return

    include = '#include "k_inc_man"'
    if include not in s:
        if '#include "k_inc_utility"' in s and re.fullmatch(
            r'\s*#include "k_inc_utility"\s+void main\(\)\s*\{\s*UT_RestoreParty\(\);\s*\}\s*',
            s,
        ):
            yield s.replace('#include "k_inc_utility"', include)
        elif (
            "NoClicksFor(0.8);" in s
            and "SetPartyLeader(NPC_PLAYER);" in s
            and "GetPartyMemberByIndex(0) == GetFirstPC()" in s
            and s.count("ActionStartConversation(GetFirstPC()") == 2
        ):
            yield include + "\n\n" + s
        return

    if "DonSuits();" not in s or '"manm28ad"' not in s:
        return
    old = "while (nIndex < 3)"
    if s.count(old) != 1 or s.count("\t\t\tnIndex++;") != 1:
        return
    out = s.replace(old, "for (nIndex; nIndex < 3; nIndex++)")
    out = out.replace("\t\t\tnIndex++;\n", "").replace("\t//nIndex;\n", "")
    out = out.replace("int int2;", "int nReserved;").replace(
        "nIdx != NPC_PLAYER", "nIdx != -1"
    )
    yield re.sub(r"\n(?:[ \t]*\n)+", "\n\n", out)


def module_variants(s, folder, reference):
    """Use only helper definitions and historical headers present in the library."""
    if (
        '#include "k_inc_man"' in s
        and (folder / "k_inc_man_old.nss").is_file()
        and all(
            b"\x04\x03" + time.to_bytes(4, "big") in reference
            for time in (2382, 2325, 2250, 2248)
        )
    ):
        yield s.replace('#include "k_inc_man"', '#include "k_inc_man_old"')
    if "void SetShaarGlobal(" not in s:
        return
    include = folder / "k_inc_kor33.nss"
    if not include.is_file():
        return
    helper = include.read_text("latin1").split("\n", 1)[-1].strip()
    if not helper.startswith("void SetShaarGlobal(") or helper not in s:
        return
    out = s.replace(helper, '#include "k_inc_kor33"', 1)
    out = re.sub(r"^// Likely used a Korriban include[^\n]*\n\n", "", out)
    out = out.replace('\n\n#include "k_inc_kor33"', '\n#include "k_inc_kor33"')
    yield out
    walk = out.replace("ActionMoveToObject(oWP, TRUE)", "ActionMoveToObject(oWP)")
    if walk != out:
        yield walk


def swoop_damage(s):
    """Separate the gear switch from the damage code that follows it."""
    if not s.startswith("// Could not recompile\n") or "int intGLOB_48 = 84;" not in s:
        return
    code = mask(s)
    start = code.find("int StartingConditional()")
    body = code.find("\t\t\t\tSWMG_SetPlayerSpeed(float18);", start)
    end = code.rfind("\t\t\t\tbreak;\n")
    if not 0 < start < body < end or "SWMG_SetFollowerHitPoints(" not in code[body:end]:
        return
    # The stock support include emits the same 48 globals in this order.
    prefix = s[start:body].replace("\t\t\tcase 1:", "\t\t\tdefault:\n\t\t\tcase 1:")
    actions = re.sub(r"(?m)^\t\t", "", s[body:end])
    out = prefix + "\t\t}\n" + actions + "\t}\n"
    names = {
        "intGLOB_12": "SW_NUMBER_HEALERAI_THRESHOLD",
        "object1": "oPlayer",
        "object5": "oSwoop",
        "oDamage": "oSound",
        "location1": "lImpact",
        "struct2": "vPosition",
        "nGlobal": "nGear",
        "float14": "fSpeedScale",
        "float16": "fAccelScale",
        "float18": "fSpeed",
        "float19": "fMinSpeed",
        "float20": "fMaxSpeed",
        "float21": "fAcceleration",
    }
    for gear in range(1, 6):
        names[f"float{gear + 3}"] = f"fSpeed{gear}"
        names[f"float{gear + 8}"] = f"fAccel{gear}"
    hit = "SWMG_AdjustFollowerHitPoints(" in code[end:]
    if hit:
        # The damage local is popped before the return value is assigned.
        pos = out.find("\tint int1 = 100;")
        if pos < 0:
            return
        adjustment = s[end:].splitlines()[1].strip()
        if not adjustment.startswith("SWMG_AdjustFollowerHitPoints("):
            return
        scoped = out[pos:] + "\t" + adjustment + "\n"
        out = out[:pos] + "\t{\n" + re.sub(r"(?m)^(?=\t)", "\t", scoped) + "\t}\n"
        names["int1"] = "nDamage"
    else:
        names.update(int4="nDamage", int5="nOldGear")
    for index, name in zip(
        (5, 6, 7, 10, 12) if hit else (7, 8, 9, 12, 14),
        ("nNewGear", "nSpeedUpgrade", "nAccelUpgrade", "nHitPoints", "nRemainingHP"),
    ):
        names[f"int{index}"] = name
    return '#include "k_inc_gensupport"\n\n' + replace(out, names) + "\treturn 0;\n}\n"


def swoop_vectors(s):
    """DeNCS emitted the tunnel bounds in stack order on both games."""
    if not s.startswith("// Byte code does not match\n"):
        return
    code = mask(s)
    if "SWMG_GetPlayerSpeed()" not in code or '"MIN_RACE_GEAR"' not in s:
        return
    number = r"(\d+\.\d+)"
    pattern = r"\bSWMG_SetPlayerTunnelPos\(\[" + ",".join([number] * 3) + r"\]\)"
    matches = list(re.finditer(pattern, code))
    if not matches:
        return
    for m in reversed(matches):
        s = s[: m.start(1)] + f"{m[3]}, {m[2]}, {m[1]}" + s[m.end(3) :]
    names = {
        "nGlobal": "nGear",
        "oEngine05": "oSound",
        "struct1": "vTunnelNeg",
        "struct2": "vPosition",
        "struct3": "vWideTunnelNeg",
        "float20": "fPositionY",
    }
    scaled = "TAR_SWOOP_ACCEL" in s
    for gear in range(1, 6):
        names[f"float{gear}"] = f"fSpeed{gear}"
        names[f"float{gear + 5 + scaled}"] = f"fAccel{gear}"
    if scaled:
        names["float6"] = "fAccelScale"
    if "SWMG_GetSwoopUpgrade(" in code:
        names.update(
            int1="nSpeedUpgrade",
            int2="nAccelUpgrade",
            float11="fSpeedScale",
            float13="fAccelScale",
        )
    for old, value in re.findall(
        r"\b(?:int|float) (\w+) = (nGlobal|SWMG_GetPlayerSpeed\(\));", code
    ):
        names[old] = "nOldGear" if value == "nGlobal" else "fSpeed"
    return replace(s.split("\n", 1)[1].lstrip("\n"), names)


def scan_main(reference):
    """Index the main routine's ACTION instructions, skipping stored commands."""
    if reference[:9] != b"NCS V1.0B" or reference[13:19] != bytes.fromhex(
        "1e 00 00 00 00 08"
    ):
        return {}, None
    i = 21
    actions = defaultdict(list)
    while i + 2 <= len(reference):
        op, ty = reference[i : i + 2]
        if op == 0x20:
            return actions, i + 2
        if op == 0x2A and reference[i + 2 : i + 8] == bytes.fromhex(
            "1e 00 00 00 00 10"
        ):
            # SAVEBP, then the wrapper's JSR to main.
            i += 18
        elif op == 0x2C:
            # STORE_STATE followed by JMP over the deferred action body.
            jump = i + 10
            if reference[jump : jump + 2] != b"\x1d\x00":
                return {}, None
            size = int.from_bytes(reference[jump + 2 : jump + 6], "big", signed=True)
            if size < 8 or reference[jump + size - 2 : jump + size] != b"\x20\x00":
                return {}, None
            i = jump + size
        elif op == 5:
            actions[reference[i + 2 : i + 5]].append(i)
            i += 5
        elif op == 4 and ty == 5:
            i += 4 + int.from_bytes(reference[i + 2 : i + 4], "big")
        elif op in (1, 3, 0x21, 0x26, 0x27):
            i += 8
        elif op in (4, 0x1B, 0x1D, 0x1E, 0x1F, 0x23, 0x24, 0x25, 0x28, 0x29):
            i += 6
        elif op in (0x0B, 0x0C) and ty == 0x24:
            i += 4
        elif op == 2 or 6 <= op <= 0x1A or op in (0x22, 0x2B, 0x2D):
            i += 2
        else:
            return {}, None
    return {}, None


def direct_actions(reference):
    return scan_main(reference)[0]


def order_scene_actions(s, reference):
    """Restore straight-line K1 scene statements using NCS ACTION positions."""
    # Only use action numbers with known K1 signatures. Nested actions are
    # emitted before their enclosing call, including stored commands.
    actions = {
        "AssignCommand": (6, 2),
        "DelayCommand": (7, 2),
        "ActionMoveToObject": (22, 3),
        "GetArea": (24, 1),
        "GetItemPossessedBy": (30, 2),
        "EffectDeath": (133, 2),
        "EffectVisualEffect": (180, 2),
        "EffectAssuredHit": (51, 0),
        "GetLocation": (213, 1),
        "TalentFeat": (302, 1),
        "ChangeToStandardFaction": (412, 2),
        "MusicBackgroundStop": (426, 1),
        "GetPartyMemberByIndex": (577, 1),
        "ActionTakeItem": (136, 2),
        "SetCommandable": (162, 2),
        "GetObjectByTag": (200, 2),
        "ActionWait": (202, 1),
        "ActionStartConversation": (204, 12),
        "ActionPauseConversation": (205, 0),
        "ActionResumeConversation": (206, 0),
        "ActionDoCommand": (294, 1),
        "SetLocked": (324, 2),
        "AddJournalQuestEntry": (367, 3),
        "GetFirstPC": (548, 0),
        "SetGlobalNumber": (581, 2),
        "SetLocalBoolean": (680, 3),
        "GivePlotXP": (714, 2),
    }
    code = mask(s)
    if (
        "GetObjectByTag(" not in code
        or "void main()" not in code
        or len(list(HEADER.finditer(code))) != 1
    ):
        return
    hits = direct_actions(reference)
    if not hits:
        return
    lines = s.splitlines()
    masked = code.splitlines()
    if len(masked) != len(lines):
        return
    occurrences = defaultdict(list)
    ranked = {}
    for i, line in enumerate(lines):
        match = re.fullmatch(
            r"([ \t]*)(?:(?:object|location|talent|effect) \w+\s*=\s*)?(\w+)\(.*\);[ \t]*",
            line,
        )
        if not match or ";" in line[:-1] or not masked[i].strip():
            continue
        indent, name = match.groups()
        if name not in actions:
            continue
        number, count = actions[name]
        key = number.to_bytes(2, "big") + bytes([count])
        tag = re.fullmatch(
            r'\s*object \w+\s*=\s*GetObjectByTag\("([^"]+)"(?:, 0)?\);\s*', line
        )
        if tag:
            raw = tag[1].encode("latin1")
            if len(raw) > 65535:
                continue
            marker = b"\x04\x05" + len(raw).to_bytes(2, "big") + raw
            offsets = [
                pos
                for pos in hits.get(key, [])
                if reference[pos - len(marker) : pos] == marker
            ]
            if len(offsets) == 1:
                ranked[i] = (indent, offsets[0])
        elif name != "GetObjectByTag":
            occurrences[key].append((i, indent))
    for key, rows in occurrences.items():
        if len(rows) == len(hits.get(key, [])):
            for (i, indent), pos in zip(rows, hits[key]):
                ranked[i] = (indent, pos)
    groups = []
    for i in sorted(ranked):
        if (
            not groups
            or ranked[groups[-1][-1]][0] != ranked[i][0]
            or any(l.strip() for l in lines[groups[-1][-1] + 1 : i])
        ):
            groups.append([])
        groups[-1].append(i)
    out = lines.copy()
    for group in groups:
        if not any("GetObjectByTag(" in lines[i] for i in group):
            continue
        for i, j in zip(group, sorted(group, key=lambda k: ranked[k][1])):
            out[i] = lines[j]
    if out != lines:
        yield "\n".join(out) + "\n"


def tusken_container(s, folder):
    """The earlier getter and setter use the area's first plot slot."""
    if not (folder / "k_inc_tusken.nss").is_file():
        return
    prefix = '#include "k_inc_tusken"\n\n'
    if "int GetTuskenContainerLocalEarly(" in s and "int StartingConditional()" in s:
        yield prefix + s[s.index("int StartingConditional()") :]
    if (
        "GetArea(objectParam2), intGLOB_1, intParam1" in mask(s)
        and "sub1(1, OBJECT_SELF);" in s
        and "intGLOB_151" in s
    ):
        yield prefix + "void main() {\n\tSetTuskenContainerLocalEarly(TRUE);\n}\n"


def historical_helpers(s, out, folder):
    """Select earlier helpers by the literals retained in the flattened body."""
    if not out:
        return
    if (
        '"K_STAR_MAP Before = "' in s
        and (folder / "k_inc_map_old.nss").is_file()
        and "UT_StarMap" in out
    ):
        header = '#include "k_inc_map_old"'
        if '#include "k_inc_utility"' in out:
            out = out.replace('#include "k_inc_utility"', header)
        else:
            out = out.replace("\n\nvoid main()", "\n" + header + "\n\nvoid main()")
        yield replace(
            out,
            {
                "UT_StarMap1VariableSet": "UT_StarMap1VariableSetEarly",
                "UT_StarMap4RunStarMap": "UT_StarMap4RunStarMapEarly",
            },
        )
    if (
        'return "05_8a";' in s
        and "ST_PlayGenericLanding()" in out
        and (folder / "k_inc_land_old.nss").is_file()
    ):
        yield out.replace('"k_inc_stunt"', '"k_inc_land_old"').replace(
            "ST_PlayGenericLanding()", "ST_PlayGenericLandingEarly()"
        )
    if (
        "GetArea(objectParam1), intGLOB_1)" in mask(s)
        and "GetTuskenContainerLocal(OBJECT_SELF)" in out
    ):
        helper = """int GetTuskenContainerLocalEarly(object oTarget = OBJECT_SELF) {
\treturn UT_GetPlotBooleanFlag(GetArea(oTarget), SW_PLOT_BOOLEAN_01);
}

"""
        yield out.replace(
            "int StartingConditional()", helper + "int StartingConditional()"
        ).replace(
            "GetTuskenContainerLocal(OBJECT_SELF)", "GetTuskenContainerLocalEarly()"
        )


def caller_locals(s):
    """Use a caller's initializer or its surviving debug text to name a local."""
    names = {}
    code = mask(s)
    for var, tag in re.findall(
        r'\bobject (object\d+) = GetObjectByTag\("kor37_bridge(\d+)"', s
    ):
        names[var] = "oBridge" + tag
    if "XP to be granted = " in s and "GetRunScriptVar()" in code:
        names.update(int1="nLevel", int3="nTargetXP", int4="nXPToGrant", int5="nIndex")
    if "ST_GetCurrentStarmapVisionRender()" in code:
        names["string1"] = "sRender"
    condition = re.search(
        r"\bint StartingConditional\(\)\s*\{\s*int (int\d+)\s*=\s*([^;]+);"
        r"\s*return \1;\s*\}",
        code,
    )
    if condition and re.search(r" (?:==|!=|&&|\|\||[<>]=?) ", condition[2]):
        names[condition[1]] = "bResult"
    if "UT_DeterminesItemCost(" in code and '"Module ID = "' in s:
        names.update(int1="nSpikeCost", nAmount="nSpikeCost")
    if "UT_DeterminesItemCost(" in code and '"Spikes = "' in s:
        names["int1"] = "nBaseSpikeCost"
    if "GetFreightRandomGlobal()" in code:
        names["int1"] = "nFreightRoll"
    if "GetKashyyykPazaakStateGlobal()" in code:
        names.update(int1="bResult", int2="nPazaakState")
    if "TAR_GetWearingSithArmor(" in code:
        names["int1"] = "bHasAccess"
    if "GetNearestObjectByTag(GetTag(OBJECT_SELF)" in code:
        names["object7"] = "oNearest"
    if '"sta_bastila"' in s and "object object9 = GetFirstPC()" in code:
        names.update(object5="oBastila", object7="oPlayer", object9="oPlayerToMove")
    for t, old in re.findall(r"\b(int|object) ((?:object|int)\d+);", code):
        if len(re.findall(r"\b" + old + r"\b", code)) == 1:
            names[old] = "nUnused" if t == "int" else "oUnused"
    taken = set(re.findall(r"\b\w+\b", code))
    return replace(
        s,
        {
            k: v
            for k, v in names.items()
            if v not in taken and list(names.values()).count(v) == 1
        },
    )


def animal_events(s, reference):
    """Reattach stacked case labels using the JNZ destinations in the dispatch."""
    if "switch (nRandom)" not in s or "UT_ReturnToBase(" not in s:
        return
    lines = s.splitlines()
    first = next((i for i, l in enumerate(lines) if l.strip() == "case 0:"), None)
    if first is None or not any(l.strip() == "return;" for l in lines[first:]):
        return
    stop = next(i for i, l in enumerate(lines) if i > first and l.strip() == "return;")
    if stop + 1 >= len(lines) or not lines[stop + 1].strip().startswith(
        "if ((nUser == 1002))"
    ):
        return
    labels = [i for i, l in enumerate(lines) if re.fullmatch(r"\s*case \d+:", l)]
    orphan = [i for i in labels if i > stop]
    if not orphan:
        return
    branches = list(
        re.finditer(rb"\x04\x03(.{4})\x0b\x20\x25\x00(.{4})", reference, re.S)
    )
    if [int.from_bytes(m[1], "big") for m in branches] != list(range(len(labels))):
        return
    groups = defaultdict(list)
    tab = lines[first].split("case")[0]
    for i, m in enumerate(branches):
        groups[m.start() + 8 + int.from_bytes(m[2], "big")].append(tab + f"case {i}:")
    blocks = []
    block = []
    for l in lines[first:stop]:
        if l.strip().startswith("case "):
            continue
        block.append(l)
        if l.strip() == "break;":
            blocks.append(block)
            block = []
    if len(blocks) < len(groups) or any(
        l.strip() != "break;" for b in blocks[len(groups) :] for l in b
    ):
        return
    body = lines[:first]
    for cases, block in zip(groups.values(), blocks):
        body.extend(cases)
        if any("object object1 =" in l for l in block):
            body.extend(
                [
                    tab + "{",
                    *[replace(l, {"object1": "oNearest"}) for l in block],
                    tab + "}",
                ]
            )
        else:
            body.extend(block)
    body.extend(lines[orphan[-1] + 1 : -1])
    body.append("\telse {")
    body.extend(l[len(tab) - 1 :] for l in lines[stop + 1 : orphan[0]])
    body.extend(["\t}", "}"])
    # A label can point directly at the switch cleanup with no break.
    if reference.startswith(b"\x1b\x00", max(groups)):
        last = body.index(tab + f"case {len(labels)-1}:")
        if body[last + 1].strip() == "break;":
            del body[last + 1]
    animations = {
        1: "LOOPING_PAUSE2",
        10: "LOOPING_GET_LOW",
        11: "LOOPING_GET_MID",
        100: "FIREFORGET_HEAD_TURN_LEFT",
        101: "FIREFORGET_HEAD_TURN_RIGHT",
        107: "FIREFORGET_TAUNT",
        108: "FIREFORGET_VICTORY1",
    }
    for i, line in enumerate(body):
        for n, name in animations.items():
            line = line.replace(
                f"ActionPlayAnimation({n},", f"ActionPlayAnimation(ANIMATION_{name},"
            )
        body[i] = line
    yield "\n".join(body) + "\n"


def early_waypoints(s, folder):
    """Recognize the pre-treasure generic globals and the nine-field tLastRound."""
    if "intGLOB_95" not in s or not (folder / "k_inc_gen_leh.nss").is_file():
        return
    main = re.search(r"(?m)^void main\(\) \{", s)
    if not main:
        return
    prefix, body = s[: main.start()], s[main.start() :]
    layout = re.findall(r"(?m)^\s*(int|object) \w+GLOB_\d+(?: = (\d+))?;", mask(prefix))
    slots = [3, 4, 5, 6, *range(1, 30), 59, 0, 1, 2, *range(34, 40), 41, 42, 46, 47]
    flags = [
        1,
        2,
        3,
        *range(20, 34),
        40,
        43,
        44,
        45,
        *range(48, 59),
        *range(60, 64),
        1,
        2,
        3,
        4,
    ]
    expected = [("int", str(n)) for n in slots]
    expected += [("int", "")] * 3 + [("object", "")] + [("int", "")] * 5
    expected += [("int", str(n)) for n in flags]
    utility = layout == expected + [("int", str(n)) for n in (*range(20), 1100)]
    if layout != expected and not utility:
        return
    header, extra = "k_inc_gen_leh", "k_inc_util_old" if utility else None
    if "GEN_I_WAS_ATTACKED" in prefix and "Move to Post Marked as " in prefix:
        series = "GetDistanceBetween2D(" in mask(prefix)
        header = "k_inc_walk_leh" if series else "k_inc_walk_box"
        body = replace(
            body,
            {
                "sub1": "GN_SetSpawnInCondition",
                "sub2": (
                    "GN_SetWalkWayPointsSeries" if series else "GN_SetDayNightPresence"
                ),
                "sub3": "GN_SetListeningPatterns",
                "sub5": "GN_WalkWayPoints",
                "intGLOB_38": "SW_FLAG_WAYPOINT_WALK_ONCE",
                "intGLOB_39": "SW_FLAG_WAYPOINT_WALK_CIRCULAR",
                "intGLOB_58": "AMBIENT_PRESENCE_ALWAYS_PRESENT",
            },
        )
        body = re.sub(
            r"(GN_SetSpawnInCondition\(SW_FLAG_WAYPOINT_WALK_\w+), 1\)", r"\1)", body
        )
        body = body.replace(
            "ChangeToStandardFaction(OBJECT_SELF, 2)",
            "ChangeToStandardFaction(OBJECT_SELF, STANDARD_FACTION_FRIENDLY_1)",
        )
    elif (
        utility
        and "sub2(GetLastSpell())" in mask(body)
        and "AurPostString(" in mask(prefix)
    ):
        extra = "k_inc_util_leh"
        body = replace(
            body,
            {"int1": "nUser", "sub1": "Db_PostString", "sub2": "UT_IsDarkSidePower"},
        )
        body = body.replace("oAreaObject, 5)", "oAreaObject, STANDARD_FACTION_NEUTRAL)")
        body = body.replace(
            'ActionStartConversation(GetFirstPC(), "", 0, 0, 0)',
            'ActionStartConversation(GetFirstPC(), "", FALSE, CONVERSATION_TYPE_CINEMATIC, FALSE)',
        )
    elif utility and 'GetNearestObjectByTag("unk42_wpworship"' in body:
        body = replace(body, {"oNearestUnk42_wpworship": "oWorship"})
        body = body.replace(
            "ActionPlayAnimation(4,", "ActionPlayAnimation(ANIMATION_LOOPING_WORSHIP,"
        )
    else:
        return
    includes = [header] + ([extra] if extra else [])
    if all((folder / (name + ".nss")).is_file() for name in includes):
        yield "".join(f'#include "{name}"\n' for name in includes) + "\n" + body


def conversation_revisions(s, folder, reference, profile):
    """Try only source revisions supported by the conversation ACTION arity."""
    if profile == "conversation" and b"\x05\x00\x00\xcc\x0b" in reference:
        # The two thugs must each be dead or absent before the Xor flag is read.
        check = (
            "!GetIsObjectValid(oThug01) || (GetIsDead(oThug01) && "
            "!GetIsObjectValid(oThug02)) || (GetIsDead(oThug02) && "
            'UT_GetTalkedToBooleanFlag(GetObjectByTag("kas_xor1", 0)))'
        )
        if (
            check in s
            and '#include "k_inc_kas"' in s
            and b"\x04\x03\x00\x00\x03\xf3\x0b\x20" in reference
            and "else if (nUser == HOSTILE_RETREAT)" in mask(s)
        ):
            body = s[s.index('#include "k_inc_kas"') :]
            body = body.replace(
                '#include "k_inc_kas"',
                '#include "k_inc_generic"\n#include "k_inc_utility"',
            )
            body = body.replace(
                check,
                "(!GetIsObjectValid(oThug01) || GetIsDead(oThug01)) && "
                "(!GetIsObjectValid(oThug02) || GetIsDead(oThug02)) && "
                'UT_GetTalkedToBooleanFlag(GetObjectByTag("kas_xor1", 0))',
            )
            body = body.replace(
                "else if (nUser == HOSTILE_RETREAT)",
                "else if (nUser == 1011)\n\t\t{\n\t\t}\n\telse if (nUser == HOSTILE_RETREAT)",
            )
            yield re.sub(r"(?m)^ (?=\S|\t)", "", body)
    if profile == "conversation-5" and b"\x05\x00\x00\xcc\x05" in reference:
        if (
            "EffectResurrection(" in s
            and "intGLOB_11" in s
            and (folder / "k_inc_conv_early.nss").is_file()
        ):
            main = re.search(r"(?ms)^void main\(\) \{.*?\}\s*\Z", s)
            if (
                main
                and "sub1(OBJECT_SELF)" in main[0]
                and "sub2(OBJECT_SELF, 1)" in main[0]
                and 'sub3("' in main[0]
            ):
                body = replace(
                    main[0],
                    {
                        "sub1": "UT_GetTalkedToBooleanFlag",
                        "sub2": "UT_SetTalkedToBooleanFlag",
                        "sub3": "UT_NPC_InitConversation",
                    },
                )
                body = body.replace(
                    "UT_SetTalkedToBooleanFlag(OBJECT_SELF, 1)",
                    "UT_SetTalkedToBooleanFlag(OBJECT_SELF, TRUE)",
                )
                yield '#include "k_inc_conv_early"\n\n' + body
        if "ActionStartConversation(" not in mask(s) or "intGLOB_" in mask(s):
            return
        out = s.removeprefix("// Byte code does not match\n\n")
        out = out.replace(
            "GetNearestCreature(1, 1, OBJECT_SELF, 1, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF)",
            "GetNearestCreature(CREATURE_TYPE_PLAYER_CHAR, PLAYER_CHAR_IS_PC)",
        )
        out = re.sub(
            r'(?m)^(.*\bActionStartConversation\(.*?, "[^"]*", )0, ([01]), ([01])(\)+;)$',
            lambda m: m[1]
            + "FALSE, CONVERSATION_TYPE_"
            + ("COMPUTER" if m[2] == "1" else "CINEMATIC")
            + ", "
            + ("TRUE" if m[3] == "1" else "FALSE")
            + m[4],
            out,
        )
        if out != s:
            yield out
        return
    if profile != "conversation" or b"\x05\x00\x00\xcc\x0b" not in reference:
        return
    out = re.sub(r"^// Byte code does not match\.?[^\n]*\n\n", "", s)
    out = out.replace(
        "Manual reconstruction. Partial binary match.", "Manual reconstruction."
    )
    if not reference.startswith(utility_initializers(), 21):
        out = re.sub(
            r'(?m)^#include "k_inc_utility"\s*#include "k_inc_generic"',
            '#include "k_inc_generic"\n#include "k_inc_utility"',
            out,
        )
    out = re.sub(r"(?m)^ (?=\S|\t)", "", out)
    if out != s and '#include "k_inc_generic"' in out:
        yield out
    if b"\x04\x04\x3e\xb3\x33\x34" in reference and "vDrink1.z + 0.35)" in s:
        out = re.sub(
            r"Bytecode match for main function and added subroutine, except original used an earlier version\n// of ActionStartConversation with one less input variable\.",
            "Uses an earlier ActionStartConversation declaration.",
            out,
        )
        yield out.replace("vDrink1.z + 0.35)", "vDrink1.z + 0.35000002)")
    for before, after in [
        ("SW_PLOT_BOOLEAN_01 == FALSE))", "SW_PLOT_BOOLEAN_01) == FALSE)"),
        (
            "AssignCommand(oCellDoor, ActionOpenDoor(oPtyDoor))",
            "AssignCommand(oPtyDoor, ActionOpenDoor(oPtyDoor))",
        ),
        (
            "GetIsPC(oOpener) || (oOpener == OBJECT_SELF && !UT_GetTalkedToBooleanFlag(OBJECT_SELF))",
            "(GetIsPC(oOpener) || oOpener == OBJECT_SELF) && !UT_GetTalkedToBooleanFlag(OBJECT_SELF)",
        ),
    ]:
        if before in out:
            yield out.replace(before, after)
    # One dialog can be a computer interaction even in a cinematic scene.
    for call in re.finditer(
        r"\bActionStartConversation\([^;\n]*?\bCONVERSATION_TYPE_CINEMATIC\b", mask(out)
    ):
        start = call.end() - len("CONVERSATION_TYPE_CINEMATIC")
        if s != out:
            yield out[:start] + "CONVERSATION_TYPE_COMPUTER" + out[call.end() :]


def early_plot_sources(s, folder, reference, profile):
    """Match the eleven early plot globals before choosing the getter revision."""
    prefix = utility_initializers()[: 11 * 22] + b"\x2a\x00"
    if not reference.startswith(prefix, 21):
        return
    if not (folder / "k_inc_flag_early.nss").is_file():
        return
    if profile == "module" and "K_CURRENT_PLANET" in s and "pebn_swoopdrd" in s:
        # Both module copies retain the four-argument transition call. The
        # surviving BIF source has the matching branches and local names.
        stock = folder / "k_pebn_swoop.nss"
        if (
            stock.is_file()
            and (folder / "k_inc_util_swp.nss").is_file()
            and b"\x05\x00\x01\xfd\x04" in reference
        ):
            candidate = stock.read_text("latin1").replace(
                '#include "k_inc_utility"', '#include "k_inc_util_swp"'
            )
            if (
                candidate.strip() != s.strip()
                and '#include "k_inc_util_swp"' not in s
                and "\0" not in candidate
            ):
                yield candidate
        return
    if not (folder / "k_inc_tar_early.nss").is_file() or not all(
        f"ptar_testwp{i}".encode() in reference for i in range(1, 7)
    ):
        return
    if '#include "k_inc_tar"' in s and "TAR_WalkWaypoints();" in mask(s):
        yield s.replace('#include "k_inc_tar"', '#include "k_inc_tar_early"')
        return
    if '"ptar_testwp6"' not in s:
        return
    caller = re.search(
        r"void main\(\)\s*\{\s*(?:sub\d+\(OBJECT_SELF, intGLOB_([1-5]), 1\);\s*)?sub\d+\(\);\s*\}\s*$",
        mask(s),
    )
    if caller:
        flag = (
            f"\tUT_SetPlotBooleanFlag(OBJECT_SELF, SW_PLOT_BOOLEAN_0{caller[1]}, TRUE);\n"
            if caller[1]
            else ""
        )
        yield '#include "k_inc_tar_early"\n\nvoid main() {\n' + flag + "\tTAR_WalkWaypoints();\n}\n"


def utility_layouts(s, reference):
    """Check for utility globals that are absent or were compiled first."""
    if reference.startswith(b"\x2a\x00", 21 + 2396) and reference.startswith(
        bytes.fromhex("02 03 04 03 00 00 00 01"), 21
    ):
        if '#include "k_inc_generic"' in s and '#include "k_inc_utility"' in s:
            yield s.replace('#include "k_inc_utility"\n', "")
        if '#include "k_inc_kas"' in s:
            yield s.replace('#include "k_inc_kas"', '#include "k_inc_generic"')
    if '#include "k_inc_utility"' in s:
        return
    if (
        reference.startswith(utility_initializers(), 21)
        and '#include "k_inc_generic"' in s
        and '"TURNING AI OFF - "' in s
    ):
        out = replace(
            s,
            {
                "sub1": "DisableGangAI",
                "objectParam1": "oTarget",
                "intParam2": "nFaction",
                "int1": "nIndex",
                "object1": "oGangMember",
            },
        )
        out = out.replace(
            "DisableGangAI(oGangMember, 2)",
            "DisableGangAI(oGangMember, STANDARD_FACTION_FRIENDLY_1)",
        ).replace(
            "DisableGangAI(oGangMember, 4)",
            "DisableGangAI(oGangMember, STANDARD_FACTION_FRIENDLY_2)",
        )
        yield '#include "k_inc_utility"\n' + out
    if (
        utility_prefix(reference)
        and s.startswith("// Byte code does not match\n")
        and not re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s))
    ):
        out = re.sub(r"(?m)^ (?=\S|\t)", "", s.split("\n", 1)[1].lstrip())
        yield '#include "k_inc_utility"\n' + (
            "" if out.startswith("#include") else "\n"
        ) + out


def taris_creature(s):
    """Extract a Taris pack AI revision from its recursive four-way dispatcher."""
    if "#include" in s or '"tar04_alphaghoul"' not in s or "\0" in s:
        return
    code = mask(s)
    dispatch = re.findall(r"ActionDoCommand\((sub\d+)\(intParam1\)\);", code)
    if len(dispatch) != 1 or "void main() {" not in code:
        return
    root = dispatch[0]
    # Combat scripts in the Lower City put the role table before generic AI.
    layout = {
        "sub1": (4, 1, ["tar_cre"]),
        "sub2": (121, 118, ["generic", "tar_cre"]),
        "sub4": (148, 145, ["generic", "utility", "tar_cre"]),
        "sub79": (121, 1, ["tar_cre", "gen_early"]),
    }.get(root)
    if not layout:
        return
    count, first, includes = layout
    slots = dict(re.findall(r"\bint intGLOB_(\d+) = (\d+);", code))
    if max(map(int, slots), default=0) != count or any(
        slots.get(str(first + i)) != str(i) for i in range(4)
    ):
        return
    roles = ("GAMORREAN_RAIDER", "GAMORREAN_LEADER", "RAKGHOUL", "ALPHA_RAKGHOUL")
    globals_ = {f"intGLOB_{first+i}": "TAR_" + role for i, role in enumerate(roles)}
    header = "".join(f"int {name} = {i};\n" for i, name in enumerate(globals_.values()))
    bodies = {}
    for name, sig, body, pos in functions(code):
        if name.startswith("sub") and sig[0] == "void":
            bodies[name] = s[pos : code.index("{", pos) + len(body) + 2].strip()
    cases = re.findall(
        r"case (\d+):\s*(sub\d+)\(\);\s*break;", mask(bodies.get(root, ""))
    )
    if [i for i, _ in cases] != list("0123") or len({f for _, f in cases}) != 4:
        return
    names = {
        root: "TAR_CreatureActions",
        "intParam1": "nCreature",
        "struct4": "vDestination",
        "float7": "fRadius",
        "oNearestTar04_alphaghoul": "oAlpha",
        "oNearestTar04_gamraidleader": "oLeader",
        "oNearestTar04_vulkarenf": "oLeader",
        "oNearestTar05_wploot": "oLoot",
    }
    actions = ("Raider", "RaiderLeader", "Rakghoul", "Alpha")
    for (_, f), action in zip(cases, actions):
        if f == root or f not in bodies:
            return
        names[f] = f"TAR_{action}Actions"
    for f in [f for _, f in reversed(cases)] + [root]:
        header += "\n" + replace(bodies[f], names) + "\n"
    if '"tar04_alphaghoul"' not in header or not any(
        tag in header for tag in ('"tar04_gamraidleader"', '"tar04_vulkarenf"')
    ):
        return
    if root == "sub2":
        names.update(
            sub1="GN_SetSpawnInCondition",
            sub7="GN_SetDayNightPresence",
            sub8="GN_SetListeningPatterns",
            sub17="GN_WalkWayPoints",
            intGLOB_79="SW_FLAG_EVENT_ON_COMBAT_ROUND_END",
            intGLOB_73="AMBIENT_PRESENCE_ALWAYS_PRESENT",
        )
    elif root == "sub4":
        names.update(
            sub1="GN_GetIsFighting",
            sub9="UT_ReturnToBase",
            int1="nEvent",
            intGLOB_138="HOSTILE_RETREAT",
        )
    elif root == "sub79":
        names["sub1"] = "GN_DetermineCombatRound"
    main = s[code.index("void main() {") :]
    if root not in CALL.findall(mask(main)):
        return
    caller = (
        "".join(f'#include "k_inc_{inc}"\n' for inc in includes)
        + "\n"
        + replace(main, {**names, **globals_})
    )
    if re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(header + caller)):
        return
    return encode_source(header), caller


def spells_section(s):
    """Use the shipped section banner and retain the author's introductory note."""
    if "\0" in s or "#include" in s or s.count("//:: NW_I0_SPELLS") != 1:
        return
    start = s.find("//::////")
    end = mask(s).find("void main()")
    if not 0 <= start < s.index("//:: NW_I0_SPELLS") < end:
        return
    header = s[start:end].rstrip() + "\n"
    if "int MyResistSpell(" not in mask(header):
        return
    main = s[end:]
    old = "ApplyEffectToObject(DURATION_TYPE_TEMPORARY,eLightning,oTarget,2.0);"
    if mask(main).count(old) != 1:
        return
    at = mask(main).index(old)
    # The BIF source says two seconds. The archived NCS pushes 3.0f.
    main = main[:at] + old.replace("2.0", "3.0") + main[at + len(old) :]
    return (
        encode_source(header),
        s[:start].rstrip() + '\n\n#include "nw_i0_spells"\n\n' + main,
    )


def trask_sources(s, folder):
    """Use the Endar state table for both the guard and the state update."""
    if '#include "k_inc_end"' not in s:
        return
    code = mask(s)
    if "TRASK_DOOR_JAMMED" in code and (folder / "k_inc_end_door.nss").is_file():
        yield s.replace('#include "k_inc_end"', '#include "k_inc_end_door"')
    if "void main()" not in code:
        return
    main = s[code.index("void main()") :]
    if "SetTraskStateAlt(" in mask(main) and (folder / "k_inc_end_trask.nss").is_file():
        yield '#include "k_inc_end_trask"\n\n' + replace(
            main, {"SetTraskStateAlt": "SetTraskState"}
        )
    stock = folder / "k_inc_end.nss"
    if not stock.is_file():
        return
    states = defaultdict(list)
    for symbol, value in GLOBAL.findall(mask(stock.read_text("latin1"))):
        if symbol.startswith("TRASK_"):
            states[value].append(symbol)
    uses = list(
        re.finditer(
            r"\b(?:GetTraskState\(\)\s*(?:<|>|==|!=|<=|>=)\s*|SetTraskState\(\s*)(-?\d+)\b",
            code,
        )
    )
    for value in sorted({m[1] for m in uses}):
        if len(states[value]) != 1:
            continue
        candidate = s
        for m in reversed(uses):
            if m[1] == value:
                candidate = (
                    candidate[: m.start(1)] + states[value][0] + candidate[m.end(1) :]
                )
        note = "// Bytecode match for main function, mismatch in include functions due to changes in k_inc_generic during development."
        yield candidate.removeprefix(note).lstrip()


def repeated_tag_lookups(s, reference):
    """Restore inlined tag lookups when each use has its own engine call."""
    if "GetObjectByTag(" not in s or "intGLOB_" in s:
        return
    code = mask(s)
    if len(list(functions(code))) != 1:
        return
    declarations = re.compile(
        r'(?m)^[ \t]*object (\w+) = (GetObjectByTag\("([^"\n]+)"(?:, 0)?\));[ \t]*\n'
    )
    names = {}
    for m in declarations.finditer(s):
        if not code[m.start() : m.end()].lstrip().startswith("object "):
            continue
        var, expr, tag = m.groups()
        raw = tag.encode("latin1")
        if len(raw) > 65535 or re.search(r"\b" + var + r"\s*=(?!=)", code[m.end() :]):
            continue
        # CONSTI 0, CONSTS <tag>, ACTION GetObjectByTag with two arguments.
        lookup = (
            b"\x04\x03\0\0\0\0\x04\x05"
            + len(raw).to_bytes(2, "big")
            + raw
            + b"\x05\x00\x00\xc8\x02"
        )
        uses = len(re.findall(r"\b" + var + r"\b", code)) - 1
        if uses and reference.count(lookup) == uses:
            names[var] = expr
    if not any(code.count(name) > 2 for name in names):
        return

    def remove(m):
        return (
            ""
            if m[1] in names
            and code[m.start() : m.end()].lstrip().startswith("object ")
            else m[0]
        )

    out = replace(declarations.sub(remove, s), names)
    yield re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", out)


def place_before(body, moves):
    """Relocate unique statements, keeping the target block's indentation."""
    lines = body.splitlines()
    for source, target in moves:
        matches = [i for i, line in enumerate(lines) if line.strip().startswith(source)]
        anchors = [line for line in lines if line.strip().startswith(target)]
        if len(matches) != 1 or len(anchors) != 1 or source == target:
            return
        anchor = anchors[0]
        statement = lines.pop(matches[0]).strip()
        if anchor not in lines:
            return
        lines.insert(
            lines.index(anchor),
            anchor[: len(anchor) - len(anchor.lstrip())] + statement,
        )
    return re.sub(r"\n(?:[ \t]*\n)+", "\n\n", "\n".join(lines) + "\n")


def tomb_scenes(s, folder, reference):
    """Restore the order of the Tulak Hord gas trap, rescue and fight."""
    if s.count("void main()") != 1:
        return
    body = s[s.index("void main()") :]
    if '"kor38b_jorakuln"' in body and "int GetFlag()" in s:
        if not (folder / "k_inc_kor38b.nss").is_file():
            return
        if "location lPC_WP =" in body:
            moves = [("location lPC_WP =", "effect eVFX =")]
        else:
            moves = [
                ("object oWP_PM1 =", "object oPM2 ="),
                ("location lWP_PM1 =", "object oPM2 ="),
                ("object oMekel =", "AssignCommand(oMekel,"),
            ]
        body = body.replace(
            "UT_SetPlotBooleanFlag(OBJECT_SELF, SW_PLOT_BOOLEAN_01, TRUE);",
            "SetFlag(TRUE);",
        ).replace("PlayAnimation(116,", "PlayAnimation(ANIMATION_LOOPING_CHOKE,")
        header = '#include "k_inc_kor38b"'
    elif '"KOR_JORAK_MEET"' in body and "UT_SetTalkedToBooleanFlag(" in body:
        if not (folder / "k_inc_kor38b.nss").is_file():
            return
        header = '#include "k_inc_kor38b"'
        # The leader jumps before the instructor teleports. Gas clouds are
        # looked up only after both delayed party teleports have been queued.
        moves = [
            (prefix, "AssignCommand(oPC, ClearAllActions")
            for prefix in (
                "SetGlobalFadeOut(",
                "object oPC =",
                "object oPM1 =",
                "object oWP_PM1 =",
                "location lWP_PM1 =",
                "object oPM2 =",
                "object oWP_PM2 =",
                "location lWP_PM2 =",
                "object oWP_PC =",
                "object oWP_Jorak =",
                "location lWP_PC =",
                "location lWP_Jorak =",
                "object oJorak =",
            )
        ]
        moves.extend(
            [
                ("ClearAllActions();", "AssignCommand(oPM1, ClearAllEffects"),
                (
                    "UT_TeleportPartyMember(oJorak,",
                    "AssignCommand(oPM1, ClearAllEffects",
                ),
                ("SetTalkedTo(TRUE);", "SetGlobalBoolean("),
            ]
        )
        moves.extend((f"object oGas{i} =", "DestroyObject(oGas1)") for i in range(1, 5))
        body = body.replace(
            "UT_SetTalkedToBooleanFlag(OBJECT_SELF, TRUE);", "SetTalkedTo(TRUE);"
        )
    elif (
        '"k38b_door_jorak"' in body
        and "void ToggleAI(" in s
        and b"Sword valid" in reference
        and b"Sword not valid" in reference
    ):
        if not (folder / "k_inc_generic_v1.nss").is_file():
            return
        header = '#include "k_inc_generic_v1"\n#include "k_inc_debug"'
        moves = [("object oSaber =", "if (GetIsObjectValid(oSaber))")]
        body = body.replace("ToggleAI(", "GN_SetSpawnInCondition(")
        equip = "ActionEquipItem(oSaber, INVENTORY_SLOT_RIGHTWEAPON);"
        body = body.replace(
            equip,
            equip
            + '\n\t\t\tDb_PostString("Sword valid", 10, 10, 4.0);\n\t\t}\n\telse\n\t\t{\n\t\t\tDb_PostString("Sword not valid", 10, 10, 4.0);',
        )
    elif (
        "VFX_PRO_DROID_DISABLE" in body
        and "ANIMATION_LOOPING_CHOKE" in body
        and body.count("effect eVFX =") == 1
    ):
        decl = next(
            (l for l in body.splitlines(True) if l.strip().startswith("effect eVFX =")),
            None,
        )
        if (
            not decl
            or body.count("ApplyEffectToObject(DURATION_TYPE_INSTANT, eVFX,") != 2
        ):
            return
        yield re.sub(
            r"(?m)^(\t+)ApplyEffectToObject\(DURATION_TYPE_INSTANT, eVFX,",
            lambda m: m[1] + decl.strip() + "\n" + m[0],
            s.replace(decl, ""),
        )
        return
    else:
        return
    candidate = place_before(body, moves)
    if candidate:
        yield header + "\n\n" + re.sub(r"(?m)^ +(?=})", "", candidate).replace(
            "void main() {\n\n", "void main() {\n"
        )


def valley_scenes(s):
    if s.count("void main()") != 1:
        return
    body = s[s.index("void main()") :]
    if '!GetGlobalBoolean("KOR_LASHOWE_TUK")' in body:
        yield s.replace(
            '!GetGlobalBoolean("KOR_LASHOWE_TUK")',
            'GetGlobalBoolean("KOR_LASHOWE_TUK") == FALSE',
        ).replace("lQuuen", "lQueen")
        return
    if '"kor36_plc_queen"' in body and "k_inc_generic" not in s:
        headers = '#include "k_inc_generic"\n#include "k_inc_utility"'
        moves = [("object oLashowe =", 'SetGlobalBoolean("KOR_TUKATA_GONE"')]
    elif (
        '"kor36_tukataquee"' in body
        and "void ToggleAI(" in s
        and '"Sword valid"' in body
    ):
        headers = '#include "k_inc_generic"\n#include "k_inc_debug"'
        moves = [
            ("ChangeToStandardFaction(OBJECT_SELF,", "object oPC ="),
            ("SetPlotFlag(OBJECT_SELF,", "object oPC ="),
            ("object oSaber =", "if (GetIsObjectValid(oSaber))"),
        ]
    elif '"k38b_door_jorak"' in body and "void ToggleAI(" in s:
        headers = '#include "k_inc_generic"'
        body = body.replace("ToggleAI(", "GN_SetSpawnInCondition(")
        moves = [
            ("object oDoor =", "SetLocked(oDoor,"),
            ("object oWP_Jorak =", "ActionOpenDoor("),
        ]
    else:
        return
    candidate = place_before(body, moves)
    if candidate:
        yield headers + "\n\n" + re.sub(r"(?m)^ +(?=})", "", candidate)


def academy_events(s, reference):
    """Restore local events that don't use the Academy globals."""
    if 'GetItemPossessedBy(oPC, "k35_itm_sithdata")' in s:
        line = '\tobject oExitWP = GetObjectByTag("k35_way_entrance", 0);\n'
        at = "\t\t\tActionMoveToObject(oExitWP, TRUE);"
        if (
            s.count(line) == 1
            and s.count(at) == 1
            and s.find("if (GetIsObjectValid(oDatapad))") > s.index(line)
        ):
            yield s.replace(line, "").replace(at, "\t\t" + line + at)
    if (
        '"k35_way_uthleave"' in s
        and b"\x04\x05\x00\x07Arrived" in reference
        and "Db_PostString" not in s
    ):
        yield '#include "k_inc_debug"\n\n' + s.replace(
            "ActionResumeConversation();",
            'ActionDoCommand(Db_PostString("Arrived", 5, 5, 10.0));\n\tActionResumeConversation();',
        )
    if '"kor35_carth2"' in s and '#include "k_inc_switch"' in s:
        events = re.findall(r"if \(\(int1 == (\d+)\)\)", s)
        start = s.find("if (IsNPCPartyMember(2))")
        end = s.find("}", start)
        if events != list(map(str, range(1001, 1011))) or start < 0 or end < 0:
            return
        carth = [
            l.strip().replace("IsNPCPartyMember(2)", "IsNPCPartyMember(NPC_CARTH)")
            for l in s[start : end + 1].splitlines()
        ]
        lines = [
            '#include "k_inc_generic"',
            "",
            "void main() {",
            "\tint nUser = GetUserDefinedEventNumber();",
            "",
        ]
        for event in events:
            keyword = "if" if event == "1001" else "else if"
            lines.append(f"\t{keyword} (nUser == {event}) {{")
            if event == "1007":
                lines.extend(
                    ("\t\t" if i in (0, len(carth) - 1) else "\t\t\t") + line
                    for i, line in enumerate(carth)
                )
            lines.append("\t}")
        yield "\n".join(lines + ["}", ""])


def academy_scenes(s, folder, reference):
    """Recover Academy callers with the Sith sword global in the initializer."""
    header = folder / "k_inc_kor35.nss"
    if "k_inc_kor35" in s or not header.is_file():
        return
    # StartingConditional reserves a return slot before the initializer.
    if reference[3029:3045] == b"k35_itm_sithrwrd" and "int StartingConditional()" in s:

        def getters(text):
            return {
                key: name
                for name, key in re.findall(
                    r'int (\w+)\(\)\s*\{\s*return GetGlobalNumber\("(\w+)"\);\s*\}',
                    text,
                )
            }

        known = getters(header.read_text("latin1"))
        names = {
            name: known[key]
            for key, name in getters(s).items()
            if key in known and re.fullmatch(r"sub\d+", name)
        }
        if names:
            body = s[s.index("int StartingConditional()") :]
            yield '#include "k_inc_kor35"\n\n' + replace(
                body, {**names, "int1": "bResult"}
            )
        return
    if reference[3027:3043] != b"k35_itm_sithrwrd" or s.count("void main()") != 1:
        return
    body = s[s.index("void main()") :]
    if "void PlaceObject(" in s and "void SpawnDustil()" in s:
        body = (
            s[s.index("void PlaceObject(") :]
            .replace("location sLocation", "location lLocation")
            .replace(", sLocation,", ", lLocation,")
        )
        # Each spawn follows its own waypoint lookup and location declaration.
        order = [
            'SetGlobalBoolean("KOR_DUSTIL_SPAWN"',
            "object oWP_Dustil ",
            "location lDustil ",
            "PlaceObject(OBJECT_TYPE_CREATURE",
            "object oWP_Locker ",
            "location lLocker ",
            "PlaceObject(OBJECT_TYPE_PLACEABLE",
        ]
        start = body.find("void SpawnDustil() {")
        end = body.find("\n}", start)
        lines = [
            line.strip() for line in body[start:end].splitlines()[1:] if line.strip()
        ]
        sorted_lines = [
            line for prefix in order for line in lines if line.startswith(prefix)
        ]
        if (
            start < 0
            or end < 0
            or len(lines) != len(order)
            or sorted(lines) != sorted(sorted_lines)
        ):
            return
        body = (
            body[:start]
            + "void SpawnDustil() {\n\t"
            + "\n\t".join(sorted_lines)
            + body[end:]
        )
    if (
        "void sub1(int intParam1)" in s
        and "UT_SetTalkedToBooleanFlag(OBJECT_SELF, TRUE);" in s
    ):
        body = (
            s[s.index("void sub1(") :]
            .replace("sub1(int intParam1)", "SetUtharTalkedTo(int nUnused)")
            .replace("sub1(1)", "SetUtharTalkedTo(TRUE)")
        )
    if 'UT_NPC_InitConversation("kor35_yuthura"' in body and "GetFirstPC()" not in body:
        body = body.replace(
            "object oPM0 =", "object oPC = GetFirstPC();\n\tobject oPM0 ="
        )
    body = re.sub(r"\b(Get|Set)(?:Flag|State)\(", r"\1EncounterState(", body)
    body = re.sub(
        r"\bToggleAI\(\s*(?:62|SW_FLAG_AI_OFF),",
        "GN_SetSpawnInCondition(SW_FLAG_AI_OFF,",
        body,
    )
    if "SetKelDoubt(4)" in body:
        body = body.replace("ALIGNMENT_DARK_SIDE", "ALIGNMENT_LIGHT_SIDE")
    for prefix, target in [
        (
            "effect eVFX = EffectVisualEffect(VFX_IMP_CHOKE)",
            "DelayCommand(1.0, AssignCommand",
        ),
        (
            "object oShaardan =",
            "ApplyEffectToObject(DURATION_TYPE_INSTANT, EffectDeath()",
        ),
        ("object oArea =", "MusicBattleStop"),
    ]:
        lines = [
            line for line in body.splitlines(True) if line.strip().startswith(prefix)
        ]
        if len(lines) == 1 and body.count("\t" + target) == 1:
            body = body.replace(lines[0], "").replace(
                "\t" + target, lines[0] + "\t" + target
            )
    if 'SetGlobalBoolean("KOR_PRESTIGE_END"' in body:
        a, b, c = map(body.find, ["\tobject oPC", "\tPatrol();", "\tif ("])
        if not 0 < a < b < c:
            return
        body = body[:a] + body[b:c] + body[a:b] + body[c:]
    if '"k35_itm_sithpass"' in body and "Patrol();" in body:
        body = academy_arrival(body)
        if not body:
            return
    includes = '#include "k_inc_kor35"\n'
    if "Db_" in body:
        includes += '#include "k_inc_debug"\n'
    body = re.sub(r"(?m)^ +(?=[\t}])", "", body)
    yield includes + "\n" + re.sub(r"\n(?:[ \t]*\n)+", "\n\n", body)


def academy_arrival(body):
    """Move each student's declarations next to their jump, preserving party branches."""
    lines = body.splitlines()

    def take(prefix):
        found = [line for line in lines if line.strip().startswith(prefix)]
        if len(found) != 1:
            raise ValueError
        return found[0].strip()

    try:
        start = body.index("CreateItemOnObject")
        end = body.index("AssignCommand(oLashowe, ActionDoCommand")
        if start >= end:
            return
        intro = [
            take("Patrol();"),
            take('SetGlobalNumber("KOR_SITHJOIN",').replace(
                'SetGlobalNumber("KOR_SITHJOIN", ', "SetJoinSith("
            ),
            take('SetGlobalNumber("KOR_SITHTEST",').replace(
                'SetGlobalNumber("KOR_SITHTEST", ', "SetTestState("
            ),
        ]
        intro.extend(take("object oWP_" + name + " =") for name in ("PC", "PM1", "PM2"))
        intro.append(take("SetMapPinEnabled("))
        intro.extend(take("object o" + name + " =") for name in ("PC", "PM1", "PM2"))
        party = (
            body[start:end]
            .strip()
            .replace(
                "AssignCommand(oPC, ActionJump",
                take("SetGlobalFadeOut(") + "\n\tAssignCommand(oPC, ActionJump",
            )
        )
        result = ["void main() {\n\t" + "\n\t".join(intro), "\t" + party]
        for name, wp in [
            ("Yuthura", "Yuth"),
            ("Lashowe", "Lash"),
            ("Mekel", "Meke"),
            ("Shaardan", "Shaa"),
            ("Hijata", "Hija"),
        ]:
            group = [take("object o" + name + " ="), take("object oWP_" + wp + " =")]
            for action in ("ClearAllActions", "ActionJumpToObject", "ActionDoCommand"):
                prefix = f"AssignCommand(o{name}, {action}"
                if prefix in body:
                    group.append(take(prefix))
            result.append("\t" + "\n\t".join(group))
        result.append("\t" + take("SetGlobalFadeIn(") + "\n}\n")
        return "\n\n".join(result)
    except ValueError:
        return


def obelisk_setup(s, reference):
    """The setup retains the two locals also used by the destruction script."""
    music = (
        "\tMusicBackgroundStop(oArea);\n\tDelayCommand(0.1, MusicBattlePlay(oArea));\n"
    )
    obelisk = '\tobject oTherObel = GetObjectByTag("kor37_therangen", 0);\n'
    # DelayCommand, RSADDEFF, two integer constants, EffectVisualEffect.
    prefix = bytes.fromhex("0500000702 0210 040300000000 040300000bc2 050000b402")
    lookup = b"kor37_therangen" + bytes.fromhex(
        "050000c802 0101fffffff80004 1b00fffffffc 0212 0301fffffff80004 050000d501"
    )
    if (
        prefix not in reference
        or lookup not in reference
        or "effect eVFX" in mask(s)
        or s.count(obelisk) != 1
        or mask(s).count(music) != 1
        or s.index(obelisk) > mask(s).index(music)
    ):
        return
    start = mask(s).index(music)
    out = s[:start] + s[start + len(music) :]
    out = out.replace(
        obelisk,
        music
        + "\n\teffect eVFX = EffectVisualEffect(VFX_FNF_GRENADE_PLASMA);\n"
        + obelisk
        + "\tlocation lTherObel = GetLocation(oTherObel);\n",
    )
    yield re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", out)


def ajunta_pall(s, folder, reference):
    """Identify the utility table followed by the tomb's droid animation."""
    if not (folder / "k_inc_kor37.nss").is_file() or '#include "k_inc_kor37"' in s:
        return
    prefix = utility_initializers() + bytes.fromhex(
        "0203040300000018 0101fffffff80004 1b00fffffffc 2a00"
    )
    if not reference.startswith(prefix, 21) or "void main()" not in mask(s):
        return
    main = s[mask(s).index("void main()") :]
    if (
        "int GrenadeCheck()" in mask(s)
        and "object oInvItem = GetInventoryDisturbItem();" in mask(main)
        and b"\x04\x05\x00\x0fG_W_FIREGREN001\x05\x00\x00\xc8\x02" in reference
    ):
        # The object lookup survives even though the grenade local is never read.
        body = s[mask(s).index("int GrenadeCheck()") :]
        body = re.sub(r"(?m)^ (?=\S|\t)", "", body)
        body = body.replace(
            "object oInvItem = GetInventoryDisturbItem();",
            'object oGrenade = GetObjectByTag("G_W_FIREGREN001", 0);\n\tobject oInvItem = GetInventoryDisturbItem();',
            1,
        )
        yield '#include "k_inc_kor37"\n\n' + body
        return
    if (
        '"kor37_bridge' in main
        and "ActionPlayAnimation(ANIMATION_LOOPING_PAUSE3," in main
    ):
        main = replace(main, {"ANIMATION_LOOPING_PAUSE3": "KOR_DROID_ANIMATION"})
        # STORE_STATE captures the stack at the point the action is queued.
        # Keep each declaration on the same side of the delay as in the NCS.
        for declaration, before in [
            ("object oDroid1 =", "ActionPauseConversation();"),
            ("effect eVFX =", "DelayCommand(1.0, ApplyEffectToObject("),
            ("object oSFX =", "DelayCommand(1.0, SoundObjectPlay("),
        ]:
            line = next(
                (l for l in main.splitlines() if l.strip().startswith(declaration)),
                None,
            )
            if line and "\t" + before in main:
                main = main.replace(line + "\n", "", 1).replace(
                    "\t" + before, line + "\n\t" + before, 1
                )
        main = re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", main)
    elif (
        '"KOR_SHAARDAN_SWORD"' in s
        and "SetSwordState(" in main
        and "SoundPlay();" in main
    ):
        if '"k37_itm_freednf' in main:
            # The replicas check each party member independently.
            main = re.sub(
                r"(?m)^\t+else if \(GetIsObjectValid\(oSword_PM([12])\)\)\n\t+\{\n\t+DestroyObject\(oSword_PM\1\);\n\t+\}",
                r"\tif (GetIsObjectValid(oSword_PM\1))\n\t\t{\n\t\t\tDestroyObject(oSword_PM\1);\n\t\t}",
                main,
            )
    elif '"kor37_shaardan"' in main and "GetShaardanFlag()" in main:
        main = re.sub(r"(?m)^ (?=\S|\t)", "", main)
    else:
        return
    yield '#include "k_inc_kor37"\n\n' + main


def party_literals(s, reference):
    """Distinguish unary minus from a constant or an omitted default argument."""
    code = mask(s)
    if not re.search(r"\bNPC_PLAYER\b|\bExecuteScript\([^;]+, -1\)", code):
        return
    clean = re.sub(r"^// Byte code does not match[^\n]*\n+", "", s)
    clean = re.sub(r"(?m)^ (?=\S|\t)", "", clean)
    literal = replace(clean, {"NPC_PLAYER": "-1"})
    if (
        code.count("NPC_PLAYER") == code.count("SetPartyLeader(NPC_PLAYER)")
        and bytes.fromhex("0403ffffffff 0500000d01") in reference
        and bytes.fromhex("040300000001 1903 0500000d01") not in reference
    ):
        literal = clean
    # The Ruins party selection passes the engine's signed constant directly.
    if (
        code.count("NPC_PLAYER") == 1
        and 'ShowPartySelectionGUI("", NPC_BASTILA, NPC_PLAYER)' in clean
        and bytes.fromhex("0403ffffffff 040300000000 04050000 050002c803") in reference
    ):
        literal = clean
    for candidate in dict.fromkeys([clean, literal]):
        if candidate != s:
            yield candidate
        # ExecuteScript's omitted nScriptVar emits CONSTI -1 directly.
        pattern = r'\bExecuteScript\("[^"\n]+", \w+, -1\)'
        for m in re.finditer(pattern, candidate):
            if mask(candidate)[m.start() :].startswith("ExecuteScript("):
                yield candidate[: m.end() - 5] + ")" + candidate[m.end() :]
    if literal == clean:
        return
    if utility_prefix(reference) and "#include" not in clean:
        yield '#include "k_inc_utility"\n\n' + literal
    yield from ordered_globals(literal, reference)


def early_utility_scene(s, reference):
    """Match the older utility table with an optional conversation pause helper."""
    prefix = utility_initializers()[: 21 * 22] + b"\x2a\x00"
    if not reference.startswith(prefix, 21):
        return
    code = mask(s)
    start = code.find("void main()")
    if start < 0:
        return
    table = "".join(
        f"int intGLOB_{i} = {v};" for i, v in enumerate([*range(20), 1100], 1)
    )
    pause = (
        "void sub1(float floatParam1);void sub1(float floatParam1) {"
        "ActionPauseConversation();DelayCommand(floatParam1, ActionResumeConversation());}"
    )
    compact = re.sub(r"\s+", "", code[:start])
    if compact not in (re.sub(r"\s+", "", table), re.sub(r"\s+", "", table + pause)):
        return
    names = {}
    if "sub1" in compact:
        names["sub1"] = "UT_ActionPauseConversation"
    body = s[start:]
    if 'GetNearestObjectByTag("prisoner",' in body:
        names.update(
            oNearestPrisoner="oPrisoner",
            location1="lPC" if "location1 = GetLocation(oPC)" in code else "lPrisoner",
            location3="lPrisoner",
            location5="lJump",
        )
    if 'GetNearestObjectByTag("BP_JUMP0_WP",' in body:
        names.update(oNearestBP_JUMP0_WP="oJump", oNPC="oPM0")
    body = replace(body, names)
    if not re.search(r"\b(?:intGLOB_|sub)\d+\b", mask(body)):
        yield '#include "k_inc_util_old"\n\n' + body


def early_box_scene(s, reference):
    """The Mystery Box scripts use the original zero-argument EndGame."""
    if b"\x05\x00\x02\x34\x00" not in reference or "EndGame()" not in mask(s):
        return
    if "intGLOB_21 = 1100;" not in s or "void main()" not in mask(s):
        return
    main = s[mask(s).index("void main()") :]
    main = replace(
        main,
        {
            "sub1": "UT_ActionPauseConversation",
            "location1": "lPrisoner",
            "oNearestPrisoner": "oPrisoner",
        },
    )
    for old, new in [
        ("GetGender(oPC) == 1", "GetGender(oPC) == GENDER_FEMALE"),
        (
            "EffectBeam(2051, oPrisoner, 1, 0)",
            "EffectBeam(VFX_BEAM_COLD_RAY, oPrisoner, BODY_NODE_CHEST, FALSE)",
        ),
        ("EffectVisualEffect(3011, 0)", "EffectVisualEffect(VFX_FNF_GRENADE_ION)"),
        ("EffectVisualEffect(1007, 0)", "EffectVisualEffect(VFX_PRO_DROID_DISABLE)"),
        ("EffectVisualEffect(1011, 0)", "EffectVisualEffect(VFX_PRO_FORCE_AURA)"),
        ("ApplyEffectToObject(1, ", "ApplyEffectToObject(DURATION_TYPE_TEMPORARY, "),
        ("ApplyEffectToObject(0, ", "ApplyEffectToObject(DURATION_TYPE_INSTANT, "),
        ("ApplyEffectAtLocation(0, ", "ApplyEffectAtLocation(DURATION_TYPE_INSTANT, "),
    ]:
        main = main.replace(old, new)
    yield '#include "k_inc_util_old"\n\n' + main


def include_resource_source(path, s, folder, reference):
    """Propose a separate executable for K1 NCS resources named like includes."""
    stem = path.stem.lower()
    if stem not in {
        "k_inc_generic",
        "k_inc_walkways",
        "k_inc_gensupport",
        "k_inc_switch",
        "k_inc_unk",
    } or re.search(r"\b(?:main|StartingConditional)\s*\(", mask(s)):
        return

    main = "void main() {\n}\n"
    if stem in {"k_inc_gensupport", "k_inc_switch"}:
        if reference == b"NCS V1.0B" + bytes.fromhex("00000017 1e0000000008 20002000"):
            return main
        return
    if stem == "k_inc_unk":
        if (folder / "k_inc_unk.nss").is_file():
            return '#include "k_inc_unk"\n\n' + main
        return

    def declarations(text):
        return [
            (name, int(value))
            for name, value in re.findall(
                r"(?m)^int[ \t]+(\w+)[ \t]*=[ \t]*(\d+);", mask(text)
            )
        ]

    positions = {0, 1, 2}
    waypoint_flags = {34, 35, 36, 37, 38, 39, 41, 42, 46, 47}
    if stem == "k_inc_walkways":
        entries = [
            (key, value)
            for key, value in declarations(s)
            if value in positions | waypoint_flags
        ]
        if [value for _, value in entries] != [
            *sorted(positions),
            *sorted(waypoint_flags),
        ]:
            return
    else:
        walkways = folder / "k_inc_walkways.nss"
        if not walkways.is_file():
            return
        walking = declarations(walkways.read_text("latin1"))
        generic = declarations(s)
        ambient = [
            (key, value)
            for key, value in generic
            if key.startswith("AMBIENT_PRESENCE_")
        ]
        talents = [
            (key, value) for key, value in generic if key.startswith("GEN_TALENT_")
        ]
        flag_names = {
            value: key
            for key, value in [*walking, *generic]
            if key.startswith("SW_FLAG_") and 20 <= value <= 58
        }
        if len(flag_names) != 39 or len(ambient) != 3 or len(talents) != 4:
            return
        entries = [(key, value) for key, value in walking if value in positions]
        entries.extend(ambient)
        entries.extend((flag_names[value], value) for value in range(20, 59))
        entries.extend(talents)
    return "".join(f"int {key} = {value};\n" for key, value in entries) + "\n" + main


def restore_duel_gender_check(s, reference):
    """Remove a standalone read introduced by the decompiler."""
    if (
        b"TAR_DUELINPROGRESS" not in reference
        or "int int1 = GetGender(GetPCSpeaker());" not in s
        or s.count("\tint3;\n") != 1
        or 'int3 && (!GetGlobalBoolean("TAR_DUELINPROGRESS"))' not in s
    ):
        return
    out = s.removeprefix("// Byte code does not match\n\n").replace("\tint3;\n", "")
    yield replace(out, {"int1": "nGender", "int3": "bMatchesGender"})


def restore_dantooine_training(s, folder, reference):
    """Group the Enclave training callers with their surviving globals."""
    header = '#include "k_inc_dan_train"'
    if (
        header in s
        or not (folder / "k_inc_dan_train.nss").is_file()
        or b"dan_train_store" not in reference
        or s.count("void main()") != 1
    ):
        return
    if '#include "k_inc_dan"' in s and "void UnequipWeapons()" in s:
        yield s.replace('#include "k_inc_dan"', header)
    elif 'stringGLOB_8 = "dan_train_store";' in s:
        main = s[s.index("void main()") :]
        if 'SetGlobalBoolean("DAN_CORT_START", 1);' in main and "sub1();" in main:
            body = main.replace("sub1();", "StartTraining();").replace(
                'SetGlobalBoolean("DAN_CORT_START", 1);',
                'SetGlobalBoolean("DAN_CORT_START", TRUE);',
            )
            yield header + "\n\nvoid StartTraining()\n{\n}\n\n" + body
        elif '"dan13_practice"' in main and "object object3 = sub1();" in main:
            body = replace(
                main,
                {
                    "object3": "oBastila",
                    "object5": "oPCSword",
                    "object7": "oBastilaSword",
                },
            )
            body = body.replace("sub1()", "GetBastila()").replace(
                ", 4, 1)", ", INVENTORY_SLOT_RIGHTWEAPON, TRUE)"
            )
            yield header + "\n\n" + body


def restore_lehon_combat(s, folder, reference):
    """Recover two Lehon callers with a shared early combat implementation."""
    mission = '#include "k_inc_unk_combat_mz"'
    guard = '#include "k_inc_unk_combat_guard"'
    if (
        mission in s
        or guard in s
        or not (folder / "k_inc_unk_combat_common.nss").is_file()
    ):
        return
    if (
        all(
            mark in reference for mark in (b"UNK_PARTYSHOWDOWN", b"mission", b"zaalbar")
        )
        and '#include "k_inc_generic"' in s
        and "GN_DetermineCombatRound(OBJECT_INVALID)" in s
        and (folder / "k_inc_unk_combat_mz.nss").is_file()
    ):
        yield s.replace('#include "k_inc_generic"', mission)
    if (
        all(
            mark in reference
            for mark in (b"rakspawn3", b"Unk_RedHostile", b"g_rakatan01")
        )
        and (folder / "k_inc_unk_combat_guard.nss").is_file()
        and 'SetGlobalBoolean("Unk_RedHostile", 1);' in s
        and s.count("void main()") == 1
        and s.count("void sub1() {") == 1
        and "sub2(OBJECT_INVALID);" in s[s.index("void main()") :]
    ):
        body = replace(
            s[s.index("void sub1() {") :],
            {"sub1": "UNK_SetRedRakataHostile", "sub2": "GN_DetermineCombatRound"},
        )
        body = body.replace(
            'SetGlobalBoolean("Unk_RedHostile", 1);',
            'SetGlobalBoolean("Unk_RedHostile", TRUE);',
        ).replace(
            "ChangeToStandardFaction(oAreaObject, 1);",
            "ChangeToStandardFaction(oAreaObject, STANDARD_FACTION_HOSTILE_1);",
        )
        yield guard + "\n\n" + body


def restore_tatooine_combat(s, folder, reference):
    """Use the common earlier combat include for the Tatooine combat callers."""
    header = '#include "k_inc_tat_combat"'
    generic = '#include "k_inc_generic"'
    ambush = all(
        mark in reference for mark in (b"tat17_darkjedi02", b"tat17_darkjedi03")
    )
    heart = b"tat18_tuskanfac" in reference and b"tat17_sandperdis" in reference
    if (
        header in s
        or not (folder / "k_inc_tat_combat.nss").is_file()
        or not (ambush or heart)
        or b"GENERIC DEBUG *************** START DETERMINE COMBAT ROUND"
        not in reference
    ):
        return
    if generic in s and "GN_DetermineCombatRound(" in s:
        yield s.replace(generic, header)
    elif ambush and s.count("void main()") == 1:
        main = s[s.index("void main()") :]
        if main.count("sub1(OBJECT_INVALID)") == 3:
            main = replace(
                main,
                {
                    "oTat17_darkjedi02": "oDarkJedi02",
                    "oTat17_darkjedi03": "oDarkJedi03",
                    "sub1": "GN_DetermineCombatRound",
                },
            )
            main = re.sub(
                r"(ChangeToStandardFaction\([^,]+), 1\);",
                r"\1, STANDARD_FACTION_HOSTILE_1);",
                main,
            )
            yield header + "\n\n" + main


def restore_qa_cases(s, reference):
    """Restore the earlier QA console dispatch preserved in the BIF bytecode."""
    if (
        "void QA_AddPartyMember(" in s
        or "int nQA = GetRunScriptVar();" not in s
        or "case 1022:" in s
        or "case 142:" not in s
        or not all(
            mark in reference
            for mark in (
                b"All NPCs Added",
                b"K_COMPUTER_SPIKE",
                b"K_REPAIR_PART",
                b"Play Movie: 56B",
            )
        )
    ):
        return
    out = s.replace(
        "void main()", "void QA_AddPartyMember(int nNPC);\n\nvoid main()", 1
    )
    out = out.replace(
        "int nQA = GetRunScriptVar();",
        "int nQA = GetRunScriptVar();\n    Db_PostString(IntToString(nQA), 10, 10, 4.0);",
        1,
    )
    out, removed = re.subn(
        r'^.*oNPC = CreateObject\(OBJECT_TYPE_CREATURE, "g_(?:malare|jordo|xor|jagi|lena)"[^\n]*\n'
        r"[^\n]*DelayCommand\(2\.0,[^\n]*\n",
        "",
        out,
        flags=re.M,
    )
    if removed != 7:
        return
    for number, value in ((1004, "K_SWG_HELENA"), (1005, "KOR_DANEL")):
        out = re.sub(
            rf'(case {number}:.*?SetGlobalNumber\(")(?:KOR_DANEL|K_SWG_HELENA)(")',
            lambda m: m[1] + value + m[2],
            out,
            count=1,
            flags=re.S,
        )
    out = out.replace(
        'SetGlobalNumber("G_CAND_PLOT", 0);',
        'SetGlobalNumber("G_CAND_PLOT", 0);\n            SetGlobalBoolean("G_CAND_THING", TRUE);',
        1,
    )
    out = out.replace("ALIGNMENT_LIGHT_SIDE, 100", "ALIGNMENT_LIGHT_SIDE, 10").replace(
        "ALIGNMENT_DARK_SIDE, 100", "ALIGNMENT_DARK_SIDE, 10"
    )
    party = (
        ("NPC_BASTILA", "p_bastilla"),
        ("NPC_CANDEROUS", "p_cand"),
        ("NPC_CARTH", "p_carth"),
        ("NPC_HK_47", "p_hk47"),
        ("NPC_JOLEE", "p_jolee"),
        ("NPC_JUHANI", "p_juhani"),
        ("NPC_MISSION", "p_mission"),
        ("NPC_T3_M4", "p_t3m4"),
        ("NPC_ZAALBAR", "p_zaalbar"),
    )
    extra = (
        "        case 1022:\n        {\n"
        '            Db_PostString("All NPCs Added", 10, 10, 4.0);\n'
        + "".join(f"            QA_AddPartyMember({npc});\n" for npc, _ in party)
        + """        }
        break;

        case 1023:
        {
            object oSpike = GetItemPossessedBy(GetFirstPC(), "K_COMPUTER_SPIKE");
            object oPart = GetItemPossessedBy(GetFirstPC(), "K_REPAIR_PART");
            if (GetIsObjectValid(oSpike))
            {
                SetItemStackSize(oSpike, 99);
            }
            if (GetIsObjectValid(oPart))
            {
                SetItemStackSize(oPart, 99);
            }
        }
        break;

        case 1024:
        {
            int nExperience;
            int nIndex = 0;
            object oMember;
            for (nIndex; nIndex <= 2; nIndex++)
            {
                oMember = GetPartyMemberByIndex(nIndex);
                if (GetIsObjectValid(oMember))
                {
                    nExperience = 190000 - GetXP(oMember);
                    GiveXPToCreature(oMember, nExperience);
                }
            }
        }
        break;

        case 1025:
        {
            int nExperience;
            int nIndex = 0;
            object oMember;
            for (nIndex; nIndex <= 2; nIndex++)
            {
                oMember = GetPartyMemberByIndex(nIndex);
                if (GetIsObjectValid(oMember))
                {
                    nExperience = 450000 - GetXP(oMember);
                    if (nExperience > 0)
                    {
                        GiveXPToCreature(oMember, nExperience);
                    }
                }
            }
        }
        break;

"""
    )
    out = out.replace("        case 100:\n", extra + "        case 100:\n", 1)
    out, movies = re.subn(
        r'(?m)^(\s*)DelayCommand\(2.0, (PlayMovie\("[^"\n]*"\))\);\n        }',
        r"\1\2;\n        }\n        break;",
        out,
    )
    if movies != 43:
        return
    helper = "void QA_AddPartyMember(int nNPC)\n{\n"
    for index, (npc, template) in enumerate(party):
        test = "else if" if index else "if"
        helper += (
            f"    {test} (nNPC == {npc})\n    {{\n"
            f'        AddAvailableNPCByTemplate({npc}, "{template}");\n    }}\n'
        )
    yield out.rstrip() + "\n\n" + helper + "}\n"


def restore_kashyyyk_and_shaardan(s, folder, reference):
    """Select the distinct early combat includes for the two module callers."""
    generic = '#include "k_inc_generic"'
    if generic not in s:
        return
    if (
        all(mark in reference for mark in (b"kas22_kinrath_05", b"GEN_I_WAS_ATTACKED"))
        and "GN_WalkWayPoints();" in s
        and (folder / "k_inc_generic_v1.nss").is_file()
    ):
        yield s.replace(generic, '#include "k_inc_generic_v1"').replace(
            "GN_WalkWayPoints();", "GN_SetListeningPatterns();"
        )
    if (
        all(
            mark in reference
            for mark in (b"KOR33_SHAARDAN", b"Shaardan Hostile", b"Sword valid")
        )
        and '#include "k_inc_debug"' in s
        and (folder / "k_inc_generic_valor.nss").is_file()
        and (folder / "k_inc_kor37.nss").is_file()
    ):
        yield s.replace(
            generic, '#include "k_inc_generic_valor"\n#include "k_inc_kor37"'
        )


def restore_ambient_spawn(s, folder, reference):
    """Recover one of two listening and waypoint layouts from the vanilla NCS."""
    generic = '#include "k_inc_generic"'
    ambient = '#include "k_inc_gen_ambient"'
    code = mask(s)
    if s.count("void main()") != 1 or b"GEN_I_WAS_ATTACKED" not in reference:
        return
    start = s.index("void main()")
    body = s[start:]
    if (
        ambient not in s
        and (folder / "k_inc_gen_ambient.nss").is_file()
        and b"GEN_CALL_TO_ARMS" in reference
    ):
        if (
            generic in s
            and "GN_SetSpawnInCondition(SW_FLAG_AMBIENT_ANIMATIONS, TRUE);" in body
            and "GN_SetListeningPatterns();" in body
        ):
            yield s.replace(generic, ambient)
        elif (
            "#include" not in code
            and "sub1(intGLOB_70);" in body
            and "sub2();" in body
            and "sub10();" in body
            and 'SetListenPattern(OBJECT_SELF, "GEN_I_WAS_ATTACKED", 1);' in s[:start]
        ):
            body = replace(
                body,
                {
                    "sub1": "GN_SetDayNightPresence",
                    "intGLOB_70": "AMBIENT_PRESENCE_ALWAYS_PRESENT",
                    "sub2": "GN_SetListeningPatterns",
                    "sub10": "GN_WalkWayPoints",
                    "sub13": "GN_SetSpawnInCondition",
                    "intGLOB_100": "SW_FLAG_AI_OFF",
                    "float1": "fDelay",
                },
            )
            body = body.replace("SW_FLAG_AI_OFF, 1", "SW_FLAG_AI_OFF, TRUE")
            body = (
                body.replace(
                    "ActionPlayAnimation(25,",
                    "ActionPlayAnimation(ANIMATION_LOOPING_WELD,",
                )
                .replace(
                    "PlayAnimation(20,", "PlayAnimation(ANIMATION_LOOPING_DEACTIVATE,"
                )
                .replace(
                    "PlayAnimation(15,", "PlayAnimation(ANIMATION_LOOPING_USE_COMPUTER,"
                )
            )
            yield ambient + "\n\n" + body
    if generic in s and "GN_SetListeningPatterns();" in body:
        if (
            "SW_FLAG_WAYPOINT_WALK_STOP_RANDOM" in body
            and "GN_SetWalkWayPointsSeries(2);" in body
            or all(name in body for name in ("SW_FLAG_AI_OFF", "SW_FLAG_BOSS_AI"))
        ):
            out = re.sub(r"(?m)^[ \t]*GN_WalkWayPoints\(\);[^\S\n]*\n", "", body)
            if out != body:
                yield s[:start] + out


def restore_earlier_module_calls(s, folder, reference, profile):
    """Recover call order and early include dependencies from K1 module bytecode."""
    if profile == "conversation":
        if (
            b"dan16_rahasia2" in reference
            and '#include "k_inc_dan"' in s
            and "HasNeverTriggered()" in s
            and (folder / "k_inc_end.nss").is_file()
        ):
            out = re.sub(r"^// Byte code does not match[^\n]*\n+", "", s)
            yield out.replace('#include "k_inc_dan"', '#include "k_inc_end"')
        if (
            all(
                mark in reference
                for mark in (b"UNK_BASTILA_CS", b"bastilae", b"playerwp")
            )
            and "SetPartyLeader(NPC_PLAYER);" in s
            and '#include "k_inc_utility"' in s
            and '#include "k_inc_debug"' in s
            and (folder / "k_inc_unk.nss").is_file()
        ):
            out = (
                s.removeprefix("// Byte code does not match\n")
                .replace(
                    '#include "k_inc_utility"\n#include "k_inc_debug"',
                    '#include "k_inc_unk"',
                )
                .replace("SetPartyLeader(NPC_PLAYER);", "SetPartyLeader(-1);")
            )
            yield from delay_precision(out, reference)
        return
    if profile != "stock":
        return
    generic = '#include "k_inc_generic"'
    if (
        generic in s
        and s.count("GN_WalkWayPoints();") == 1
        and b"GEN_I_WAS_ATTACKED" in reference
        and b"GEN_CALL_TO_ARMS" in reference
    ):
        yield s.replace("GN_WalkWayPoints();", "GN_SetListeningPatterns();")
    if (
        generic in s
        and '#include "k_inc_utility"' not in s
        and s.count("GN_WalkWayPoints();") == 1
        and 'Db_PostString("WALKING", 5, 5, 5.0);' in s
        and b"WALKING" in reference
        and (folder / "k_inc_utility.nss").is_file()
    ):
        yield s.replace(generic, '#include "k_inc_utility"\n' + generic).replace(
            "GN_WalkWayPoints();", "DelayCommand(0.1, GN_WalkWayPoints());"
        )
    locals_order = "object oNPC;\n\t\t\tint nCount;"
    if (
        generic in s
        and '"k_inc_tar"' in s
        and locals_order in s
        and b"HENDAR SAFE" in reference
        and (folder / "k_inc_gen_early.nss").is_file()
    ):
        out = s.replace(generic, '#include "k_inc_gen_early"').replace(
            locals_order, "int nCount;\n\t\t\tobject oNPC;"
        )
        yield re.sub(
            r"(?m)^\s*else if \(nUser == 1011\)[^\n]*\n\s*\{\s*\}\n", "\n", out
        )
    if (
        '#include "k_inc_unk"' in s
        and "UNK_SetRedRakataHostile();" in s
        and all(
            mark in reference for mark in (b"rakspawn1", b"rakspawn2", b"g_rakatan05")
        )
        and (folder / "k_inc_unk_early.nss").is_file()
    ):
        lookup = r'(?m)^\s*object (oRak[12]) = (GetObjectByTag\("rakspawn[12]", 0\));\n'
        names = dict(re.findall(lookup, s))
        if len(names) == 2:
            out = re.sub(lookup, "\n", s)
            out = replace(out, names).replace(
                '#include "k_inc_unk"', '#include "k_inc_unk_early"'
            )
            yield re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", out)


def restore_small_scene_calls(s, folder, reference, profile):
    """Restore calls and local slots seen in the original K1 scene bytecode."""
    if (
        profile == "conversation-5"
        and b"tat17_01cust_01" in reference
        and "GetDockingPaidLocal(oCustoms)" in s
        and '#include "k_inc_debug"' in s
        and '#include "k_inc_tat"' in s
        and (folder / "k_inc_tat_customs.nss").is_file()
    ):
        yield s.replace('#include "k_inc_debug"\n', "").replace(
            '#include "k_inc_tat"', '#include "k_inc_tat_customs"'
        )
    if profile == "stock":
        if (
            b"BP_JUMP0_WP" in reference
            and b"BP_MOVE2_WP" in reference
            and "UT_TeleportWholeParty(" in s
            and '#include "k_inc_utility"' in s
            and (folder / "k_inc_util_jump.nss").is_file()
        ):
            yield s.replace('#include "k_inc_utility"', '#include "k_inc_util_jump"')
        freyyr = "if (GetFreyyrDeadGlobal() == TRUE)"
        if (
            '"k_inc_kas"' in s
            and b"kas_SpawnGorwook" in reference
            and b"kas_FreyyrDead" in reference
            and s.count(freyyr) == 2
        ):
            yield s.replace(freyyr, "if (GetGorwookenSpawnGlobal() == TRUE)", 1)
        if (
            b"MAN_HRAKERT_DONE" in reference
            and '"MAN_HRAKERT_DONE"' in s
            and "#include" not in s
            and (folder / "k_inc_man.nss").is_file()
        ):
            yield '#include "k_inc_man"\n\n' + s
        if (
            all(mark in reference for mark in (b"man26_drdcut05", b"wp_jail03"))
            and "UT_StoreParty();" in s
            and '#include "k_inc_utility"' in s
            and '#include "k_inc_man_arrest"' not in s
            and (folder / "k_inc_man_arrest.nss").is_file()
        ):
            yield s.replace('#include "k_inc_utility"', '#include "k_inc_man_arrest"')
        if (
            b"tat18_leavekrayt" in reference
            and b"\x05\x00\x00\xc4\x02" in reference
            and s.count("JumpToObject(oWaypoint)") == 3
            and "ActionJumpToObject(oWaypoint)" not in s
        ):
            yield s.replace(
                "JumpToObject(oWaypoint)",
                "DelayCommand(0.5, ActionJumpToObject(oWaypoint))",
            )
        if (
            b"G_FinalChoice" in reference
            and b"Jolee" in reference
            and b"Juhani" in reference
            and "#include" not in s
            and (folder / "k_inc_unk.nss").is_file()
            and s.count("CONVERSATION_TYPE_CINEMATIC") == 1
        ):
            yield '#include "k_inc_unk"\n\n' + s.replace(
                "CONVERSATION_TYPE_CINEMATIC", "CONVERSATION_TYPE_COMPUTER"
            )
        grenade_locals = ('//string sGren = "flash_gren";', "//location lGren = ")
        if all(
            mark in reference
            for mark in (b"flash_gren", b"GRENADE_WP", b"cb_gr_boncehard1")
        ) and all(s.count(line) == 1 for line in grenade_locals):
            for line in grenade_locals:
                s = s.replace(line, line[2:])
            yield s
    if profile == "conversation":
        if (
            b"tat20_09first_01" in reference
            and 'UT_NPC_InitConversation("tat20_09first_01", "", OBJECT_INVALID);' in s
            and '#include "k_inc_utility"' in s
            and (folder / "k_inc_tat.nss").is_file()
        ):
            out = s.removeprefix("// GetStringByStrRef hotfix\n\n")
            yield out.replace('#include "k_inc_utility"', '#include "k_inc_tat"')
        if (
            all(
                mark in reference
                for mark in (b"newfight", b"first if", b"second if", b"UNK_TEMP11")
            )
            and '#include "k_inc_unk"' in s
            and s.count("SetPartyLeader(NPC_PLAYER);") == 1
            and (folder / "k_inc_utility.nss").is_file()
            and (folder / "k_inc_debug.nss").is_file()
        ):
            out = s.removeprefix("// Byte code does not match\n\n")
            yield out.replace(
                '#include "k_inc_unk"',
                '#include "k_inc_utility"\n#include "k_inc_debug"',
            ).replace("SetPartyLeader(NPC_PLAYER);", "SetPartyLeader(-1);")
        if (
            all(
                mark in reference
                for mark in (b"tar03_brejik031", b"RaceAnnoun031", b"Tar_SwoopRace")
            )
            and s.startswith("// Byte code does not match\n\n")
            and "#include" not in s
            and (folder / "k_inc_tar.nss").is_file()
        ):
            out = place_before(
                s.removeprefix("// Byte code does not match\n\n"),
                [("oTar03_brejik031 = CreateObject", "oBastilla03 = GetObjectByTag")],
            )
            if out:
                yield '#include "k_inc_tar"\n\n' + out
        door_locals = (
            "//object oPC = GetFirstPC();",
            '//object oDroid = GetObjectByTag("k38a_assassindrd", 0);',
            '//object oDoor = GetObjectByTag("k38a_door_locked", 0);',
        )
        if all(
            mark in reference for mark in (b"k38a_assassindrd", b"k38a_door_locked")
        ) and all(s.count(line) == 1 for line in door_locals):
            out = s.removeprefix("// Byte code does not match\n\n")
            for line in door_locals:
                out = out.replace(line, line[2:])
            yield out


def restore_elder_conversation(s, folder, reference):
    """Restore the earlier Lehon party-leader and conversation calls."""
    include = '#include "k_inc_unk_elder"'
    setup = "SetPartyLeader(NPC_PLAYER);"
    speaker = "object oPC = GetFirstPC();"
    call = "ActionStartConversation(oPC,"
    if (
        include in s
        or not (folder / "k_inc_unk_elder.nss").is_file()
        or not all(
            mark in reference for mark in (b"setting leader 1", b"unk42_redelder")
        )
        or not all(s.count(line) == 1 for line in ("void main()", setup, speaker, call))
    ):
        return
    body = s[s.index("void main()") :]
    body = re.sub(r"(?m)^\s*" + re.escape(speaker) + r"[^\S\n]*\n", "\n", body)
    indent = re.search(r"(?m)^([ \t]*)" + re.escape(setup), body)[1]
    body = body.replace(
        setup,
        'Db_PostString("setting leader 1");\n'
        + indent
        + "Db_PrintInteger(SetPartyLeader(-1));",
    ).replace(call, "ActionStartConversation(GetFirstPC(),")
    yield include + "\n\n" + body


def restore_utility_triggers(s, reference):
    """Restore utility globals and the surviving bodies of three K1 triggers."""
    if "#include" in s or not utility_prefix(reference):
        return
    header = '#include "k_inc_utility"\n\n'
    stampede = "EventUserDefined(1100)"
    if (
        '"tar05_stampy"' in s
        and s.count(stampede) == 1
        and b"\x27\x01\xff\xff\xff\xe4\x00\x04" in reference
    ):
        yield header + s.replace(stampede, "EventUserDefined(HOSTILE_RETREAT)")
    if all(tag in reference for tag in (b"kor33_lashowe", b"k33a_way_lashowe")):
        out = place_before(s, [("object oLash =", "object oWP_Mook1 =")])
        if out and 0 <= s.find("object oLash =") < s.find("object oWP_Lash ="):
            yield header + out
    if all(tag in reference for tag in (b"juhani", b"hk47", b"t3m4")):
        guard = re.compile(r'(if )\((sPtyTag == "cand" [^\n]+ == "t3m4") &&')
        out, count = guard.subn(r"\1((\2) &&", s)
        if count == 1:
            yield header + out


def restore_galaxy_transit(s, folder, reference):
    """Use the earlier transit functions shared by the BIF and RIM resources."""
    header = '#include "k_inc_galaxmap_early"'
    if (
        not (folder / "k_inc_galaxmap_early.nss").is_file()
        or header in s
        or not all(marker in reference for marker in (b"ebo_m44aa", b"05_2a", b"05_2c"))
        or s.count("void main()") != 1
    ):
        return
    if (
        '#include "k_inc_ebonhawk"' in s
        and '#include "k_inc_stunt"' in s
        and "ST_GetTakeOffRender()" in s
        and "ST_GetLandingRender()" in s
    ):
        yield s.replace('#include "k_inc_ebonhawk"', header).replace(
            '#include "k_inc_stunt"\n', ""
        )
    elif (
        'StartNewModule("ebo_m44aa", "", "17"' in s
        and 'StartNewModule("ebo_m12aa", sub4(), "8", sub3()' in s
        and 'GetGlobalNumber("K_FUTURE_NUMBER")' in s
    ):
        main = replace(
            s[s.index("void main()") :],
            {
                "sub1": "EBO_GetPlanetFrom2DA",
                "sub2": "ST_PlayLevCaptureStunt",
                "sub3": "ST_GetLandingRender",
                "sub4": "ST_GetTakeOffRender",
                "int1": "nSelected",
                "nGlobal": "nCurrent",
                "int6": "nStarMap",
                "int8": "nLevCapture",
            },
        )
        yield header + "\n\n" + main.rstrip() + "\n"


def restore_early_triggers(s, folder, reference, profile):
    """Select the earlier includes for the surviving K1 trigger bytecode."""
    if profile == "conversation-5":
        if (
            (folder / "k_inc_util_spawn.nss").is_file()
            and (folder / "k_inc_debug_raw.nss").is_file()
            and "UT_CreateObject(" in s
            and '"K_MESSENGER_SPAWN"' in s
            and b"MESSENGER SCRIPT FIRING" in reference
            and b"\x05\x00\x00\xcc\x05" in reference
            and '#include "k_inc_utility"' in s
            and '#include "k_inc_debug"' in s
        ):
            yield s.replace(
                '#include "k_inc_utility"', '#include "k_inc_util_spawn"'
            ).replace('#include "k_inc_debug"', '#include "k_inc_debug_raw"')
        return
    if profile != "stock":
        return
    if (
        "G_Party_Init_Trig" in s
        and '#include "k_inc_generic"' in s
        and '#include "k_inc_utility"' in s
        and (folder / "k_inc_gen_party.nss").is_file()
    ):
        yield s.replace(
            '#include "k_inc_generic"', '#include "k_inc_gen_party"'
        ).replace('#include "k_inc_utility"', '#include "k_inc_util_old"')
    if (
        "AwardStealthXP(GetFirstPC());" in s
        and "HasNeverTriggered()" in s
        and '#include "k_inc_dan"' in s
        and (folder / "k_inc_dan_stealth.nss").is_file()
    ):
        yield s.replace('#include "k_inc_dan"', '#include "k_inc_dan_stealth"')


def restore_early_spawn_utility(s, folder, reference):
    """Use the earlier plot award and creation helper in the spawn scripts."""
    header = '#include "k_inc_utility"'
    if (
        (folder / "k_inc_util_spawn.nss").is_file()
        and s.count(header) == 1
        and "UT_SetPlotBooleanFlag(" in s
        and reference.startswith(utility_initializers()[: 21 * 22] + b"\x2a\x00", 21)
        and (b"wp_prey_start" in reference or b"K_WAY_STAR_MAP" in reference)
    ):
        yield s.replace(header, '#include "k_inc_util_spawn"').replace(
            "UT_SetPlotBooleanFlag(", "UT_SetPlotBooleanFlagEarly("
        )


def restore_computer_history(s, folder, reference):
    """Select the observed computer helpers and grenade event operands."""
    utility = '#include "k_inc_utility"'
    debug = '#include "k_inc_debug"'
    if utility in s and debug in s and (folder / "k_inc_util_old.nss").is_file():
        old_prefix = utility_initializers()[: 21 * 22]
        if (
            (folder / "k_inc_debug_raw.nss").is_file()
            and "Db_MyPrintString(" in s
            and "SKILL_COMPUTER_USE" in s
            and any(reference.startswith(old_prefix + b"\x2a\x00", i) for i in (21, 23))
        ):
            yield s.replace(debug, '#include "k_inc_debug_raw"').replace(
                utility, '#include "k_inc_util_old"'
            )
        if (
            (folder / "k_inc_gen_com_early.nss").is_file()
            and '#include "k_inc_generic"' in s
            and "UT_RemoveRepairParts(nAmount);" in s
            and "SW_PLOT_REPAIR_ACTIVATE_PATROL_ROUTE" in s
            and reference.startswith(old_prefix, 21)
            and b"Skill Total " in reference
        ):
            yield s.replace(utility, '#include "k_inc_util_old"').replace(
                '#include "k_inc_generic"', '#include "k_inc_gen_com_early"'
            )
    flag = "GetSpellId(), SWFP_HARMFUL"
    if (
        '#include "k_inc_force"' in s
        and "GR_GetGrenadeDC(" in s
        and s.count(flag) == 9
        and reference.count(bytes.fromhex("040300000001 050000f800")) == 9
    ):
        yield s.replace(flag, "GetSpellId(), TRUE")


def restore_forge_helpers(s, folder, reference):
    """Select the reconstructed captive and spawner helpers."""
    if s.count("void main()") != 1:
        return
    main = s[s.index("void main()") :]
    if (
        (folder / "k_inc_sta_captive.nss").is_file()
        and "void CaptiveFaction(int nFaction)" in s
        and b"sta_plc_captive" in reference
        and b"sta_45darthMalak" in reference
    ):
        yield '#include "k_inc_sta_captive"\n\n' + main
    if (
        (folder / "k_inc_sta_spawn.nss").is_file()
        and "int MookCount()" in s
        and "MookCount() <= 4" in main
        and b"K_STA_HORDE" in reference
    ):
        yield '#include "k_inc_sta_spawn"\n\n' + main


def restore_scene_lookups(s, reference):
    """Restore the observed Calo lookup and Leviathan encounter arguments."""
    calo = '//object oCalo = GetObjectByTag("calo031", 0);'
    if calo in s and b"calo031" in reference and "UT_TeleportWholeParty(" in s:
        yield s.replace(calo, calo[2:], 1)
    old = "-1, -1, -1, -1"
    if (
        "case 2000:" in s
        and "GetDistanceBetween(OBJECT_SELF, oNearest) < 15.0" in s
        and s.count(old) == 2
        and '#include "k_inc_utility"' not in s
        and utility_prefix(reference)
    ):
        yield '#include "k_inc_utility"\n\n' + s.replace(
            old, "0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF"
        )


def restore_transit_scene(s, folder, reference):
    """Restore the return trigger, cell escape and earlier Manaan race state."""
    if (
        "if(nXor == 1)" in s
        and b"K_XOR_AMBUSH_SPAWN" in reference
        and bytes.fromhex("050002bb01") in reference
    ):
        yield s.replace(
            "if(nXor == 1)", "if(nXor == 1 && IsNPCPartyMember(NPC_JUHANI))"
        )
    if (
        'switch (GetGlobalNumber("lev_escape"))' in s
        and "void SwitchPlayer(int nChar)" in s
        and "DelayCommand(1.0, LEV_StripCharacter" not in s
        and b"lev40_ptylocker" in reference
        and s.count("LEV_StripCharacter(GetFirstPC()") == 2
    ):
        out = re.sub(r"(LEV_StripCharacter\([^\n]+\));", r"DelayCommand(1.0, \1);", s)
        for note in ("Jail breaker is HK.", "Jail breaker is T3."):
            out = re.sub(r"(// " + re.escape(note) + r"\n)\s*break;\n", r"\1", out)
        out = re.sub(r"(?m)^[ \t]+return;\n", "", out, count=1)
        out = re.sub(r"^// Byte code does not match[^\n]*\n\n", "", out)
        yield re.sub(r"(?m)^ +(?=[\t}#]|void )", "", out)
    utility = '#include "k_inc_man"'
    if (
        (folder / "k_inc_man_race.nss").is_file()
        and utility in s
        and "InitiateSitters();" in s
        and b"MAN_BEST_MSEC" in reference
        and all(
            b"\x04\x03" + t.to_bytes(4, "big") in reference
            for t in (2382, 2325, 2250, 2248)
        )
    ):
        out = s.replace(utility, '#include "k_inc_man_race"')
        out = out.removeprefix("// GetStringByStrRef hotfix\n\n")
        out = replace(
            out,
            {
                "2382": "QUEEDLE_TIME",
                "2325": "CASSANDRA_TIME",
                "2250": "JAX_TIME",
                "2248": "CHAMP_TIME",
            },
        )
        out = out.replace("GetStringByStrRef(32289)", "RACE_DEFAULT").replace(
            "SetOpponent(0)", "SetOpponent(NONE)"
        )
        for i, entrant in enumerate(
            ("QUEEDLE", "CASSANDRA", "JAX", "QUEEDLE_CHAMP"), 1
        ):
            out = out.replace(f"nOpponent == {i}", f"nOpponent == {entrant}")
        yield out


def restore_wookie_animation(s, reference):
    """Restore the friend-animation fallback and the final empty event."""
    if (
        "GN_CheckShouldFlee()" not in s
        or b"GENERIC DEBUG *************** Clear 2600" not in reference
        or "SetFacingPoint(vPosition);" not in s
    ):
        return
    indent = "\t" * 6
    old_else = indent + "}\n" + indent + "else\n"
    end = "\t" * 7 + "}\n" + "\t" * 4 + "}\n" + "\t\t}\n    else if (nUser == 1002)"
    if s.count(old_else) != 1 or s.count(end) != 1:
        return
    out = s.replace(old_else, indent + "\telse\n")
    out = out.replace(
        end, "\t" * 7 + "}\n" + indent + "}\n" + end[len("\t" * 7 + "}\n") :]
    )
    out = re.sub(
        r"(?m)^.*GetNearestCreature\(.*$",
        lambda m: m[0].replace("-1", "0xFFFFFFFF"),
        out,
    )
    yield from missing_user_event(out, reference)


def restore_ebo_history(s, folder, reference, profile):
    """Select the Ebon Hawk helpers and events retained in the target NCS."""
    if profile == "conversation":
        for current, earlier, marker, newer in (
            (
                "k_inc_ebonhawk",
                "k_inc_ebo_early",
                b"ebo_bast_vision",
                b"I am going to talk",
            ),
            (
                "k_inc_stunt",
                "k_inc_stunt_early",
                b"Firing Anim 09 for Space",
                b"New Print Line Confirmation",
            ),
        ):
            directive = f'#include "{current}"'
            if (
                directive in s
                and (folder / (earlier + ".nss")).is_file()
                and marker in reference
                and newer not in reference
            ):
                out = s.replace(directive, f'#include "{earlier}"')
                out = re.sub(r"^// Byte code does not match[^\n]*\n\n", "", out)
                yield re.sub(r"(?m)^ +(?=[\t}#]|void main)", "", out)
        return
    if profile != "stock":
        return
    utility = '#include "k_inc_utility"'
    if (
        "STANDARD_FACTION_GIZKA_1" in s
        and "nUser == 666" in s
        and s.count(utility) == 1
        and '#include "k_inc_generic"' not in s
        and b"DAMAGED" in reference
        and b"\x04\x03\x00\x00\x03\xf3" not in reference
    ):
        out, count = re.subn(
            r"(?m)^\telse if \(nUser == 1011\)[^\n]*\n\t\{\s*\}\n",
            "",
            s,
        )
        if count == 1:
            yield out.replace(utility, '#include "k_inc_generic"\n' + utility)


def restore_dantooine_random(s, reference):
    """Restore the boolean expression before the shared return."""
    expr = 'GetGlobalNumber("DAN_RANDOM") && (5 == (5 || 6))'
    if (
        s.count(expr) == 1
        and "if (nRandom > 0 && nRandom < 6)" in s
        and b"DAN_RANDOM" in reference
    ):
        yield (
            "int StartingConditional() {\n"
            "\tint bResult;\n"
            "\tint nRandom;\n\n"
            '\tbResult = (nRandom > 0 && nRandom < 6) && (GetGlobalNumber("DAN_RANDOM") == (5 || 6));\n\n'
            "\treturn bResult;\n"
            "}\n"
        )


def restore_starmap_helper(s, folder, reference):
    """Select the earlier Star Map helper when the NCS retains its diagnostic."""
    utility = '#include "k_inc_utility"'
    call = "UT_StarMap4RunStarMap()"
    if (
        not (folder / "k_inc_map_old.nss").is_file()
        or not (
            b"K_STAR_MAP Before = " in reference
            and b"v3.0 - K_STAR_MAP Before = " not in reference
        )
        or s.count(utility) != 1
        or s.count(call) != 1
    ):
        return
    header = '#include "k_inc_map_old"'
    if (
        b"K_TAT_STAR_MAP" in reference
        and '"tat18_wp_map1"' in s
        and (folder / "k_inc_tat.nss").is_file()
    ):
        header = '#include "k_inc_tat"\n' + header
    yield s.replace(utility, header).replace(call, "UT_StarMap4RunStarMapEarly()")


def restore_zone_sources(s, folder, reference):
    """Use the earlier zone globals and preserve the failed-transition jump."""
    if (
        '#include "k_inc_zone"' in s
        and (folder / "k_inc_zone_early.nss").is_file()
        and reference[903:909] == bytes.fromhex("04 03 00 00 00 3b")
    ):
        yield s.replace('#include "k_inc_zone"', '#include "k_inc_zone_early"')
    fade_out = "    SetGlobalFadeOut();\n"
    fade_in = "    SetGlobalFadeIn(0.0,0.5);\n"
    if (
        'GetNearestObjectByTag("wp_transabort")' in s
        and b"wp_transabort" in reference
        and s.count(fade_out + fade_in) == 1
    ):
        yield s.replace(fade_out + fade_in, "")


def restore_scene_cues(s, reference):
    """Restore the order and operands observed in several area scripts."""
    fade = "SetGlobalFadeOut();"
    delayed_fade = "DelayCommand(0.5, SetGlobalFadeIn(0.0, 0.5));"
    teleport = 'UT_TeleportWholeParty(GetObjectByTag("wp_player", 0),'
    if (
        b"dan15_starmapobj" in reference
        and teleport in s
        and s.find(fade) >= 0
        and s.find(fade) < s.find('AddJournalQuestEntry("dan_ruins", 20, 0);')
        and s.find(delayed_fade) > s.find(teleport)
    ):
        out = place_before(s, [(fade, teleport), (delayed_fade, teleport)])
        if out:
            yield out
    debug = 'Db_PostString("Bastila Talk Script Firing v4.0",'
    bastila = 'int nBast = GetGlobalNumber("K_SWG_BASTILA");'
    if (
        b"Bastila Talk Script Firing v4.0" in reference
        and "EBO_ShouldBastilaStartConversation()" in s
        and 0 <= s.find(bastila) < s.find(debug)
    ):
        out = place_before(s, [(debug, bastila)])
        if out:
            yield replace(out, {"int5": "bTalkedTo"})
    if (
        '#include "k_inc_dan"' in s
        and b"DAN_ROMANCE_PLOT" in reference
        and 'GetGlobalNumber("DAN_ROMANCE_PLOT") == 4' in s
    ):
        yield s.replace(
            'GetGlobalNumber("DAN_ROMANCE_PLOT") == 4',
            'GetGlobalNumber("DAN_ROMANCE_PLOT") == ROMANCE_DONE',
        )
    if (
        "eStuck = EffectParalyze();" in s
        and "GetHasSpellEffect(124) && !GetHasSpellEffect(125)" in s
        and b"\x05\x00\x02\xf3\x00" in reference
    ):
        yield s.replace(
            "eStuck = EffectParalyze();", "eStuck = EffectCutSceneParalyze();"
        ).replace(
            "GetHasSpellEffect(124) && !GetHasSpellEffect(125)",
            "GetHasSpellEffect(124, oTarget) && !GetHasSpellEffect(125, oTarget)",
        )
    first_waypoint = 'object oWP_NPC01 = GetWaypointByTag("kas22_wp_reb_01");'
    guard_waypoint = 'object oWP_NPC16 = GetWaypointByTag("kas22_wookguard1");'
    if (
        b"kas22_wookguard1" in reference
        and "void Spawn_LS_Ending_NPCs()" in s
        and 0 <= s.find(first_waypoint) < s.find(guard_waypoint)
    ):
        first_spawn = 'CreateObject(OBJECT_TYPE_CREATURE, "kas22_rebczer_01",'
        moves = [
            (guard_waypoint, first_waypoint),
            (
                'object oWP_NPC17 = GetWaypointByTag("kas22_wookguard2");',
                first_waypoint,
            ),
            ("location lNPC13 = GetLocation(oWP_NPC16);", "location lNPC01 ="),
            ("location lNPC14 = GetLocation(oWP_NPC17);", "location lNPC01 ="),
            (
                'CreateObject(OBJECT_TYPE_CREATURE, "kas22_wookgrd_01", lNPC13,',
                first_spawn,
            ),
            (
                'CreateObject(OBJECT_TYPE_CREATURE, "kas22_wookgrd_01", lNPC14,',
                first_spawn,
            ),
        ]
        out = place_before(s, moves)
        if out:
            yield out


def restore_area_order(s, reference):
    if (
        'GetObjectByTag("K_SWG_HELENA01", 0)' in s
        and b"K_SWG_BODY_LOC" in reference
        and s.count("\tSandpeopleDisguiseUsable();\n") == 1
    ):
        call = "\tSandpeopleDisguiseUsable();\n"
        before = "void main() {\n"
        out = s.replace(call, "").replace(before, before + call)
        if out != s:
            yield out
    if (
        '"k38a_door_locked"' in s
        and b"k38a_door_locked" in reference
        and "\t//int nState;\n" in s
        and "UT_GetPlotBooleanFlag(oDoor, SW_PLOT_BOOLEAN_02)" in s
    ):
        yield s.replace("\t//int nState;\n", "\tint nState;\n")


def grenade_check(s, reference):
    """Restore the inventory result slot and the observed no-fade argument."""
    declaration = "\tint nGrenCheck;\n"
    pile = '\tobject oPile = GetObjectByTag("tar05_corpsepile", 0);'
    destroy = "DestroyObject(oInvItem);"
    if (
        s.count(declaration) != 1
        or s.count(pile) != 1
        or s.count(destroy) != 1
        or b"EATING - " not in reference
    ):
        return
    out = s.replace(declaration, "").replace(pile, "\tint nGrenCheck;\n" + pile)
    yield replace(
        out.replace(destroy, "DestroyObject(oInvItem, 0.0, TRUE);"),
        {
            "nGrenCheck": "bHasGrenade",
        },
    )


TAT_DIALOG_NAMES = {
    "sub1": "GN_GetSpawnInCondition",
    "sub2": "GN_MyPrintString",
    "sub3": "GN_RespondToShout",
    "sub4": "GN_MyPrintShoutString",
    "sub5": "GN_ReturnDebugName",
    "sub6": "GN_DetermineCombatRound",
    "intGLOB_80": "SW_FLAG_EVENT_ON_DIALOGUE",
    "intGLOB_103": "SW_FLAG_AI_OFF",
}


# TSL Steam modules/003ebo_s.rim, k_inc_handfight.ncs
HANDMAIDEN_FIGHT_NCS = "9047b5271326197cbdd3850bcfbb650499186f0ea47d83f2a6e2f775964f68be"
HANDMAIDEN_PARTY_TAGS = (
    (0, "NPC_ATTON", "atton"),
    (1, "NPC_BAO_DUR", "baodur"),
    (2, "NPC_CANDEROUS", "mand"),
    (11, "NPC_DISCIPLE", "disciple"),
    (3, "NPC_G0T0", "g0t0"),
    (4, "NPC_HANDMAIDEN", "handmaiden"),
    (10, "NPC_HANHARR", "hanharr"),
    (5, "NPC_HK_47", "hk47"),
    (6, "NPC_KREIA", "kreia"),
    (7, "NPC_MIRA", "mira"),
    (8, "NPC_T3_M4", "t3m4"),
    (9, "NPC_VISAS", "visasmarr"),
)


def handmaiden_tag_helpers(s, code, shipped):
    """Find the exact ordered party-tag switch and its original source span."""
    tokens = re.compile(LEX.pattern + r"|[^\s]")
    for name, signature, body, start in functions(code):
        if signature != ("string", ("int",)):
            continue
        header = HEADER.match(code, start)
        parameter = re.fullmatch(r"\s*int\s+(\w+)\s*", header[3])
        if not parameter or code.count("{", 0, start) != code.count("}", 0, start):
            continue
        expected = f"switch ({parameter[1]}) {{"
        for value, symbol, tag in HANDMAIDEN_PARTY_TAGS:
            result = f'return "{tag}";'
            case = symbol if shipped else value
            if shipped:
                result = "{ " + result + " }"
            expected += f"case {case}: {result} break;"
        expected += '} return "ERROR";'
        end = header.end() + len(body)
        actual = [
            token for token in tokens.findall(s[header.end() : end])
            if not token.startswith(("//", "/*"))
        ]
        if actual == tokens.findall(expected):
            yield name, header.start(1), end + 1


def handmaiden_party_include(s, path, folder):
    """Bind the Ebon Hawk fight's flattened helper to the shipped TSL include."""
    header = folder / "k_inc_glob_party.nss"
    if not header.is_file():
        return
    owners = {
        entry for directory in {path.parent.resolve(), folder.resolve()}
        for entry in directory.iterdir() if entry.name.casefold() == header.name
    }
    if owners != {folder.resolve() / header.name}:
        return
    code = mask(s)
    if "#" in code or re.search(r"\bGetNPCTag\b", code):
        return
    global_reads = re.finditer(r"\bGetGlobalNumber\s*\(([^()]*)\)", code)
    if not any(
        s[call.start(1) : call.end(1)].strip() == '"003EBO_Hand_Fight"'
        for call in global_reads
    ):
        return
    shipped = header.read_text("latin1")
    shipped_code = mask(shipped)
    helpers = [name for name, *_ in handmaiden_tag_helpers(shipped, shipped_code, True)]
    if helpers != ["GetNPCTag"]:
        return
    declarations = re.findall(r"(?m)^\s*\w+\s+GetNPCTag\s*\(", shipped_code)
    if len(declarations) != 2:
        return

    flattened = list(handmaiden_tag_helpers(s, code, shipped=False))
    if len(flattened) != 1:
        return
    name, start, end = flattened[0]
    if not re.fullmatch(r"sub\d+", name) or len(re.findall(rf"\b{name}\b", code)) != 3:
        return
    prototype = re.search(
        rf"(?m)^[ \t]*string\s+{name}\s*\(\s*int\s+\w+\s*\)\s*;[ \t]*\r?\n",
        code,
    )
    call = re.search(
        rf"\bGetObjectByTag\s*\(\s*{name}\s*\(\s*\w+\s*\)\s*,\s*0\s*\)",
        code,
    )
    if not prototype or not call or not prototype.end() <= start < end <= call.start():
        return
    # Leave comments and unrelated text untouched. The matching declarations
    # occupy their own lines in the decompiled source.
    start_of_line = s.rfind("\n", 0, start) + 1
    trailing = re.match(r"[ \t]*\r?\n(?:[ \t]*\r?\n)?", s[end:])
    if s[start_of_line:start].strip() or not trailing:
        return
    proto_start, proto_end = prototype.span()
    if s[proto_start:proto_end].strip() != code[proto_start:proto_end].strip():
        return
    if any(token.startswith(("//", "/*")) for token in LEX.findall(s[start:end])):
        return
    newline = "\r\n" if "\r\n" in s[proto_start:proto_end] else "\n"
    body = s[:proto_start] + s[proto_end:start_of_line] + s[end + trailing.end() :]
    return f'#include "k_inc_glob_party"{newline}{newline}' + replace(
        body, {name: "GetNPCTag"}
    )


def tat_dialog_include(s, folder):
    """Replace an identical flattened Tatooine dialogue include."""
    header = folder / "k_inc_tat_dialog.nss"
    if not header.is_file() or s.count("void main()") != 1:
        return
    start = s.index("void main()")
    expected = header.read_text("latin1").partition("\n\n")[2]
    if encode_source(replace(s[:start], TAT_DIALOG_NAMES).rstrip()) != encode_source(
        expected.rstrip()
    ):
        return
    names = {**TAT_DIALOG_NAMES, "int1": "nShoutIndex"}
    return '#include "k_inc_tat_dialog"\n\n' + replace(s[start:], names)


def dialog_scope(s, reference):
    """Restore the local inside the shared shout setup block."""
    if b"GENERIC SHOUT DEBUG *************** Clear 2200" not in reference:
        return
    pattern = (
        r"(?m)^(?P<indent>[ \t]+)int int1;\n(?P=indent)\{\n"
        r"(?P=indent)\tint nStyle = GetPartyAIStyle\(\);"
    )
    sites = list(re.finditer(pattern, s))
    if len(sites) != 1:
        return
    site = sites[0]
    indent = site["indent"]
    block = (
        f"{indent}{{\n{indent}\tint int1;\n{indent}\tint nStyle = GetPartyAIStyle();"
    )
    out = s[: site.start()] + block + s[site.end() :]
    yield re.sub(r"(?m)^ +(?=[\t}])", "", out)


def proposals(path, folder, reference, profile="stock"):
    s = path.read_text("latin1")
    if "\x00" in s:
        raise ValueError("NSS input contains NUL")
    if profile == "destroy-object":
        if (
            (folder / "k_inc_man_area0.nss").is_file()
            and b"\x05\x00\x00\xf1\x02" in reference
            and '"man28_inssel"' in s
            and "intGLOB_45" in s
            and s.count("void main()") == 1
        ):
            body = replace(
                s[s.index("void main()") :],
                {
                    "int3": "nSpawnIndex",
                    "oMan28_inssel": "oSelkath",
                    "intGLOB_45": "SW_PLOT_BOOLEAN_10",
                    "sub1": "UT_GetPlotBooleanFlag",
                    "sub2": "UT_SetPlotBooleanFlag",
                    "sub3": "RemoveSuits",
                },
            )
            yield encode_source('#include "k_inc_man_area0"\n\n' + body.rstrip() + "\n")
        return
    if profile == "credits":
        old = "StartCreditSequence(FALSE);"
        if b"\x05\x00\x02\x06\x02" in reference and s.count(old) == 1:
            body = s[s.index("void main()") :] if "void main()" in s else s
            yield encode_source(body.replace(old, 'StartCreditSequence(FALSE, "");'))
        return
    if (
        profile == "stock"
        and path.name.lower() == "k_inc_handfight.nss"
        and sha256(reference).hexdigest() == HANDMAIDEN_FIGHT_NCS
    ):
        party_include = handmaiden_party_include(
            path.read_bytes().decode("latin1"), path, folder
        )
        if party_include:
            yield party_include.encode("latin1")
            return
    # This header pulls in the generic globals in the verified order.
    if '#include "k_inc_unk_elder"' in s and (folder / "k_inc_unk_elder.nss").is_file():
        return
    # The reconstructed include owns the generic helpers in these callers.
    # Adding a shipped generic include would define the same functions twice.
    if (
        '#include "k_inc_tat_dialog"' in s
        and (folder / "k_inc_tat_dialog.nss").is_file()
    ):
        return
    for candidate in restore_earlier_module_calls(s, folder, reference, profile):
        yield encode_source(candidate)
    for candidate in restore_small_scene_calls(s, folder, reference, profile):
        yield encode_source(candidate)
    for candidate in restore_early_triggers(s, folder, reference, profile):
        yield encode_source(candidate)
    for candidate in restore_ebo_history(s, folder, reference, profile):
        yield encode_source(candidate)
    separated_dialog = tat_dialog_include(s, folder)
    if separated_dialog:
        yield encode_source(separated_dialog)
    for candidate in dialog_scope(s, reference):
        separated_dialog = tat_dialog_include(candidate, folder)
        if separated_dialog:
            yield encode_source(separated_dialog)
        yield encode_source(candidate)
    if profile == "stock":
        if (
            path.name.lower() == "k_sp1_generic.nss"
            and '#include "k_inc_force"' in s
            and "Sp_RunForcePowers();" in s
            and (folder / "k_inc_force_early.nss").is_file()
        ):
            yield encode_source(
                s.replace('#include "k_inc_force"', '#include "k_inc_force_early"')
            )
        for candidate in restore_qa_cases(s, reference):
            yield encode_source(candidate)
        for candidate in restore_kashyyyk_and_shaardan(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_ambient_spawn(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_lehon_combat(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_tatooine_combat(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_dantooine_training(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_utility_triggers(s, reference):
            yield encode_source(candidate)
        for candidate in restore_galaxy_transit(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_early_spawn_utility(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_computer_history(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_forge_helpers(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_scene_lookups(s, reference):
            yield encode_source(candidate)
        for candidate in restore_transit_scene(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_wookie_animation(s, reference):
            yield encode_source(candidate)
        for candidate in restore_dantooine_random(s, reference):
            yield encode_source(candidate)
        for candidate in restore_duel_gender_check(s, reference):
            yield encode_source(candidate)
        for candidate in restore_starmap_helper(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_zone_sources(s, folder, reference):
            yield encode_source(candidate)
        for candidate in restore_scene_cues(s, reference):
            yield encode_source(candidate)
        for candidate in restore_area_order(s, reference):
            yield encode_source(candidate)
        for candidate in grenade_check(s, reference):
            yield encode_source(candidate)
        flag = "GetLocalBoolean(OBJECT_SELF, 10)"
        if (
            '"ebo_galcam"' in s
            and flag in s
            and "k_inc_utility" not in s
            and utility_prefix(reference)
        ):
            yield encode_source(
                '#include "k_inc_utility"\n\n'
                + s.replace(flag, "GetLocalBoolean(OBJECT_SELF, SW_PLOT_HAS_TALKED_TO)")
            )
        executable = include_resource_source(path, s, folder, reference)
        if executable:
            yield encode_source(executable)
        for scene in location_scene(s, reference):
            yield encode_source(scene)
        if (folder / "k_inc_tres_702.nss").is_file():
            academy = academy_treasure(s, folder, reference)
            if academy and academy[0] == (folder / "k_inc_tres_702.nss").read_bytes():
                yield encode_source(academy[1])
    if profile == "endgame":
        for scene in early_box_scene(s, reference):
            yield encode_source(scene)
        return
    if profile == "action-bark":
        if b"\x05\x00\x02\xbc\x02" in reference and re.fullmatch(
            r"\s*void main\(\)\s*\{\s*ActionBarkString\((\d+)\);\s*\}\s*", mask(s)
        ):
            body = s[mask(s).index("void main()") :]
            yield encode_source(
                body.replace("ActionBarkString(", "ActionBarkString(OBJECT_INVALID, ")
            )
        return
    if profile == "nw-dialog":
        if re.fullmatch(
            r"\s*void main\(\)\s*\{\s*StartConversation\(\);\s*\}\s*", mask(s)
        ):
            yield path.read_bytes()
        return
    if profile == "nw-spells":
        section = spells_section(s)
        include = folder / "nw_i0_spells.nss"
        if (
            section
            and include.is_file()
            and section[0] == encode_source(include.read_text("latin1"))
        ):
            yield encode_source(section[1])
        return
    if profile == "party-object":
        # Only verify intact source. Never substitute the names of the
        # unrelated retail actions at these positions.
        if re.fullmatch(
            r'\s*#include\s+"k_inc_debug"\s+void\s+main\(\)\s*\{\s*'
            r'(?:Add|Remove)PartyMember\(GetObjectByTag\("[^"\n]+"\)\);\s*\}\s*',
            LEX.sub(lambda m: "" if m[0].startswith("/") else m[0], s),
        ):
            yield path.read_bytes()
        return
    if (folder / "k_inc_tar_cre.nss").is_file():
        creature = taris_creature(s)
        if creature and creature[0] == encode_source(
            (folder / "k_inc_tar_cre.nss").read_text("latin1")
        ):
            yield encode_source(creature[1])
    # A two-argument utility call cannot set a flag on the assigned creature.
    # The generic AI setter reads the flag global, not an integer literal.
    bad = "AssignCommand(oCalo, UT_SetPlotBooleanFlag(62, TRUE));"
    if mask(s).count(bad) == 1 and '#include "k_inc_generic"' in s:
        at = mask(s).index(bad)
        tail = s[at + len(bad) :]
        tail = re.sub(
            r"^ // 62 = SW_FLAG_AI_OFF\. Function assigned incorrectly,[^\n]*", "", tail
        )
        yield encode_source(
            s[:at]
            + "AssignCommand(oCalo, GN_SetSpawnInCondition(SW_FLAG_AI_OFF, TRUE));"
            + tail
        )
    if profile == "stock" and (folder / "k_inc_util_old.nss").is_file():
        for candidate in early_utility_scene(s, reference):
            yield encode_source(candidate)
    for candidate in repeated_tag_lookups(s, reference):
        yield encode_source(candidate)
    for candidate in missing_user_event(s, reference):
        yield encode_source(candidate)
    for candidate in tomb_scenes(s, folder, reference):
        yield encode_source(candidate)
    for candidate in valley_scenes(s):
        yield encode_source(candidate)
    for candidate in academy_events(s, reference):
        yield encode_source(candidate)
    for candidate in academy_scenes(s, folder, reference):
        yield encode_source(candidate)
    for candidate in obelisk_setup(s, reference):
        yield encode_source(candidate)
    for candidate in ajunta_pall(s, folder, reference):
        yield encode_source(candidate)
    for candidate in party_literals(s, reference):
        yield encode_source(candidate)
    for candidate in trask_sources(s, folder):
        yield encode_source(candidate)
    upgrades = droid_upgrades(s)
    if upgrades:
        yield encode_source(upgrades)
    for revision in scene_revisions(s, reference):
        yield encode_source(revision)
    dojo = dojo_caller(s, folder)
    if dojo:
        yield encode_source(dojo)
    if "#include" in s and not re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s)):
        renamed = caller_locals(s)
        if renamed != s:
            yield encode_source(renamed)
    if (
        profile == "stock"
        and path.stem.startswith("k_pdan_")
        and re.search(r"_danm[0-9]+[a-z]*$", path.parent.name.lower())
        and (folder / "k_inc_dan.nss").is_file()
        and not re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s))
    ):
        # The shipped Dantooine globals survive even in engine-only callers.
        candidate = None
        if "#include" not in mask(s):
            candidate = '#include "k_inc_dan"\n\n' + s
        elif s.count("#include") == 1 and b"dan13_WP_council" in reference:
            candidate = re.sub(
                r'(?m)^#include "k_inc_(?:generic|utility)"',
                '#include "k_inc_dan"',
                s,
            )
        if candidate and candidate != s:
            yield encode_source(candidate)
            party_choice = 'ShowPartySelectionGUI("", NPC_BASTILA, -1)'
            if b"DAN_STARMAP_DONE" in reference and party_choice in candidate:
                yield encode_source(
                    candidate.replace(
                        party_choice,
                        'ShowPartySelectionGUI("", NPC_BASTILA, NPC_PLAYER)',
                    )
                )
    if path.parent.name.lower().endswith("tat_m20aa"):
        for candidate in tusken_container(s, folder):
            yield encode_source(candidate)
    for candidate in early_waypoints(s, folder):
        yield encode_source(candidate)
    if "intGLOB_" not in s or profile == "conversation-5":
        for candidate in conversation_revisions(s, folder, reference, profile):
            yield encode_source(candidate)
    for candidate in early_plot_sources(s, folder, reference, profile):
        yield encode_source(candidate)
    for candidate in utility_layouts(s, reference):
        yield encode_source(candidate)
    if (
        profile == "pazaak"
        and s.startswith("// Byte code does not match\n")
        and b"\x05\x00\x01\x6c\x04" in reference
        and "PlayPazaak(" in mask(s)
    ):
        yield encode_source(
            s.split("\n", 1)[1]
            .lstrip()
            .replace(
                'SetGlobalBoolean("G_Paz_JustPlayed", 1)',
                'SetGlobalBoolean("G_Paz_JustPlayed", TRUE)',
            )
            .replace(
                'PlayPazaak(1, "k_ptar_pazvulken", 5, 0);',
                'PlayPazaak(1, "k_ptar_pazvulken", 5, FALSE);',
            )
        )
    if (
        profile == "stock"
        and path.stem.startswith("k_ptat_")
        and re.search(r"_tat_m[0-9]+[a-z]+$", path.parent.name.lower())
        and (folder / "k_inc_tat.nss").is_file()
        and not re.search(r"(?m)^\s*#include\b", mask(s))
        and re.fullmatch(r"\s*void main\(\)\s*\{[^{}]*\}\s*", mask(s))
    ):
        # Tatooine module callers commonly import this header even when
        # their main body only uses engine functions. Its globals survive.
        body = re.sub(r"(?m)^ +(?=void main\(\)|\}\s*$)", "", s)
        yield encode_source('#include "k_inc_tat"\n\n' + body)
    if (
        not re.search(r"\b(?:sub\d+|\w+GLOB_\d+)\b", mask(s))
        and set(re.findall(r'(?m)^\s*#include\s+"([^"]+)"', s)) <= {"k_inc_debug"}
        and utility_prefix(reference)
    ):
        yield encode_source('#include "k_inc_utility"\n\n' + s)
    if (folder / "k_inc_tres_old.nss").is_file():
        caller = treasure_caller(s) or tsl_treasure_caller(s)
        if caller:
            yield encode_source(caller)
    dune_sea = dune_sea_scene(s, path, folder)
    if dune_sea:
        yield encode_source(dune_sea)
    upper_city = taris_upper_city_scene(s, path, folder)
    if upper_city:
        yield encode_source(upper_city)
    for variant in taris_bounty_hunter_combat(s, path, folder):
        yield encode_source(variant)
    estate = taris_estate_scene(s, path, folder) or taris_estate_effect_caller(s, path, folder)
    if estate:
        yield encode_source(estate)
    for variant in taris_estate_combat(s, path, folder):
        yield encode_source(variant)
    for variant in early_combat(s, folder, reference):
        yield encode_source(variant)
    for scoped in scene_scopes(s):
        if '"WP_sion_left"' in scoped:
            scoped = replace(
                scoped,
                {
                    "struct4": "vSionFacing",
                    "struct8": "vKreiaFacing",
                    "struct10": "vSionRight",
                    "struct12": "vDoor",
                    "effect1": "eSlow",
                },
            )
        yield encode_source(scoped)
    for precise in delay_precision(s, reference):
        yield encode_source(precise)
        for ordered in ordered_globals(precise, reference, folder):
            yield encode_source(caller_locals(ordered))
    if profile == "conversation":
        for candidate in restore_elder_conversation(s, folder, reference):
            yield encode_source(candidate)
        for logic in encounter_conditions(s, reference):
            yield encode_source(logic)
    for logic in short_circuit_variants(s):
        yield encode_source(logic)
    for scene_order in order_scene_actions(s, reference):
        yield encode_source(scene_order)
    for variant in switch_variants(s, reference):
        yield encode_source(variant)
    for variant in pillar_variants(s, folder, reference):
        yield encode_source(variant)
    for variant in hrakert_station(s, folder, reference):
        yield encode_source(variant)
    for variant in module_variants(s, folder, reference):
        yield encode_source(variant)
    swoop = swoop_damage(s) or swoop_vectors(s)
    if swoop:
        yield encode_source(swoop)
    nar_scene = nar_party_cleanup(s, path, folder)
    if nar_scene:
        yield encode_source(nar_scene)
    scene = scene_helpers(s, folder)
    if scene and scene.strip() != s.strip():
        yield encode_source(scene)
    for historical in historical_sources(s, folder, reference, profile):
        yield re.sub(r"(?m)^ +(?=\t)", "", historical).replace("\n", "\r\n").encode(
            "latin1"
        )
    repaired = scope_case_vectors(s) or repair_treasure(s)
    if (
        profile == "bark"
        and s.startswith("// Byte code does not match")
        and "BarkString(" in s
    ):
        repaired = s.split("\n", 1)[1].lstrip("\n")
    for ordered in ordered_globals(s, reference, folder):
        ordered = rename_locals(ordered)
        yield encode_source(ordered)
    for positioned in generic_positions(s):
        yield positioned.replace("\n", "\r\n").encode("latin1")
    sword = ajunta_pall_sword(s, path, folder)
    if sword:
        yield encode_source(sword)
    tomb_actor = ajunta_pall_actors(s, path, folder)
    if tomb_actor:
        yield encode_source(tomb_actor)
    scene = (
        recover_tsl_scene_helpers(s, path, folder)
        or restore_palace_execution(s, path, folder)
        or restore_manaan_worker_route(s, path, folder)
        or restore_manaan_calo_encounter(s, path, folder)
        or restore_manaan_encounters(s, path, folder)
        or restore_k1_dantooine_revision(s, path, folder)
        or restore_dantooine_scene(s, path, folder)
    )
    if scene:
        yield encode_source(scene)
    fuel_depot = (
        peragus_fuel_depot_scene(s, path, folder, reference)
        or tsl_healer_spawn(s, path, folder)
        or peragus_hk50_events(s, path, folder)
    )
    if fuel_depot:
        yield encode_source(fuel_depot)
    for waypoint_spawn in tsl_generic_waypoint_spawn(s, folder):
        yield encode_source(waypoint_spawn)
    mine = tsl_mine_damage(s, path, folder)
    if mine:
        yield encode_source(mine)
    academy = telos_academy_scene(s, path, folder) or telos_dojo_events(s, path, folder)
    if academy:
        yield encode_source(academy)
    party = dxun_clear_player_party(s, path, folder)
    if party:
        yield encode_source(party)
    switch = telos_b4d4(s, path, folder) or telos_west_b4d4(s, path, folder)
    if switch:
        yield encode_source(switch)
    taris = (
        taris_cantina_scene(s, path, folder)
        or taris_gang_scene(s, path, folder)
        or taris_party_movement(s, path, folder)
    )
    if taris:
        yield encode_source(taris)
    valley = korriban_valley_scene(s, path, folder)
    if valley:
        yield encode_source(valley)
    endar = endar_scene(s, path, folder) or endar_door_feedback(s, path, folder)
    if endar:
        yield encode_source(endar)
    entrance = academy_entrance(s, path, folder) or academy_entrance_combat(s, path, folder)
    if entrance:
        yield encode_source(entrance)
    tomb = tomb_helpers(s, folder)
    if tomb:
        yield encode_source(tomb)
    library = Library(folder)
    for merchant_source in tsl_merchant_treasure(s, path, library):
        yield encode_source(merchant_source)
    party_scene = star_forge_party_scene(s, path, library)
    if party_scene:
        yield encode_source(party_scene)
    dance = taris_dance_caller(s, path, library)
    if dance:
        yield encode_source(dance)
    mixed = mixed_combat(s, library)
    if mixed:
        yield encode_source(mixed)
    local_star_forge = star_forge_local_scene(s, path, library)
    if local_star_forge:
        yield encode_source(local_star_forge)
    for encounter in star_forge_encounter(s, path, library):
        yield encode_source(encounter)
    for combat_caller in early_generic_combat(s, library):
        yield encode_source(caller_locals(rename_locals(combat_caller)))
    for variant in combat_variants(s, library):
        for scoped in scene_scopes(variant):
            yield encode_source(scoped)
        yield encode_source(variant)
    droid_panel = restore_early_droid_panel(s, path, folder)
    if droid_panel:
        yield encode_source(droid_panel)
    panel = restore_k1_panel_calls(s, folder)
    if panel:
        yield encode_source(panel)
    stock_utility = restore_shipped_utility_calls(s, path, folder)
    if stock_utility:
        yield encode_source(stock_utility)
    out = library.candidate(repaired or s, path)
    if (
        not out
        and not re.search(r"\bsub\d+\b", s)
        and len(list(HEADER.finditer(mask(s)))) == 1
    ):
        out = rename_locals(repaired or s)
    if out:
        # Keep indentation on nested braces in surviving space-indented code.
        if out != s and "intGLOB_" in s:
            out = re.sub(r"(?m)^ +(?=}$)", "", out)
        for candidate in historical_helpers(s, out, folder):
            yield encode_source(candidate)
        out = re.sub(r"(?m)^ +(?=\t)", "", out)
        for scoped in scene_scopes(out):
            yield encode_source(scoped)
        for candidate in animal_events(out, reference):
            yield encode_source(candidate)
        if (
            '"ptar_sithpapers"' in out
            and "\t(!int2);\n" in out
            and "int2 || (!UT_GetTalkedToBooleanFlag" in out
        ):
            fixed = out.replace("\t(!int2);\n", "").replace("int2 ||", "(!int2) ||")
            yield encode_source(
                replace(fixed, {"int1": "bResult", "int2": "bHasPapersOrArmor"})
            )
    if out and len(list(HEADER.finditer(mask(out)))) == 1:
        out = rename_locals(out)
    if out and out != s:
        out = caller_locals(out)
        yield encode_source(out)
        if (folder / "k_inc_tres_old.nss").is_file():
            historical = tsl_treasure_caller(out)
            if historical:
                yield encode_source(historical)
    utility = restore_flattened_utility(s, folder, reference)
    if utility:
        panel = restore_k1_panel_calls(utility, folder)
        if panel:
            yield encode_source(panel)
        stock_utility = restore_shipped_utility_calls(utility, path, folder)
        if stock_utility:
            yield encode_source(stock_utility)
        yield encode_source(utility)
    if repaired and repaired != out:
        if len(list(HEADER.finditer(mask(repaired)))) == 1:
            repaired = rename_locals(repaired)
        yield encode_source(repaired)


if __name__ == "__main__":
    import sys

    if len(sys.argv) == 7 and sys.argv[5] == "counterpart":
        sys.stdout.buffer.write(
            b"\0".join(counterpart_source(Path(sys.argv[1]), Path(sys.argv[6])))
        )
        sys.exit(0)
    if len(sys.argv) > 5:
        path, folder = Path(sys.argv[1]), Path(sys.argv[2])
        s = path.read_text("latin1")
        if sys.argv[5] == "spells":
            header, caller = spells_section(s) or (None, None)
        elif sys.argv[5] == "creature":
            header, caller = taris_creature(s) or (None, None)
        elif sys.argv[5] == "academy":
            header, caller = academy_treasure(
                s, folder, Path(sys.argv[3]).read_bytes()
            ) or (None, None)
        elif sys.argv[5] == "treasure2":
            caller = tsl_treasure_caller(s)
            if not caller and "intGLOB_" in s:
                out = Library(folder).candidate(s, path)
                caller = tsl_treasure_caller(out) if out else None
            header = tsl_treasure_header(folder)
        else:
            caller = treasure_caller(s)
            header = treasure_header(folder, Path(sys.argv[3]).read_bytes())
        if caller and header and "\0" not in caller:
            sys.stdout.buffer.write(header + b"\0" + encode_source(caller))
        sys.exit(0)

    sys.stdout.buffer.write(
        b"\0".join(
            proposals(
                Path(sys.argv[1]),
                Path(sys.argv[2]),
                Path(sys.argv[3]).read_bytes(),
                sys.argv[4],
            )
        )
    )
