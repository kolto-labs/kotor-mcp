//! Script source proposals are only printed after recompilation against an explicit reference.
use std::{fs, io::Write, path::PathBuf, process::Command};

use crate::{exit, Ctx};
use anyhow::{ensure, Context};

#[derive(clap::Args)]
pub struct Args {
    /// Decompiled Script source file.
    source: PathBuf,
    /// Game whose engine table and include files were supplied.
    #[arg(long, default_value = "1", value_parser = ["1","2"])]
    game: String,
    /// Historical declaration to test in a temporary copy of nwscript.
    #[arg(long, default_value = "stock", value_parser = ["stock","conversation","party-gui","party-object","nw-dialog","nw-spells","action-bark","endgame","join","bark","module","pazaak","conversation-5","alignment","credits","destroy-object"])]
    profile: String,
    /// Print the reconstructed K1 or TSL treasure include after verifying its caller.
    #[arg(long)]
    emit_treasure_include: bool,
    /// Print the module's K1 Taris creature include after verifying its caller.
    #[arg(long, conflicts_with_all = ["emit_treasure_include", "counterpart"])]
    emit_creature_include: bool,
    /// Extract the marked NW_I0_SPELLS section with --profile nw-spells.
    #[arg(long, conflicts_with_all = ["emit_treasure_include", "emit_creature_include", "counterpart"])]
    emit_spells_include: bool,
    /// Test a same-name NSS from another archive against the original reference.
    #[arg(long, conflicts_with = "emit_treasure_include")]
    counterpart: Option<PathBuf>,
    /// Print unchanged source only if no recovery proposal matches and its NCS is exact.
    #[arg(long, conflicts_with_all = ["emit_treasure_include", "emit_creature_include", "emit_spells_include", "counterpart"])]
    pass_through_if_exact: bool,
    /// Original NCS from the same archive.
    #[arg(long)]
    reference: PathBuf,
    /// Directory containing the game’s k_inc_*.nss sources.
    #[arg(long)]
    includes: PathBuf,
    /// Game engine declaration file.
    #[arg(long)]
    nwscript: PathBuf,
    #[arg(long, default_value = "odynsscomp")]
    compiler: PathBuf,
}

