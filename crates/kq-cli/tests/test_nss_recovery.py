"""Synthetic cases. Run with python3 -B crates/kq-cli/tests/test_nss_recovery.py."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src" / "cmd"))
from recover_nss import (
    counterpart_source,
    scene_scopes,
    swoop_vectors,
    repair_treasure,
    repeated_tag_lookups,
    party_literals,
    trask_sources,
    spells_section,
    taris_creature,
    treasure_header,
    tsl_treasure_header,
    treasure_caller,
    pillar_variants,
    order_scene_actions,
    short_circuit_variants,
    encounter_conditions,
    academy_scenes,
    place_before,
    missing_user_event,
    delay_precision,
    early_plot_sources,
    conversation_revisions,
    module_variants,
    early_waypoints,
    animal_events,
    historical_helpers,
    switch_variants,
    early_utility_scene,
    academy_treasure,
    location_scene,
    utility_initializers,
    scope_case_vectors,
    replace,
    generic_positions,
    area_plot_name,
    tomb_helpers,
    implicit_defaults,
    historical_sources,
    ordered_globals,
    mixed_combat,
    match_call_graph,
    Library,
)


class RecoveryTests(unittest.TestCase):
    def test_switch_in_helper_does_not_supply_main_break(self):
        code = "void main() {\n\tswitch (1) {\n\tcase 0:\n\t\tbreak;\n\t}\n}\n"
        loader = b"NCS V1.0B" + bytes(4) + bytes.fromhex("1e0000000008 2000")
        cleanup = bytes.fromhex("1b00fffffffc 2000")
        helper = bytes.fromhex("1d0000000006") + cleanup
        [candidate] = switch_variants(code, loader + cleanup + helper)
        self.assertNotIn("break;", candidate)

    def test_switch_break_across_case_and_frame_cleanup(self):
        code = "void main() {\n\tswitch (1) {\n\tcase 0:\n\t\tbreak;\n\t}\n}\n"
        tail = bytes.fromhex("1d000000000c 1b00ffffffec 1b00fffffffc 1b00ffffffec 2000")
        self.assertFalse(list(switch_variants(code, tail)))
        self.assertTrue(list(switch_variants(code, tail[6:])))

    def test_academy_scene_requires_complete_switch(self):
        source = 'GetObjectByTag("sp_pc_end1");'
        ref = bytes(21) + b"a_sithass_die"
        self.assertFalse(list(location_scene(source, ref)))
        self.assertFalse(
            list(location_scene(source, ref + bytes.fromhex("0301fffffffc0004")))
        )

    def test_academy_treasure_rejects_single_table(self):
        source = 'GetObjectByTag("cage_jedi"); sub1(13, 140);'
        ref = bytes(21) + utility_initializers() + bytes(1400) + b"d_tool_"
        self.assertIsNone(academy_treasure(source, Path("."), ref))

    def test_early_utility_table(self):
        ref = bytes(21) + utility_initializers()[:462] + bytes.fromhex("2a00")
        table = "".join(
            f"int intGLOB_{i} = {v};" for i, v in enumerate([*range(20), 1100], 1)
        )
        main = 'void main() { PrintString("sub1"); }'
        result = list(early_utility_scene(table + main, ref))
        self.assertEqual(result, ['#include "k_inc_util_old"\n\n' + main])
        self.assertFalse(list(early_utility_scene(result[0], ref)))
        self.assertFalse(list(early_utility_scene(table + main, ref[:-1])))
        self.assertFalse(
            list(early_utility_scene(table + "void sub1() {}" + main, ref))
        )

    def test_repeated_lookups_require_matching_call_counts(self):
        source = 'void main() {\n object oGate = GetObjectByTag("gate", 0);\n Use(oGate); Use(oGate); // oGate\n}'
        call = (
            bytes.fromhex("04030000000004050004")
            + b"gate"
            + bytes.fromhex("050000c802")
        )
        self.assertFalse(list(repeated_tag_lookups(source, call)))
        (out,) = repeated_tag_lookups(source, call * 2)
        self.assertEqual(out.count('Use(GetObjectByTag("gate", 0))'), 2)
        self.assertIn("// oGate", out)
        self.assertFalse(list(repeated_tag_lookups(out, call * 2)))

    def test_party_leader_constant_is_already_correct(self):
        source = "SetPartyLeader(NPC_PLAYER);"
        ref = bytes.fromhex("0403ffffffff 0500000d01")
        self.assertFalse(list(party_literals(source, ref)))

    def test_party_literals_preserve_strings_and_comments(self):
        source = 'SetPartyLeader(NPC_PLAYER); // NPC_PLAYER\nPrintString("NPC_PLAYER");'
        self.assertEqual(
            list(party_literals(source, b"")), [source.replace("NPC_PLAYER", "-1", 1)]
        )
        script = 'ExecuteScript("scene", OBJECT_SELF, -1);'
        self.assertEqual(
            list(party_literals(script, b"")), ['ExecuteScript("scene", OBJECT_SELF);']
        )

    def test_terminal_switch_jump_follows_selector_cleanup(self):
        source = "void main() {\n switch (n) {\n case 10:\n  DoIt();\n  break;\n }\n}"
        jump = bytes.fromhex("1d0000000006 1b00fffffffc 2000")
        self.assertFalse(list(switch_variants(source, jump)))
        self.assertEqual(
            list(switch_variants(source, jump[6:])), [source.replace("  break;\n", "")]
        )

    def test_trask_state_uses_only_unique_uncommented_globals(self):
        from tempfile import TemporaryDirectory

        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            table = folder / "k_inc_end.nss"
            text = "int TRASK_TARGET_DONE = 2;\n// int TRASK_OTHER = 2;\n"
            table.write_text(text)
            source = '#include "k_inc_end"\nvoid main() { if (GetTraskState() < 2) SetTraskState(2); } // SetTraskState(2)'
            (candidate,) = trask_sources(source, folder)
            self.assertEqual(candidate.count("TRASK_TARGET_DONE"), 2)
            self.assertTrue(candidate.endswith("// SetTraskState(2)"))
            self.assertEqual(list(trask_sources(candidate, folder)), [])
            table.write_text(text + "int TRASK_MORE = 2;\n")
            self.assertEqual(list(trask_sources(source, folder)), [])

    def test_spells_banner_separates_only_the_marked_section(self):
        source = """// introductory note
