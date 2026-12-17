//! Structural analysis of compiled global-variable sequences.
//!
//! Use one game and compiler profile per analysis. Each symbol includes the
//! reservation opcode, initializer kind and literal value (including raw float
//! bits). Complex initializers and decoded strings may be lossy. Even a unique
//! match is a hypothesis and requires whole-file binary verification.

use std::collections::{HashMap, VecDeque};
use std::ops::ControlFlow;

use crate::db::SerGlobalSlot;
use kotor_ncs::GlobalSlotSig;

/// Canonical, serializable slot sequence shared by probes and compiled scripts.
/// Do not coalesce an absent initializer with explicit zero, or -0.0 with +0.0.
pub fn canonical_sequence(slots: &[GlobalSlotSig]) -> Vec<SerGlobalSlot> {
    slots.iter().map(SerGlobalSlot::from).collect()
}

/// A contiguous interval, in slots, identified by an input pattern index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub pattern: usize,
    pub start: usize,
    pub end: usize,
}

/// One reproducible, maximum-weight non-overlapping set. Equal optima are
/// reported explicitly. A tied witness is unsuitable for automatic edits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segmentation {
    pub score: i128,
    pub hits: Vec<Hit>,
    pub ambiguous: bool,
}

#[derive(Default)]
struct Node<'a> {
    next: HashMap<&'a SerGlobalSlot, usize>,
    failure: usize,
    // Nearest strict suffix that emits patterns. Avoid duplicating suffix
    // outputs at every node, e.g. for a library of long runs of zeros.
    output: usize,
    patterns: Vec<usize>,
}

/// Aho-Corasick over whole slots, never bytes of serialized values. Duplicate
/// patterns keep their distinct source indexes and empty patterns are ignored.
pub struct SequenceIndex<'a> {
    nodes: Vec<Node<'a>>,
    lengths: Vec<usize>,
}

impl<'a> SequenceIndex<'a> {
    pub fn new(patterns: &[&'a [SerGlobalSlot]]) -> Self {
        let mut nodes = vec![Node::default()];
        for (id, pattern) in patterns.iter().enumerate() {
            let mut state = 0;
            for slot in *pattern {
                let fresh = nodes.len();
                state = *nodes[state].next.entry(slot).or_insert(fresh);
                if state == fresh {
                    nodes.push(Node::default());
                }
            }
            if state != 0 {
                nodes[state].patterns.push(id);
            }
        }
        let mut index = Self {
            nodes,
            lengths: patterns.iter().map(|p| p.len()).collect(),
        };
        let mut queue: VecDeque<_> = index.nodes[0].next.values().copied().collect();
        while let Some(parent) = queue.pop_front() {
            // Children all have greater indexes than their parent. Compute
            // suffix links in breadth-first order, independent of map order.
            let children: Vec<_> = index.nodes[parent]
                .next
                .iter()
                .map(|(&s, &i)| (s, i))
                .collect();
            for (slot, child) in children {
                let suffix = index.advance(index.nodes[parent].failure, slot);
                index.nodes[child].failure = suffix;
                index.nodes[child].output = if index.nodes[suffix].patterns.is_empty() {
                    index.nodes[suffix].output
                } else {
                    suffix
                };
                queue.push_back(child);
            }
        }
        index
    }

    fn advance(&self, mut state: usize, slot: &SerGlobalSlot) -> usize {
        loop {
            if let Some(&next) = self.nodes[state].next.get(slot) {
                return next;
            }
            if state == 0 {
                return 0;
            }
            state = self.nodes[state].failure;
        }
    }

    /// Visit all overlaps in increasing end order, then longest first and
    /// finally by pattern index. The callback can stop a large search early.
    pub fn visit(
        &self,
        target: &[SerGlobalSlot],
        mut emit: impl FnMut(Hit) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        let mut state = 0;
        for (i, slot) in target.iter().enumerate() {
            state = self.advance(state, slot);
            let mut node = state;
            while node != 0 {
                for &pattern in &self.nodes[node].patterns {
                    emit(Hit {
                        pattern,
                        start: i + 1 - self.lengths[pattern],
                        end: i + 1,
                    })?;
                }
                node = self.nodes[node].output;
            }
        }
        ControlFlow::Continue(())
    }

    /// Weighted interval scheduling with zero cost for unmatched slots.
    /// The weights are signed contributions per occurrence, indexed in
    /// pattern order. Returns None for a mismatched weight vector.
    pub fn segment(&self, target: &[SerGlobalSlot], weights: &[i64]) -> Option<Segmentation> {
        if weights.len() != self.lengths.len() {
            return None;
        }
        // For each prefix, retain a score, tie bit and last selected interval.
        // A skip inherits the previous prefix's entire solution.
        let mut best = vec![(0_i128, false, None); target.len() + 1];
        let mut end = 0;
        let _ = self.visit(target, |hit| {
            while end < hit.end {
                end += 1;
                best[end] = best[end - 1];
            }
            let (prior, tied, _) = best[hit.start];
            let score = prior + i128::from(weights[hit.pattern]);
            if score > best[end].0 {
                best[end] = (score, tied, Some(hit));
            } else if score == best[end].0 {
                best[end].1 = true;
            }
            ControlFlow::Continue(())
        });
        let (score, ambiguous, mut last) = best[end];
        let mut hits = vec![];
        while let Some(hit) = last {
            hits.push(hit);
            last = best[hit.start].2;
        }
        hits.reverse();
        Some(Segmentation {
            score,
            hits,
            ambiguous,
        })
    }
}

/// A maximal repeat. The witness is a half-open slice of the original input
/// sequence, avoiding quadratic storage on repetitive data. Support counts
/// distinct input sequences, so deduplicate equivalent builds before mining.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub sequence: usize,
    pub start: usize,
    pub end: usize,
    pub support: usize,
    pub occurrences: usize,
}