/// Build a temporary declaration table. The early party profile has different
/// action indices, so its table ends at the last reconstructed declaration.
fn declarations(game: &str, profile: &str, mut bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    if (game, profile) == ("1", "nw-spells") {
        // Preserve action indices 169 and 469. These are the names and
        // argument types used by the surviving lightning source.
        for (stock, old) in [
            (
                "int ResistForce(object oSource, object oTarget);",
                "int ResistSpell(object oSource, object oTarget);",
            ),
            (
                "effect EffectBlasterDeflectionIncrease(int nChange);",
                "int GetIsReactionTypeFriendly(object oTarget, object oSource=OBJECT_SELF);",
            ),
        ] {
            let mut hits = bytes.windows(stock.len()).enumerate().filter(|(i, line)| {
                *line == stock.as_bytes() && (*i == 0 || bytes[*i - 1] == b'\n')
            });
            let (at, _) = hits.next().context("expected K1 spell declaration")?;
            ensure!(hits.next().is_none(), "ambiguous K1 spell declaration");
            bytes.splice(at..at + stock.len(), old.bytes());
        }
        // Immediate arguments to EffectBeam, EffectVisualEffect, EventSpellCastAt,
        // the metamagic checks and the reflex save in the archived NCS.
        for (symbol, value) in [
            ("VFX_BEAM_LIGHTNING", 73),
            ("VFX_IMP_LIGHTNING_S", 75),
            ("SPELL_LIGHTNING_BOLT", 101),
            ("METAMAGIC_MAXIMIZE", 4),
            ("METAMAGIC_EMPOWER", 1),
            ("SAVING_THROW_TYPE_ELECTRICITY", 8),
            ("VFX_IMP_MAGIC_RESISTANCE_USE", 250),
            ("VFX_IMP_GLOBE_USE", 251),
            ("VFX_IMP_SPELL_MANTLE_USE", 254),
        ] {
            bytes.extend_from_slice(format!("\r\nint {symbol} = {value};").as_bytes());
        }
        bytes.extend_from_slice(b"\r\n");
        return Ok(bytes);
    }
    if (game, profile) == ("1", "party-object") {
        // The shipped k_act_* sources and their references agree on two
        // adjacent one-object calls. No later action positions are assumed.
        let start = b"int MusicBackgroundGetBattleTrack(object oArea);";
        let mut hits = bytes
            .windows(start.len())
            .enumerate()
            .filter(|(i, line)| *line == start && (*i == 0 || bytes[*i - 1] == b'\n'));
        let (at, _) = hits
            .next()
            .context("expected K1 battle track declaration")?;
        ensure!(
            hits.next().is_none(),
            "ambiguous K1 battle track declaration"
        );
        let rest = String::from_utf8_lossy(&bytes[at..]);
        let mut lines = rest
            .lines()
            .filter(|s| !s.is_empty() && !s.starts_with("//"));
        for expected in [
            "int MusicBackgroundGetBattleTrack(object oArea);",
            "int GetHasInventory(object oObject);",
        ] {
            ensure!(lines.next() == Some(expected), "unexpected K1 party table");
        }
        bytes.truncate(at);
        bytes.extend_from_slice(b"int AddPartyMember(object oCreature);\r\nint RemovePartyMember(object oCreature);\r\n");
        return Ok(bytes);
    }
    let (prefix, suffix, replacement) = match (game, profile) {
        ("1", "action-bark") => (
            "void ActionBarkString(",
            "int strRef);",
            "object oTarget, int strRef);",
        ),
        ("1", "endgame") => ("void EndGame(", " int nShowEndGameGui=TRUE );", ");"),
        ("1", "nw-dialog") => (
            "int BeginConversation(",
            r#"int BeginConversation(string sResRef="", object oObjectToDialog=OBJECT_INVALID);"#,
            "int StartConversation();",
        ),
        ("1", "conversation-5") => (
            "void ActionStartConversation(",
            r#", string sNameObjectToIgnore1 = "", string sNameObjectToIgnore2 = "", string sNameObjectToIgnore3 = "", string sNameObjectToIgnore4 = "", string sNameObjectToIgnore5 = "", string sNameObjectToIgnore6 = "", int bUseLeader = FALSE);"#,
            ");",
        ),
        ("1", "conversation") => (
            "void ActionStartConversation(",
            ", int bUseLeader = FALSE);",
            ");",
        ),
        ("1", "party-gui") => (
            "void ShowPartySelectionGUI(",
            ", int nForceNPC1 = -1, int nForceNPC2 = -1);",
            ");",
        ),
        ("1", "join") => (
            "int AddPartyMember(",
            "int nNPC, object oCreature);",
            "object oCreature);",
        ),
        ("1", "destroy-object") => (
            "void DestroyObject(",
            ", int bNoFade = FALSE, float fDelayUntilFade = 0.0f);",
            ");",
        ),
        ("1", "credits") => (
            "void StartCreditSequence(",
            "int bTransparentBackground );",
            "int bTransparentBackground, string sCredits );",
        ),
        ("1", "module") => (
            "void StartNewModule(",
            r#", string sMovie3="", string sMovie4="", string sMovie5="", string sMovie6="");"#,
            ");",
        ),
        ("1", "pazaak") => (
            "void PlayPazaak(",
            ", object oOpponent=OBJECT_INVALID);",
            ");",
        ),
        ("2", "alignment") => (
            "void AdjustAlignment(",
            ", int bDontModifyNPCs = FALSE);",
            ");",
        ),
        ("2", "bark") => (
            "void BarkString(",
            ", int nBarkX = -1, int nBarkY = -1);",
            ");",
        ),
        _ => anyhow::bail!("unsupported declaration profile {profile} for game {game}"),
    };
    let mut position = None;
    let mut offset = 0;
    for line in bytes.split(|b| *b == b'\n') {
        let trimmed = line.strip_suffix(b"\r").unwrap_or(line);
        if trimmed.starts_with(prefix.as_bytes()) && trimmed.ends_with(suffix.as_bytes()) {
            ensure!(position.is_none(), "ambiguous declaration for {profile}");
            position = Some(offset + trimmed.len() - suffix.len());
        }
        offset += line.len() + 1;
    }
    let start = position.context("expected stock engine declaration was not found")?;
    bytes.splice(start..start + suffix.len(), replacement.bytes());
    Ok(bytes)
}