//::////////
//:: NW_I0_SPELLS
int MyResistSpell(object oCaster, object oTarget);
void main()
{
    ApplyEffectToObject(DURATION_TYPE_TEMPORARY,eLightning,oTarget,2.0);
}
"""
        header, caller = spells_section(source)
        self.assertIn(b"NW_I0_SPELLS", header)
        self.assertNotIn(b"introductory note", header)
        self.assertIn('#include "nw_i0_spells"', caller)
        self.assertIn("eLightning,oTarget,3.0", caller)
        self.assertIsNone(spells_section(caller))
        self.assertIsNone(spells_section(source.replace("NW_I0_SPELLS", "OTHER")))
        self.assertIsNone(spells_section(source.replace("2.0", "3.0")))

    def test_taris_dispatch_preserves_module_tags_and_role_order(self):
        source = "".join(f"int intGLOB_{i+1} = {i};\n" for i in range(4))
        source += """
void sub5() {}
void sub4() { GetObjectByTag("tar04_alphaghoul"); }
void sub3() {}
void sub2() { GetObjectByTag("tar04_vulkarenf"); }
void sub1(int intParam1) {
    switch (intParam1) {
        case 0: sub2(); break;
        case 1: sub3(); break;
        case 2: sub4(); break;
        case 3: sub5(); break;
    }
    ActionDoCommand(sub1(intParam1));
}
void main() { sub1(intGLOB_3); }
"""
        header, caller = taris_creature(source)
        self.assertIn(b'GetObjectByTag("tar04_vulkarenf")', header)
        self.assertIn(b"case 1: TAR_RaiderLeaderActions();", header)
        self.assertIn("TAR_CreatureActions(TAR_RAKGHOUL)", caller)
        self.assertIsNone(taris_creature(caller))
        self.assertIsNone(
            taris_creature(source.replace("case 3: sub5", "case 3: sub2"))
        )
        self.assertIsNone(
            taris_creature(source.replace("intGLOB_3 = 2", "intGLOB_3 = 1"))
        )

    def test_same_name_counterpart_is_idempotent(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "scene.nss"
            source.write_text("void main() {}")
            other = Path(tmp) / "SCENE.NSS"
            other.write_text("void main() { return; }")
            (candidate,) = counterpart_source(source, other)
            source.write_bytes(candidate)
            self.assertEqual(list(counterpart_source(source, other)), [])
            with self.assertRaises(ValueError):
                list(counterpart_source(source, Path(tmp) / "other.nss"))
            other.write_bytes(b"bad\0input")
            with self.assertRaises(ValueError):
                list(counterpart_source(source, other))

    def test_scoped_trap_prefers_separated_globals(self):
        s = (
            '\t\tobject oG_T_TRAP006 = GetObjectByTag("G_T_TRAP006", int3);\n'
            "\t\tSetTrapDetectedBy(oG_T_TRAP006, GetPartyLeader());\n"
            "\t\treturn;\n\t\t(int3++);\n"
        )
        self.assertEqual(list(scene_scopes("int intGLOB_1;\n" + s)), [])
        (candidate,) = scene_scopes(s)
        self.assertIn("\t\t}\n\t\t(nIndex++);", candidate)
        self.assertEqual(list(scene_scopes(candidate)), [])

    def test_pillar_globals_and_accessor_identity(self):
        import tempfile
        import struct

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            coords = "".join(f"float fPillar{i} = {i}.0;\n" for i in range(10))
            (folder / "k_inc_kor39.nss").write_text(
                coords + 'int GetLeftPillar() { return GetGlobalNumber("L"); }'
            )
            init = b"".join(
                b"\x02\x04\x04\x04"
                + struct.pack(">f", i)
                + bytes.fromhex("01 01 ff ff ff f8 00 04 1b 00 ff ff ff fc")
                for i in range(10)
            )
            ref = bytes(21) + utility_initializers() + init
            source = (
                'int Left() { return GetGlobalNumber("L"); }\nvoid main() { Left(); }'
            )
            fixed = next(pillar_variants(source, folder, ref))
            self.assertIn("GetLeftPillar();", fixed)
            self.assertNotIn("int Left()", fixed)
            self.assertFalse(list(pillar_variants(fixed, folder, ref)))
            self.assertFalse(list(pillar_variants(source, folder, ref[:-1])))
            self.assertIn(
                "int Left()",
                next(pillar_variants(source.replace('"L"', '"R"'), folder, ref)),
            )

            (folder / "k_inc_generic.nss").touch()
            flat = 'float floatGLOB_1 = 0.0;\nint sub7() { return GetGlobalNumber("KOR39_SITH_HOSTILE"); }\nvoid main() { int nState = sub7(); }'
            result = next(pillar_variants(flat, folder, bytes(32) + ref))
            self.assertTrue(
                result.startswith('#include "k_inc_generic"\n#include "k_inc_kor39"')
            )
            self.assertIn("int nState = GetSithHostile();", result)
            self.assertFalse(list(pillar_variants(flat, folder, bytes(625) + init)))

    def test_treasure_item_order_and_bounds(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "k_inc_treasure.nss").write_text(
                '// removed parts and spikes from tables\n/*sTemplate = "g_i_parts01"; if(SWTR_InRange(iRoll, 1,2)) return;*/'
            )
            record = (
                bytes.fromhex("04 05 00 0b")
                + b"g_i_parts01"
                + bytes.fromhex(
                    "01 01 ff ff ff e8 00 04 1b 00 ff ff ff fc 02 03 04 03 00 00 00 63 04 03 00 00 00 07"
                )
            )
            self.assertIn(b"iRoll, 7,99", treasure_header(folder, record))
            self.assertIsNone(treasure_header(folder, record[:-1] + b"\x64"))
            self.assertIsNone(treasure_header(folder, record.replace(b"01", b"02")))
            caller = treasure_caller(
                '#include "k_inc_treasure"\nvoid main() { SWTR_PopulateTreasure(OBJECT_SELF, 1); }'
            )
            self.assertIn('"k_inc_tres_old"', caller)
            self.assertIsNone(treasure_caller(caller))

    def test_scene_order_ignores_deferred_calls_and_string_payloads(self):
        loader = b"NCS V1.0B" + bytes(4) + bytes.fromhex("1e00000000082000")
        move = bytes.fromhex("0500001603")
        stored = (
            bytes.fromhex("2c10")
            + bytes(8)
            + bytes.fromhex("1d000000000d")
            + move
            + b"\x20\x00"
        )
        tag = b"\x04\x05\x00\x04Door" + bytes.fromhex("050000c802")
        pause = bytes.fromhex("050000cd00")
        ref = (
            loader
            + pause
            + tag
            + stored
            + bytes.fromhex("0500000702")
            + move
            + b"\x20\x00"
        )
        source = 'void main() {\n\tobject oDoor = GetObjectByTag("Door", 0);\n\tActionPauseConversation();\n\tActionMoveToObject(oDoor);\n\tDelayCommand(2.0, ActionMoveToObject(oDoor));\n}'
        [out] = order_scene_actions(source, ref)
        self.assertLess(out.index("ActionPause"), out.index("object oDoor"))
        self.assertLess(out.index("DelayCommand"), out.index("ActionMove"))
        self.assertFalse(list(order_scene_actions(out, ref)))
        self.assertFalse(list(order_scene_actions(source, ref[:-1])))
        self.assertFalse(
            list(
                order_scene_actions(
                    source, ref.replace(tag, b"\x04\x05\x00\x09Door" + tag[-5:])
                )
            )
        )

    def test_delay_precision_needs_adjacent_float_and_action(self):
        ref = bytes.fromhex("04 04 3f 66 66 67 05 00 00 07 02")
        source = "// DelayCommand(0.9, F());\nDelayCommand(0.9, F());"
        [out] = delay_precision(source, ref)
        self.assertEqual(
            out, "// DelayCommand(0.9, F());\nDelayCommand(0.90000004, F());"
        )
        self.assertFalse(list(delay_precision(out, ref)))
        self.assertFalse(list(delay_precision(source, ref[:-1])))
        self.assertFalse(list(delay_precision(source.replace("0.9", "0.8"), ref)))

    def test_event_before_custom_handler(self):
        s = "int nUser = GetUserDefinedEventNumber();\nif (a) {} else if (nUser == 1010) // SPELL\n{} else if (nUser == 44) {} else if (nUser == HOSTILE_RETREAT) {}"
        ref = bytes.fromhex("0403000003f3 0b20 1f000000000c 1d00")
        [out] = missing_user_event(s, ref)
        self.assertLess(out.index("1011"), out.index("44"))
        self.assertFalse(list(missing_user_event(out, ref)))
        self.assertFalse(list(missing_user_event(s, ref[:-1])))

    def test_move_to_unique_use_site(self):
        src = "object oNPC = Find();\nif (ready) {\n\tUse(oNPC);\n}\n"
        moves = [("object oNPC =", "Use(")]
        out = place_before(src, moves)
        self.assertIn("\tobject oNPC = Find();\n\tUse(oNPC);", out)
        self.assertEqual(place_before(out, moves), out)
        self.assertIsNone(place_before(src + "Use(oNPC);", moves))
        self.assertIsNone(place_before("", moves))

    def test_academy_initializer_and_idempotence(self):
        import tempfile
        from pathlib import Path

        s = "void main() { SetState(TRUE); }"
        ref = bytes(3027) + b"k35_itm_sithrwrd"
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            self.assertFalse(list(academy_scenes(s, folder, ref)))
            (folder / "k_inc_kor35.nss").touch()
            [out] = academy_scenes(s, folder, ref)
            self.assertIn("SetEncounterState(TRUE)", out)
            self.assertFalse(list(academy_scenes(out, folder, ref)))
            self.assertFalse(list(academy_scenes(s, folder, ref[:-1])))

    def test_multiline_encounter(self):
        raw = "// Byte code does not match\nif (a && IsNPCPartyMember(b) == TRUE\n || IsNPCPartyMember(c) == TRUE)"
        ref = bytes.fromhex("050000cc0b")
        [out] = encounter_conditions(raw, ref)
        self.assertIn("a && (IsNPCPartyMember(b)", out)
        self.assertFalse(list(encounter_conditions(out, ref)))
        self.assertFalse(list(encounter_conditions(raw, ref[:-1])))

    def test_short_circuit_grouping(self):
        for raw, expected in [
            ("if (a || b && c)", "if ((a || b) && c)"),
            ("int n = (a && b) || c;", "int n = a && (b || c);"),
            ("if (a && b || c || d)", "if (a && (b || c || d))"),
        ]:
            self.assertEqual(list(short_circuit_variants(raw)), [expected])
            self.assertFalse(list(short_circuit_variants(expected)))
        self.assertFalse(list(short_circuit_variants('if (F("a && b || c"))')))

    def test_switch_branch_before_local_cleanup(self):
        source = "// Partial binary match. Stack warning.\nswitch (n) {\n\tcase 1:\n\t\t{\n\t\t\tobject o;\n\t\t}\n\tbreak;\n}"
        [out] = switch_variants(source)
        self.assertIn("object o;\n\t\t\tbreak;\n\t\t}", out)
        self.assertIn("Stack warning.", out)
        self.assertFalse(list(switch_variants(out)))

    def test_waypoint_flag_is_read_from_the_caller(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for inc in ["k_inc_flag_early", "k_inc_tar_early"]:
                (root / (inc + ".nss")).touch()
            ref = (
                bytes(21)
                + utility_initializers()[:242]
                + bytes.fromhex("2a 00")
                + b"".join(f"ptar_testwp{i}".encode() for i in range(1, 7))
            )
            src = 'void sub3() { PrintString("ptar_testwp6"); }\nvoid main() { sub9(OBJECT_SELF, intGLOB_4, 1); sub3(); }'
            [out] = early_plot_sources(src, root, ref, "stock")
            self.assertIn("SW_PLOT_BOOLEAN_04", out)
            self.assertFalse(list(early_plot_sources(out, root, ref, "stock")))
            self.assertFalse(list(early_plot_sources(src, root, ref[:-1], "stock")))
            self.assertFalse(
                list(
                    early_plot_sources(
                        src.replace("intGLOB_4", "intGLOB_6"), root, ref, "stock"
                    )
                )
            )

    def test_landing_helper_in_stored_command(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "k_inc_land_old.nss").touch()
            main = '#include "k_inc_stunt"\nvoid main() { DelayCommand(2.0, ST_PlayGenericLanding()); }'
            self.assertEqual(
                list(historical_helpers('return "LIVE_1a";', main, folder)), []
            )
            (result,) = historical_helpers('return "05_8a";', main, folder)
            self.assertIn("DelayCommand(2.0, ST_PlayGenericLandingEarly());", result)

    def test_recover_stacked_cases_with_empty_final_label(self):
        import struct

        s = """void main() {
\tif ((nUser == 1001)) {
\t\tswitch (nRandom) {
\t\t\tcase 0:
\t\t\t\tUT_ReturnToBase("wp");
\t\t\t\tbreak;
\t\t\t\tbreak;
\t\t\t\treturn;
\t\t\t\tif ((nUser == 1002)) {
\t\t\t\t}
\t\t\tcase 1:
\t\t\tcase 2:
\t\t}
\t}
}"""
        ref = (
            b"".join(
                struct.pack(">HIHHI", 0x0403, i, 0x0B20, 0x2500, target - 14 * i - 8)
                for i, target in enumerate([42, 42, 44])
            )
            + b"\x20\x00\x1b\x00"
        )
        (result,) = animal_events(s, ref)
        self.assertIn("case 0:\n\t\t\tcase 1:", result)
        self.assertIn("case 2:\n\t\t}", result)
        self.assertEqual(list(animal_events(s, ref[:28])), [])
        self.assertEqual(list(animal_events(result, ref)), [])

    def test_waypoint_layout_requires_the_object_slot_and_matching_variant(self):
        import tempfile

        before = [
            3,
            4,
            5,
            6,
            *range(1, 30),
            59,
            0,
            1,
            2,
            *range(34, 40),
            41,
            42,
            46,
            47,
        ]
        after = [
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
        decls = [f"int intGLOB_{i} = {v};" for i, v in enumerate(before, 1)]
        decls += [f"int intGLOB_{i};" for i in range(48, 56)]
        decls.insert(50, "object objectGLOB_1;")
        decls += [f"int intGLOB_{i} = {v};" for i, v in enumerate(after, 56)]
        s = (
            "\n".join(decls)
            + '\nvoid sub5() { PrintString("Move to Post Marked as "); PrintString("GEN_I_WAS_ATTACKED"); }\nvoid main() { sub5(); }'
        )
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "k_inc_gen_leh.nss").touch()
            self.assertEqual(list(early_waypoints(s, folder)), [])
            (folder / "k_inc_walk_box.nss").touch()
            (result,) = early_waypoints(s, folder)
            self.assertIn('#include "k_inc_walk_box"', result)
            self.assertIn("GN_WalkWayPoints();", result)
            self.assertEqual(list(early_waypoints(result, folder)), [])
            self.assertEqual(
                list(
                    early_waypoints(
                        s.replace("object objectGLOB", "int intGLOB"), folder
                    )
                ),
                [],
            )

    def test_early_conversation_keeps_the_outer_scope(self):
        import tempfile

        source = """int intGLOB_11 = 10;
