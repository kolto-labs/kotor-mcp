//! Deterministic, bytecode-verified NWScript source reconstruction.
//!
//! Recovers `#include` dependencies, strips inlined include globals and
//! subroutines via compiled NCS structural fingerprinting, restores symbolic
//! constants and BioWare Hungarian-notation identifiers, and verifies every
//! transformation byte-for-byte against `odynsscomp`.

pub mod compiler;
pub mod corpus;
pub mod db;
pub mod prefix;
pub mod reconstruct;
pub mod sequences;

pub use compiler::{
    first_diff_offset, read_nss_lossless, sha256_hex, CompileConfig, CompiledNcs, CompilerBackend,
    OdynsscompBackend,
};
pub use corpus::{collect_nss_files, run_corpus, CorpusReport, CorpusSummary};
pub use db::{
    GlobalIncludeMatch, IncludeDb, IncludeEntry, IncludeFnRecord, IncludeParam, SerGlobalInit,
    SerGlobalSlot,
};
pub use reconstruct::{
    reconstruct_ncs, reconstruct_nss, replace_ident, MatchedSub, ReconstructOptions,
    ReconstructReport, ReconstructStatus,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_ident_skips_strings_and_comments() {
        let src = "int int1 = 0; // int1 comment\nstring s = \"int1\";\nint1 = int1 + int10;\n";
        let out = replace_ident(src, "int1", "nCount");
        assert_eq!(
            out,
            "int nCount = 0; // int1 comment\nstring s = \"int1\";\nnCount = nCount + int10;\n"
        );
    }

    #[test]
    fn globals_prefix_solver_prefers_longest_and_fewest_includes() {
        let mut db = IncludeDb::default();
        let slot = |v: i64| SerGlobalSlot {
            rsadd_op: "RSADDI".into(),
            init: SerGlobalInit::Int(v),
        };
        db.includes.insert(
            "inc_a".into(),
            IncludeEntry {
                name: "inc_a".into(),
                direct_includes: vec![],
                own_global_names: vec!["G_A1".into(), "G_A2".into()],
                expanded_globals: vec![slot(1), slot(2)],
                own_globals: vec![slot(1), slot(2)],
                layout: vec![],
                has_structs: false,
                functions: vec![],
            },
        );
        db.includes.insert(
            "inc_b".into(),
            IncludeEntry {
                name: "inc_b".into(),
                direct_includes: vec!["inc_a".into()],
                own_global_names: vec!["G_B1".into()],
                expanded_globals: vec![slot(1), slot(2), slot(3)],
                own_globals: vec![slot(3)],
                layout: vec![],
                has_structs: false,
                functions: vec![],
            },
        );

        let target = vec![slot(1), slot(2), slot(3), slot(99)];
        let m = db.solve_globals_prefix(&target).expect("should match");
        assert_eq!(m.includes, vec!["inc_b".to_string()]);
        assert_eq!(m.matched_slots, 3);
        assert_eq!(m.global_names, vec!["G_A1", "G_A2", "G_B1"]);
    }

    #[test]
    fn recover_constants_never_spans_across_logical_ops_into_int_checks() {
        let src = "if (GetGlobalBoolean(\"A\") == TRUE && GetGlobalNumber(\"MAN_STATE\") == 0) {}";
        assert_eq!(reconstruct::pass_recover_constants(src), None);

        let src2 = "if (GetIsPC(oEntering) == 1 && UT_GetPlotBooleanFlag(OBJECT_SELF, 0) == 0 && GetGlobalNumber(\"X\") == 1) {}";
        let out = reconstruct::pass_recover_constants(src2).expect("should rewrite booleans");
        assert_eq!(
            out,
            "if (GetIsPC(oEntering) == TRUE && UT_GetPlotBooleanFlag(OBJECT_SELF, 0) == FALSE && GetGlobalNumber(\"X\") == 1) {}"
        );
        // Must be strictly idempotent in a single pass.
        assert_eq!(reconstruct::pass_recover_constants(&out), None);
    }

    #[test]
    fn globals_prefix_solver_ignores_zero_own_global_wrapper_includes() {
        let mut db = IncludeDb::default();
        let slot = |v: i64| SerGlobalSlot {
            rsadd_op: "RSADDI".into(),
            init: SerGlobalInit::Int(v),
        };
        // k_inc_lev (0 own globals, wraps k_inc_utility) sorts alphabetically BEFORE k_inc_utility!
        db.includes.insert(
            "k_inc_lev".into(),
            IncludeEntry {
                name: "k_inc_lev".into(),
                direct_includes: vec!["k_inc_utility".into()],
                own_global_names: vec![],
                expanded_globals: vec![slot(1), slot(2)],
                own_globals: vec![],
                layout: vec![],
                has_structs: false,
                functions: vec![],
            },
        );
        db.includes.insert(
            "k_inc_utility".into(),
            IncludeEntry {
                name: "k_inc_utility".into(),
                direct_includes: vec![],
                own_global_names: vec!["SW_PLOT_01".into(), "SW_PLOT_02".into()],
                expanded_globals: vec![slot(1), slot(2)],
                own_globals: vec![slot(1), slot(2)],
                layout: vec![],
                has_structs: false,
                functions: vec![],
            },
        );

        let target = vec![slot(1), slot(2)];
        let m = db.solve_globals_prefix(&target).expect("should match");
        assert_eq!(m.includes, vec!["k_inc_utility".to_string()]);
    }
}