pub fn run(_: &Ctx, a: Args) -> anyhow::Result<i32> {
    let academy = a.game == "2"
        && a.source.file_stem().is_some_and(|stem| {
            stem.to_string_lossy()
                .eq_ignore_ascii_case("a_open_vash_cage")
        });
    let include = if a.emit_spells_include {
        Some("nw_i0_spells.nss")
    } else if a.emit_creature_include {
        ensure!(a.game == "1", "Taris creature recovery requires K1");
        Some("k_inc_tar_cre.nss")
    } else if a.emit_treasure_include {
        Some(if academy {
            "k_inc_tres_702.nss"
        } else {
            "k_inc_tres_old.nss"
        })
    } else {
        None
    };
    if let Some(name) = include {
        ensure!(
            a.profile
                == if a.emit_spells_include {
                    "nw-spells"
                } else {
                    "stock"
                },
            "spell extraction requires nw-spells, other includes require stock declarations"
        );
        ensure!(
            !a.includes.join(name).exists(),
            "use an include directory without {name} to verify the generated header"
        );
    }
    ensure!(
        !matches!(
            a.profile.as_str(),
            "party-object" | "nw-dialog" | "nw-spells"
        ) || a.counterpart.is_none(),
        "this profile requires the original source"
    );
    let reference = fs::read(&a.reference)?;
    ensure!(
        reference.starts_with(b"NCS V1.0") && reference.len() >= 13,
        "invalid NCS reference"
    );
    let profile_dir = tempfile::tempdir()?;
    let nwscript = if a.profile == "stock" {
        a.nwscript.clone()
    } else {
        let path = profile_dir.path().join("nwscript.nss");
        fs::write(
            &path,
            declarations(&a.game, &a.profile, fs::read(&a.nwscript)?)?,
        )?;
        path
    };
    // Keep the embedded recovery code out of platform command-line length limits.
    let script = profile_dir.path().join("recover_nss.py");
    fs::write(
        &script,
        concat!(
            include_str!("nss_tokens.py"),
            "\n",
            include_str!("recover_nss.py")
        ),
    )?;
    let proposal = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg(&a.source)
        .arg(&a.includes)
        .arg(&a.reference)
        .arg(&a.profile)
        .args(a.counterpart.as_ref().map(|_| "counterpart"))
        .args(&a.counterpart)
        .args(a.emit_spells_include.then_some("spells"))
        .args(a.emit_creature_include.then_some("creature"))
        .args(a.emit_treasure_include.then_some(if academy {
            "academy"
        } else if a.game == "2" {
            "treasure2"
        } else {
            "treasure"
        }))
        .output()
        .context("running Python 3 for include recovery")?;
    ensure!(
        proposal.status.success(),
        "{}",
        String::from_utf8_lossy(&proposal.stderr)
    );
    if proposal.stdout.is_empty() && !a.pass_through_if_exact {
        return Ok(exit::NO_MATCH);
    }
    // Candidates are NUL-separated. A fresh directory prevents stale output
    // from an earlier attempt satisfying the byte check for the next source.
    let mut failure = None;
    let mut compiled_any = false;
    let mut candidates = proposal.stdout.split(|b| *b == 0);
    let header = if include.is_some() {
        let header = candidates.next().context("missing generated include")?;
        ensure!(
            !header.is_empty() && candidates.clone().count() == 1,
            "invalid include recovery result"
        );
        Some(header)
    } else {
        None
    };
    // An empty proposal stream contains no candidate, even when pass-through is enabled.
    for candidate in candidates.filter(|_| !proposal.stdout.is_empty()) {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("candidate.nss");
        let compiled = dir.path().join("candidate.ncs");
        if let (Some(bytes), Some(name)) = (header, include) {
            fs::write(dir.path().join(name), bytes)?;
        }
        fs::write(&source, candidate)?;
        let result = Command::new(&a.compiler)
            .arg("-c")
            .arg(&source)
            .args(["-g", a.game.as_str(), "-n"])
            .arg(&nwscript)
            .arg("-i")
            .arg(&a.includes)
            .arg("-o")
            .arg(&compiled)
            .output()
            .context("running odynsscomp")?;
        if !result.status.success() {
            failure = Some(format!(
                "{}{}",
                String::from_utf8_lossy(&result.stderr),
                String::from_utf8_lossy(&result.stdout)
            ));
            continue;
        }
        compiled_any = true;
        if fs::read(compiled)? == reference {
            std::io::stdout()
                .lock()
                .write_all(header.unwrap_or(candidate))?;
            return Ok(exit::OK);
        }
    }
    // Recovery proposals always take priority. Compile a byte-preserving copy of
    // the input only after every proposal has failed to match, using the same
    // engine table (including the selected profile), game and includes.
    if a.pass_through_if_exact {
        let original = fs::read(&a.source)?;
        // Never turn an empty source into an empty successful stdout result.
        if !original.is_empty() {
            let dir = tempfile::tempdir()?;
            let source = dir.path().join("candidate.nss");
            let compiled = dir.path().join("candidate.ncs");
            fs::write(&source, &original)?;
            let result = Command::new(&a.compiler)
                .arg("-c")
                .arg(&source)
                .args(["-g", a.game.as_str(), "-n"])
                .arg(&nwscript)
                .arg("-i")
                .arg(&a.includes)
                .arg("-o")
                .arg(&compiled)
                .output()
                .context("running odynsscomp for exact source pass-through")?;
            if result.status.success() && fs::read(compiled)? == reference {
                std::io::stdout().lock().write_all(&original)?;
                return Ok(exit::OK);
            }
        }
    }
    // A failed pass-through preserves the ordinary recovery result. Spawn,
    // input and output I/O errors still propagate; they never authorize output.
    if proposal.stdout.is_empty() {
        return Ok(exit::NO_MATCH);
    }
    ensure!(
        compiled_any,
        "compiler rejected proposals: {}",
        failure.unwrap_or_default()
    );
    eprintln!("kq: candidate differs from the supplied NCS");
    Ok(exit::DIFFER)
}