void sub4() { EffectResurrection(); }
void main() {
    if (!sub1(OBJECT_SELF)) {
        sub2(OBJECT_SELF, 1);
        sub3("npc", "");
    }
}
"""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "k_inc_conv_early.nss").touch()
            ref = bytes.fromhex("05 00 00 cc 05")
            [out] = conversation_revisions(source, root, ref, "conversation-5")
            self.assertEqual(out.count("{"), out.count("}"))
            self.assertIn('UT_NPC_InitConversation("npc", "")', out)
            self.assertFalse(
                list(conversation_revisions(out, root, ref, "conversation-5"))
            )
            self.assertFalse(list(conversation_revisions(source, root, ref, "stock")))

    def test_swoop_stack_order(self):
        source = (
            "// Byte code does not match\nint StartingConditional() {\n"
            'int nGlobal = GetGlobalNumber("MIN_RACE_GEAR");\n'
            "float float15 = SWMG_GetPlayerSpeed();\n"
            "// SWMG_SetPlayerTunnelPos([1.0,2.0,3.0]);\n"
            "SWMG_SetPlayerTunnelPos([50.0,3.0,20.0]);\nreturn 0;\n}"
        )
        result = swoop_vectors(source)
        self.assertIn("SWMG_SetPlayerTunnelPos([20.0, 3.0, 50.0])", result)
        self.assertIn("// SWMG_SetPlayerTunnelPos([1.0,2.0,3.0])", result)
        self.assertIn("float fSpeed =", result)
        self.assertIsNone(swoop_vectors(result))

    def test_treasure_assignment_precedes_comparison(self):
        source = (
            '// Byte code does not match\n\nif ((i = FindSubString(s, "[") >= 0)) {}'
        )
        fixed = repair_treasure(source)
        self.assertEqual(fixed, 'if (((i = FindSubString(s, "[")) >= 0)) {}')
        self.assertIsNone(repair_treasure(fixed))
        self.assertIsNone(repair_treasure(source.split("\n", 2)[-1]))

    def test_vector_lifetime_stops_before_break(self):
        source = """// Byte code does not match

