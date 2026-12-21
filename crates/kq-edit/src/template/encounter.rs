//! Encode the original study_cross.nss program using Odyssey's shared ISA.
//! Relative jump operands are measured from the opcode, including for JSR.
use kotor_ncs_isa::lookup_mnemonic;
use std::fmt::Write as _;

/// Synthetic declaration prefix for slots that Sky Study does not implement.
pub const FIXTURE_RESERVED_ACTION_PREFIX: &str = "KqFixtureReserved";

const PRINT_STRING: u16 = 1;
const GET_GLOBAL_BOOLEAN: u16 = 578;
const SET_GLOBAL_BOOLEAN: u16 = 579;

/// Odyssey assigns action IDs by declaration order. Keep the slots that
/// Sky Study does not use reserved, so its three actions retain their IDs.
pub(super) fn script_interface() -> Vec<u8> {
    let mut source = String::from(
        "// Original Sky Study interface for K1 and K2.\n\
         // KqFixtureReserved declarations occupy unused action indices.\n",
    );
    for slot in 0..=SET_GLOBAL_BOOLEAN {
        match slot {
            PRINT_STRING => source.push_str("void PrintString(string message);\n"),
            GET_GLOBAL_BOOLEAN => source.push_str("int GetGlobalBoolean(string name);\n"),
            SET_GLOBAL_BOOLEAN => {
                source.push_str("void SetGlobalBoolean(string name, int value);\n")
            }
            _ => writeln!(source, "void {FIXTURE_RESERVED_ACTION_PREFIX}{slot}();")
                .expect("write to String"),
        }
    }
    source.into_bytes()
}

fn emit(code: &mut Vec<u8>, mnemonic: &str, operands: &[u8]) -> usize {
    let instruction = lookup_mnemonic(mnemonic).expect("known Odyssey instruction");
    let start = code.len();
    code.extend([instruction.opcode, instruction.qualifier]);
    code.extend(operands);
    start
}

fn string(code: &mut Vec<u8>, text: &str) {
    emit(code, "CONSTS", &(text.len() as u16).to_be_bytes());
    code.extend(text.bytes());
}

fn action(code: &mut Vec<u8>, routine: u16, arguments: u8) {
    let [hi, lo] = routine.to_be_bytes();
    emit(code, "ACTION", &[hi, lo, arguments]);
}

fn resolve(code: &mut [u8], branch: usize, target: usize) {
    let displacement = (target - branch) as i32;
    code[branch + 2..branch + 6].copy_from_slice(&displacement.to_be_bytes());
}

pub(super) fn return_only_bytecode() -> Vec<u8> {
    let mut code = b"NCS V1.0B\0\0\0\0".to_vec();
    emit(&mut code, "RETN", &[]);
    finish(code)
}

pub(super) fn bytecode() -> Vec<u8> {
    const GATE: &str = "STUDY_GATE";
    let mut code = b"NCS V1.0B\0\0\0\0".to_vec();
    let call_main = emit(&mut code, "JSR", &[0; 4]);
    emit(&mut code, "RETN", &[]);
    let main = code.len();
    resolve(&mut code, call_main, main);
    string(&mut code, GATE);
    action(&mut code, GET_GLOBAL_BOOLEAN, 1);
    emit(&mut code, "NOTI", &[]);
    let already_crossed = emit(&mut code, "JZ", &[0; 4]);
    // The VM pops formal arguments in declaration order.
    emit(&mut code, "CONSTI", &1i32.to_be_bytes());
    string(&mut code, GATE);
    action(&mut code, SET_GLOBAL_BOOLEAN, 2);
    string(&mut code, GATE);
    action(&mut code, GET_GLOBAL_BOOLEAN, 1);
    let write_failed = emit(&mut code, "JZ", &[0; 4]);
    string(&mut code, "Study threshold crossed for the first time.");
    action(&mut code, PRINT_STRING, 1);
    let first_done = emit(&mut code, "JMP", &[0; 4]);
    let repeat = code.len();
    resolve(&mut code, already_crossed, repeat);
    string(&mut code, "Study threshold crossed again.");
    action(&mut code, PRINT_STRING, 1);
    let done = emit(&mut code, "RETN", &[]);
    resolve(&mut code, first_done, done);
    resolve(&mut code, write_failed, done);
    finish(code)
}

fn finish(mut code: Vec<u8>) -> Vec<u8> {
    let length = (code.len() as u32).to_be_bytes();
    code[9..13].copy_from_slice(&length);
    code
}