/// Prefix doubling followed by Kasai's linear-time longest common prefix scan.
/// Input symbols must be nonzero (zero is the implicit end of text).
fn suffixes(text: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let n = text.len();
    let mut order: Vec<_> = (0..n).collect();
    let mut rank = text.to_owned();
    let mut next = vec![0; n];
    let mut width = 1;
    while width < n {
        let key = |i: usize| (rank[i], rank.get(i + width).copied().unwrap_or(0));
        order.sort_unstable_by_key(|&i| key(i));
        next[order[0]] = 1;
        for pair in order.windows(2) {
            next[pair[1]] = next[pair[0]] + usize::from(key(pair[0]) != key(pair[1]));
        }
        std::mem::swap(&mut rank, &mut next);
        if rank[order[n - 1]] == n {
            break;
        }
        width *= 2;
    }
    for (r, &i) in order.iter().enumerate() {
        rank[i] = r;
    }
    let mut lcp = vec![0; n];
    let mut len = 0;
    for (i, &r) in rank.iter().enumerate() {
        if r == 0 {
            len = 0;
            continue;
        }
        let j = order[r - 1];
        while i + len < n && j + len < n && text[i + len] == text[j + len] {
            len += 1;
        }
        lcp[r] = len;
        len = len.saturating_sub(1);
    }
    (order, lcp)
}

// Fenwick tree of most recent suffix ranks by source. When an LCP interval
// closes, its distinct source count is a range sum, without rescanning it.
struct Latest(Vec<isize>);
impl Latest {
    fn update(&mut self, rank: usize, delta: isize) {
        let mut i = rank + 1;
        while i < self.0.len() {
            self.0[i] += delta;
            i += i & i.wrapping_neg();
        }
    }

    fn sum(&self, mut end: usize) -> isize {
        let mut n = 0;
        while end != 0 {
            n += self.0[end];
            end &= end - 1;
        }
        n
    }
}