void main() {
\tswitch (1) {
\t\tcase 4:
\t\t\tvector struct2 = GetPositionFromLocation(GetLocation(OBJECT_SELF));
\t\t\tSetFacingPoint(struct2);
\t\t\tbreak;
\t}
}
"""
        fixed = scope_case_vectors(source)
        self.assertIn("SetFacingPoint(vFacingPoint);\n\t\t\t}\n\t\t\tbreak;", fixed)
        self.assertIsNone(scope_case_vectors(fixed))
        self.assertIsNone(scope_case_vectors(source + source))

    def test_recursive_graph_rejects_inconsistent_bindings(self):
        original = {"sub1": "sub2(); sub2();", "sub2": "sub1();"}
        target = {"Round": "Heal(); Heal();", "Heal": "Round();"}
        self.assertEqual(
            match_call_graph(original, target, "sub1", "Round"),
            {"sub1": "Round", "sub2": "Heal"},
        )
        target["Round"] = "Heal(); Round();"
        self.assertIsNone(match_call_graph(original, target, "sub1", "Round"))
        self.assertIsNone(match_call_graph(target, original, "Round", "sub1"))

    def test_default_omission_only_touches_trailing_arguments(self):
        source = 'ExecuteScript("scene", GetObjectByTag("A", 0), -1); // RevealMap(v, -1)\nShowPartySelectionGUI("next", -1, -1); Other(x, -1);'
        fixed = implicit_defaults(source)
        self.assertEqual(
            fixed,
            'ExecuteScript("scene", GetObjectByTag("A", 0)); // RevealMap(v, -1)\nShowPartySelectionGUI("next"); Other(x, -1);',
        )
        self.assertEqual(implicit_defaults(fixed), fixed)

    def test_switch_returns_are_candidates_only_in_flagged_sources(self):
        source = "// Byte code does not match\n\nvoid main() {\n\tswitch (GetUserDefinedEventNumber()) {\n\t\tcase 1:\n\t\t\treturn;\n\t\tdefault:\n\t\t\treturn;\n\t}\n}"
        [fixed] = historical_sources(source, Path("."), b"", "stock")
        self.assertEqual(fixed.count("break;"), 2)
        self.assertEqual(list(historical_sources(fixed, Path("."), b"", "stock")), [])

    def test_area_and_creature_plot_slots_have_different_owners(self):
        path = Path("M17AE_Swoop_tat_m17ae/k_ptat_garmname.nss")
        self.assertEqual(
            area_plot_name(
                path, "sub2(OBJECT_SELF, intGLOB_1, value)", ("void", ("int",))
            ),
            "SetGarmNamedLocal",
        )
        self.assertEqual(
            area_plot_name(path, "sub2(GetArea(OBJECT_SELF), intGLOB_1)", ("int", ())),
            "GetCelisNicoInfoLocal",
        )
        self.assertIsNone(
            area_plot_name(
                Path("other/test.nss"), "sub2(OBJECT_SELF, intGLOB_1)", ("int", ())
            )
        )

    def test_tomb_journal_variant_is_not_silently_dropped(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "k_inc_kor_quest.nss").touch()
            source = """void sub2() { PrintString("k_inc_korriban: QuestFail() entered"); }
