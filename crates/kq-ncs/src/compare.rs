//! Byte-exact NCS V1.0 comparison. The instruction decoder may drop padding
//! or replace non-UTF8 string bytes, so locate differences before decoding.

use kotor_ncs_isa::{lookup, Operands};

const HEADER: usize = 13;

/// Absolute file offsets. A missing byte at the shorter file's EOF is a difference.
#[derive(Debug, PartialEq, Eq)]
pub struct Comparison {
    pub first_difference: Option<usize>,
    /// First difference after the header, including padding and trailers.
    pub first_code_difference: Option<usize>,
}

/// An NCS envelope. This validates the signature, not the instruction stream.
/// A stale size field must remain observable as a binary discrepancy.
pub struct Artifact<'a> {
    bytes: &'a [u8],
    pub declared_size: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Location {
    Eof,
    Trailer,
    Undecodable {
        offset: usize,
    },
    Instruction {
        offset: usize,
        op: &'static str,
        field: &'static str,
        /// Absolute target from the encoded displacement, even if out of bounds.
        target: Option<i64>,
    },
}

impl<'a> Artifact<'a> {
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(b"NCS V1.0\x42") {
            return None;
        }
        let declared_size = u32::from_be_bytes(bytes.get(9..HEADER)?.try_into().ok()?);
        Some(Self {
            bytes,
            declared_size,
        })
    }

    pub fn compare(&self, candidate: &Self) -> Comparison {
        let a = self.bytes;
        let b = candidate.bytes;
        let header = (0..HEADER).find(|&i| a[i] != b[i]);
        let code = a[HEADER..]
            .iter()
            .zip(&b[HEADER..])
            .position(|(x, y)| x != y)
            .map(|i| i + HEADER)
            .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())));
        Comparison {
            first_difference: header.or(code),
            first_code_difference: code,
        }
    }

    /// Locate a post-header difference without decoding unrelated instructions
    /// after it. Unknown or truncated instructions terminate the scan.
    pub fn locate(&self, at: usize) -> Location {
        if at >= self.bytes.len() {
            return Location::Eof;
        }
        let end = self.bytes.len().min(self.declared_size as usize);
        if at >= end {
            return Location::Trailer;
        }
        let mut pos = HEADER;
        while pos <= at {
            let remaining = &self.bytes[pos..end];
            let [opcode, qualifier, args @ ..] = remaining else {
                break;
            };
            let Some(ins) = lookup(*opcode, *qualifier) else {
                break;
            };
            let width = match ins.operands.byte_len() {
                Some(n) => n,
                None if args.len() >= 2 => 2 + u16::from_be_bytes([args[0], args[1]]) as usize,
                None => break,
            };
            if args.len() < width {
                break;
            }
            if at - pos < 2 + width {
                let field = match (at - pos, ins.operands) {
                    (0, _) => "opcode",
                    (1, _) => "qualifier",
                    (2 | 3, Operands::ConstString) => "string_length",
                    (_, Operands::ConstString) => "string_bytes",
                    (4, Operands::Action) => "argc",
                    (_, Operands::Action) => "routine",
                    (_, Operands::Jump) => "displacement",
                    _ => "operand",
                };
                let target = (ins.operands == Operands::Jump).then(|| {
                    pos as i64 + i32::from_be_bytes([args[0], args[1], args[2], args[3]]) as i64
                });
                return Location::Instruction {
                    offset: pos,
                    op: ins.mnemonic,
                    field,
                    target,
                };
            }
            pos += 2 + width;
        }
        Location::Undecodable { offset: pos }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_strings_and_padding_are_not_normalized() {
        let a = b"NCS V1.0\x42\0\0\0\x16\x04\x05\0\x01\xff\x20\0\0\0";
        let original = Artifact::new(a).unwrap();
        let mut lossy = *a;
        lossy[17] = 0xfe;
        let args = |bytes: &[u8]| kotor_ncs::read(bytes).unwrap().instructions[0].args.clone();
        assert_eq!(args(a), args(&lossy)); // both strings decode to U+FFFD
        for index in 9..a.len() {
            let mut b = *a;
            b[index] ^= 1;
            let candidate = Artifact::new(&b).unwrap();
            let diff = original.compare(&candidate);
            assert_eq!(diff.first_difference, Some(index));
            assert_eq!(
                diff.first_code_difference,
                (index >= HEADER).then_some(index)
            );
            assert_eq!(candidate.compare(&original), diff);
        }
        assert!(matches!(
            original.locate(17),
            Location::Instruction {
                op: "CONSTS",
                field: "string_bytes",
                ..
            }
        ));
        assert!(matches!(
            original.locate(18),
            Location::Instruction { op: "RETN", .. }
        ));
    }

    #[test]
    fn branch_displacement_and_truncation() {
        let data = b"NCS V1.0\x42\0\0\0\x15\x20\0\x1d\0\xff\xff\xff\xfe";
        let full = Artifact::new(data).unwrap();
        assert_eq!(
            full.locate(20),
            Location::Instruction {
                offset: 15,
                op: "JMP",
                field: "displacement",
                target: Some(13)
            }
        );
        let short = Artifact::new(&data[..20]).unwrap();
        assert_eq!(full.compare(&short).first_difference, Some(20));
        assert_eq!(short.locate(19), Location::Undecodable { offset: 15 });
        assert_eq!(short.locate(20), Location::Eof);
    }
}