#[cfg(test)]
mod tests {
    use super::declarations;

    #[test]
    fn early_party_table_stops_after_the_two_observed_actions() {
        let stock = b"// \xff\nint MusicBackgroundGetBattleTrack(object oArea);\r\n// 570\r\nint GetHasInventory(object oObject);\r\nvoid Later();\n";
        assert_eq!(declarations("1", "party-object", stock.to_vec()).unwrap(),
            b"// \xff\nint AddPartyMember(object oCreature);\r\nint RemovePartyMember(object oCreature);\r\n");
        assert!(declarations("2", "party-object", stock.to_vec()).is_err());
        assert!(declarations("1", "party-object", stock[..55].to_vec()).is_err());
        assert!(declarations("1", "party-object", stock.repeat(2)).is_err());
    }

    #[test]
    fn early_module_and_pazaak_profiles_only_remove_trailing_arguments() {
        for (profile, start, tail) in [
            (
                "module",
                r#"void StartNewModule(string name, string wp="", string a="", string b="""#,
                r#", string sMovie3="", string sMovie4="", string sMovie5="", string sMovie6="""#,
            ),
            (
                "pazaak",
                "void PlayPazaak(int deck, string script, int wager, int tutorial=FALSE",
                ", object oOpponent=OBJECT_INVALID",
            ),
        ] {
            let input = format!("{start}{tail});\r\n");
            let actual = declarations("1", profile, input.as_bytes().to_vec()).unwrap();
            assert_eq!(actual, format!("{start});\r\n").as_bytes());
            assert!(declarations("2", profile, input.into_bytes()).is_err());
        }
    }

    #[test]
    fn profile_is_game_specific_and_preserves_other_bytes() {
        let input = b"// \x96\r\nvoid BarkString(object oCreature,int strRef, int nBarkX = -1, int nBarkY = -1);\r\n";
        let output = declarations("2", "bark", input.to_vec()).unwrap();
        assert_eq!(
            output,
            b"// \x96\r\nvoid BarkString(object oCreature,int strRef);\r\n"
        );
        assert!(declarations("1", "bark", input.to_vec()).is_err());
        assert!(declarations("2", "bark", output).is_err());
        assert!(declarations("2", "bark", input.repeat(2)).is_err());
    }
}