void sub1() { PrintString("k_inc_korriban: QuestSuccess() entered"); }
void main() { sub1(); sub2(); }"""
            fixed = tomb_helpers(source, root)
            self.assertIn("QuestSuccess(); QuestFail();", fixed)
            self.assertIsNone(tomb_helpers(fixed, root))
            journal = source.replace(
                "void sub1() {",
                'void sub1() { AddJournalQuestEntry("hidden_power", 40, 0);',
            )
            self.assertIsNone(tomb_helpers(journal, root))
            (root / "k_inc_kor_jrnl.nss").touch()
            self.assertIn('"k_inc_kor_jrnl"', tomb_helpers(journal, root))

    def test_tsl_saber_adjustment_keeps_crystal_branch(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            stock = folder / "k_inc_treas_k2.nss"
            s = (
                "string GetTreasureSpecific() {\n"
                + "".join(
                    f"case {i}:\n nItemLevel = (nItemLevel - 3)/3;\n // no number 6\n if(nItemLevel == 6) nItemLevel = 5;\n"
                    for i in (141, 142, 143)
                )
                + "case 245:\n if(nItemLevel == 6) nItemLevel = 5;\n}"
            )
            stock.write_text(s)
            header = tsl_treasure_header(folder)
            self.assertEqual(header.count(b"nItemLevel == 6"), 1)
            self.assertIn(b"case 245:\r\n if(nItemLevel == 6)", header)
            self.assertEqual(stock.read_text(), s)
            self.assertEqual(tsl_treasure_header(folder), header)
            stock.write_text(s.replace("case 143:", "case 144:"))
            self.assertIsNone(tsl_treasure_header(folder))
            stock.write_bytes(header)
            self.assertIsNone(tsl_treasure_header(folder))

    def test_area_notes_distinguish_the_same_slot(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "k_inc_tat.nss").write_text(
                "int GetFirstLocal() { // for area tat_m17aa.\n return Flag(OBJECT_SELF, SW_PLOT_BOOLEAN_01); }\n"
                "int GetSecondLocal() { // for area tat_m18aa.\n return Flag(OBJECT_SELF, SW_PLOT_BOOLEAN_01); }\n"
                "int GetAreaLocal() { // for area tat_m18aa.\n return Flag(GetArea(OBJECT_SELF), SW_PLOT_BOOLEAN_01); }\n"
            )
            lib = Library(folder)
            hits = [("k_inc_tat", key) for key in lib.raw["k_inc_tat"]]
            slot = {"intGLOB_1": "SW_PLOT_BOOLEAN_01"}
            path = folder / "M18AA_Desert_tat_m18aa" / "a.nss"
            self.assertEqual(
                lib.narrow(hits, "sub1(OBJECT_SELF, intGLOB_1)", slot, path, ""),
                [("k_inc_tat", "GetSecondLocal")],
            )
            self.assertEqual(
                lib.narrow(
                    hits, "sub1(GetArea(OBJECT_SELF), intGLOB_1)", slot, path, ""
                ),
                [("k_inc_tat", "GetAreaLocal")],
            )
            self.assertEqual(
                len(
                    lib.narrow(
                        hits, "sub1(OBJECT_SELF, intGLOB_1)", slot, folder / "x.nss", ""
                    )
                ),
                2,
            )

    def test_early_race_table_requires_all_four_constants(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "k_inc_man_old.nss").touch()
            s = '#include "k_inc_man"\nvoid main() {}'
            ref = b"".join(
                b"\x04\x03" + v.to_bytes(4, "big") for v in [2382, 2325, 2250, 2248]
            )
            self.assertEqual(list(module_variants(s, folder, ref[:-1])), [])
            self.assertEqual(
                list(module_variants(s, folder, ref)),
                [s.replace("k_inc_man", "k_inc_man_old")],
            )

    def test_generic_and_utility_order(self):
        for first in (0, 1):
            ref = (
                bytes(21)
                + bytes.fromhex("02 03 04 03 00 00 00")
                + bytes([first])
                + bytes(2992)
                + bytes.fromhex("2a 00")
            )
            [fixed] = ordered_globals("void main() {}", ref)
            kas = '#include "k_inc_kas"\nvoid main() {}'
            self.assertEqual(bool(list(ordered_globals(kas, ref))), bool(first))
            expected = "generic" if first else "utility"
            self.assertTrue(fixed.startswith('#include "k_inc_' + expected + '"'))
            self.assertEqual(list(ordered_globals(fixed, ref)), [])
            v1 = fixed.replace("k_inc_generic", "k_inc_generic_v1")
            self.assertEqual(list(ordered_globals(v1, ref)), [])
            self.assertEqual(list(ordered_globals("void main() {}", ref[:-1])), [])

    def test_generic_follows_initialized_object(self):
        source = 'object oBoss = GetObjectByTag("Boss", 0);\nvoid main() { GN_SetSpawnInCondition(1); }'
        [fixed] = generic_positions(source)
        self.assertIn(';\n\n#include "k_inc_generic"\nvoid main()', fixed)
        self.assertEqual(list(generic_positions(fixed)), [])
        self.assertEqual(
            list(generic_positions(source.replace("GN_SetSpawnInCondition", "Other"))),
            [],
        )

    def test_mixed_helpers_keep_local_wrapper(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "k_inc_fakecombat.nss").write_text(
                "void Fake(object o) { ActionAttack(o); }"
            )
            (root / "k_inc_utility.nss").write_text(
                "void Util(object o) { ClearAllActions(); }"
            )
            library = Library(root)
            source = """// Could not recompile
void sub3(object o) { ActionAttack(o); }
void sub2(object o) { ClearAllActions(); }
void sub1(object o) { sub3(o); sub2(o); }
void main() { sub1(OBJECT_SELF); }"""
            fixed = mixed_combat(source, library)
            self.assertIn("void sub1(object o) { Fake(o); Util(o); }", fixed)
            self.assertNotIn("void sub3", fixed)
            self.assertIsNone(mixed_combat(fixed, library))
            self.assertIsNone(
                mixed_combat(source.replace("sub3(o)", "sub9(o)"), library)
            )

    def test_rename_ignores_strings_and_comments(self):
        self.assertEqual(
            replace('int1 = F("int1"); // int1', {"int1": "nUser"}),
            'nUser = F("int1"); // int1',
        )


if __name__ == "__main__":
    unittest.main()