/// Discover left- and right-maximal exact structural repeats using a
/// generalized suffix array. A unique separator per input prevents any
/// match crossing a script boundary. Each LCP interval is visited once.
/// Output order is deterministic, with O(N) storage and O(N log² N) time.
pub fn discover_repeats(
    sequences: &[&[SerGlobalSlot]],
    min_slots: usize,
    min_support: usize,
) -> Vec<Repeat> {
    let mut alphabet = HashMap::new();
    let mut text = vec![];
    let mut locations = vec![];
    for (seq, slots) in sequences.iter().enumerate() {
        for (pos, slot) in slots.iter().enumerate() {
            let fresh = sequences.len() + alphabet.len() + 1;
            text.push(*alphabet.entry(slot).or_insert(fresh));
            locations.push((seq, pos));
        }
        text.push(seq + 1);
        locations.push((seq, slots.len()));
    }
    let (order, lcp) = suffixes(&text);
    let mut latest = Latest(vec![0; order.len() + 1]);
    let mut previous = vec![None; sequences.len()];
    let mut stack = vec![];
    let mut repeats = vec![];
    let mut left_change = 0;
    let preceding = |i: usize| i.checked_sub(1).map(|j| text[j]);
    for end in 1..=order.len() {
        let i = order[end - 1];
        let (seq, _) = locations[i];
        if let Some(old) = previous[seq].replace(end - 1) {
            latest.update(old, -1);
        }
        latest.update(end - 1, 1);
        if end > 1 && preceding(i) != preceding(order[end - 2]) {
            left_change = end - 1;
        }
        let height = lcp.get(end).copied().unwrap_or(0);
        let mut start = end - 1;
        while stack.last().is_some_and(|&(h, _)| h > height) {
            let (length, begin) = stack.pop().unwrap();
            start = begin;
            if length < min_slots || left_change <= begin {
                continue;
            }
            let support = (latest.sum(end) - latest.sum(begin)) as usize;
            if support >= min_support {
                let (sequence, pos) = locations[order[begin]];
                repeats.push(Repeat {
                    sequence,
                    start: pos,
                    end: pos + length,
                    support,
                    occurrences: end - begin,
                });
            }
        }
        if height > stack.last().map_or(0, |&(h, _)| h) {
            stack.push((height, start));
        }
    }
    repeats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::SerGlobalInit;
    use kotor_ncs::GlobalInit;
    use std::collections::{BTreeMap, HashSet};

    fn slots(values: &[u8]) -> Vec<SerGlobalSlot> {
        values
            .iter()
            .map(|&n| SerGlobalSlot {
                rsadd_op: "RSADDI".into(),
                init: SerGlobalInit::Int(n.into()),
            })
            .collect()
    }

    #[test]
    fn opcode_type_and_float_bits_are_part_of_the_symbol() {
        let values = [
            ("RSADDI", GlobalInit::None),
            ("RSADDI", GlobalInit::Int(0)),
            ("RSADDO", GlobalInit::Object(0)),
            ("RSADDF", GlobalInit::FloatBits(0)),
            ("RSADDF", GlobalInit::FloatBits((-0.0f32).to_bits())),
            ("RSADDF", GlobalInit::None),
        ];
        let canonical =
            canonical_sequence(&values.map(|(rsadd_op, init)| GlobalSlotSig { rsadd_op, init }));
        assert_eq!(
            canonical.iter().collect::<HashSet<_>>().len(),
            canonical.len()
        );
    }

    #[test]
    fn matches_suffixes_duplicates_and_overlaps_in_stable_order() {
        let s = slots(&[1, 2, 1, 2]);
        let index = SequenceIndex::new(&[&s[..3], &s[2..3], &s[..3], &[], &s[1..]]);
        let mut hits = vec![];
        let _ = index.visit(&s, |h| {
            hits.push((h.pattern, h.start, h.end));
            ControlFlow::Continue(())
        });
        assert_eq!(
            hits,
            [(1, 0, 1), (0, 0, 3), (2, 0, 3), (1, 2, 3), (4, 1, 4)]
        );
    }

    #[test]
    fn weighted_segmentation_rejects_greedy_choice_and_reports_ties() {
        let s = slots(&[1, 2, 3, 4, 5]);
        let idx = SequenceIndex::new(&[&s[..3], &s[..2], &s[2..4]]);
        let result = idx.segment(&s, &[5, 3, 3]).unwrap();
        assert_eq!(result.score, 6);
        assert_eq!(
            result.hits.iter().map(|h| h.pattern).collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(!result.ambiguous);
        assert!(idx.segment(&s, &[6, 3, 3]).unwrap().ambiguous);
        assert!(idx.segment(&s, &[-1, -1, -1]).unwrap().hits.is_empty());
        assert!(idx.segment(&s, &[]).is_none());
    }

    #[test]
    fn suffix_intervals_match_exhaustive_maximal_repeats() {
        // Includes empty, periodic, disjoint, and completely identical pairs.
        let words: Vec<Vec<u8>> = (1u32..32)
            .map(|bits| (0..bits.ilog2()).map(|i| ((bits >> i) & 1) as u8).collect())
            .collect();
        for a in &words {
            for b in &words {
                let inputs = [a, b];
                let tables = [slots(a), slots(b)];
                let observed: BTreeMap<_, _> = discover_repeats(&[&tables[0], &tables[1]], 1, 2)
                    .into_iter()
                    .map(|r| {
                        (
                            &inputs[r.sequence][r.start..r.end],
                            (r.support, r.occurrences),
                        )
                    })
                    .collect();
                let mut expected = BTreeMap::new();
                for i in 0..a.len() {
                    for j in i + 1..=a.len() {
                        let word = &a[i..j];
                        if !b.windows(word.len()).any(|w| w == word) {
                            continue;
                        }
                        let mut left = HashSet::new();
                        let mut right = HashSet::new();
                        let mut count = 0;
                        for (id, input) in inputs.iter().enumerate() {
                            for (pos, w) in input.windows(word.len()).enumerate() {
                                if w != word {
                                    continue;
                                }
                                count += 1;
                                let boundary = 2 + id as u8;
                                left.insert(if pos == 0 { boundary } else { input[pos - 1] });
                                right.insert(*input.get(pos + word.len()).unwrap_or(&boundary));
                            }
                        }
                        if left.len() > 1 && right.len() > 1 {
                            expected.insert(word, (2, count));
                        }
                    }
                }
                assert_eq!(observed, expected, "{inputs:?}");
            }
        }
    }
}

/// Report-only discovery across different layouts. Count a repeated layout once,
/// even if many paths share the same compiled globals. A slot saved by recognizing
/// a run contributes one point and each proposed boundary costs one point.
pub fn layout_evidence<'a>(
    layouts: impl IntoIterator<Item = (&'a str, &'a [SerGlobalSlot])>,
) -> serde_json::Value {
    use serde_json::json;
    let mut ids = HashMap::new();
    let mut distinct = Vec::new();
    let mut witnesses: Vec<Vec<&str>> = Vec::new();
    for (name, slots) in layouts {
        if slots.len() < 4 {
            continue;
        }
        let id = *ids.entry(slots).or_insert_with(|| {
            distinct.push(slots);
            witnesses.push(Vec::new());
            distinct.len() - 1
        });
        witnesses[id].push(name);
    }
    let repeats = discover_repeats(&distinct, 4, 2);
    let mut budget = 1_000_000usize;
    let mut patterns = Vec::new();
    let mut weights = Vec::new();
    let mut evidence = Vec::new();
    for r in &repeats {
        let slots = &distinct[r.sequence][r.start..r.end];
        if slots.len() > budget {
            return json!({"status":"pattern_budget_exceeded","distinct_layouts":distinct.len()});
        }
        budget -= slots.len();
        patterns.push(slots);
        weights.push(slots.len() as i64 - 1);
        evidence.push(
            json!({"example":witnesses[r.sequence][0],"start":r.start,"end":r.end,
            "distinct_layouts":r.support,"occurrences":r.occurrences}),
        );
    }
    let index = SequenceIndex::new(&patterns);
    let mut segmentations = Vec::new();
    for (layout, paths) in distinct.iter().zip(witnesses) {
        if let Some(seg) = index.segment(layout, &weights) {
            if !seg.hits.is_empty() {
                let runs: Vec<_> = seg
                    .hits
                    .iter()
                    .map(|h| {
                        json!({
                            "start":h.start,"end":h.end,"pattern":h.pattern
                        })
                    })
                    .collect();
                segmentations.push(json!({"scripts":paths,"ambiguous":seg.ambiguous,"runs":runs}));
            }
        }
    }
    json!({"status":"hypotheses_only","distinct_layouts":distinct.len(),
        "patterns":evidence,"segmentations":segmentations})
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::db::SerGlobalInit;

    #[test]
    fn identical_layouts_do_not_inflate_support() {
        let a: Vec<_> = (0..6)
            .map(|v| SerGlobalSlot {
                rsadd_op: "int".into(),
                init: SerGlobalInit::Int(v),
            })
            .collect();
        let input = [("a", &a[..5]), ("copy", &a[..5]), ("b", &a[1..])];
        let out = layout_evidence(input);
        assert_eq!(out["patterns"][0]["distinct_layouts"], 2);
        assert_eq!(out["segmentations"][1]["runs"][0]["start"], 0);
        assert_eq!(out, layout_evidence(input));
    }
}
