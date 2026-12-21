//! Solve a leading include list against compiled globals. A header contributes
//! all its dependencies in order, but each header allocates storage only once.
//! Intervals alone cannot encode this, so the DP also keys on a bitset of
//! previously emitted blocks. A block means one header's own (local) slots.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ops::ControlFlow;

use crate::db::{GlobalIncludeMatch, IncludeDb, IncludeEntry, SerGlobalSlot};
use crate::sequences::SequenceIndex;

/// A tie or an exhausted search must never publish a partial optimum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefixResult {
    Unique(GlobalIncludeMatch),
    NoMatch,
    Ambiguous,
    BudgetExceeded,
}

#[derive(Clone)]
struct Plan {
    headers: Vec<usize>,
    tied: bool,
}

/// Prepared index for many scripts compiled against the same include set.
/// Missing dependencies, cycles and inconsistent name counts disqualify
/// affected headers. Zero-storage wrappers are traversed but never emitted.
pub struct PrefixMatcher<'a> {
    names: Vec<&'a str>,
    headers: Vec<&'a IncludeEntry>,
    expansions: Vec<Vec<usize>>,
    patterns: SequenceIndex<'a>,
}

impl<'a> PrefixMatcher<'a> {
    pub fn new(db: &'a IncludeDb) -> Self {
        let names: Vec<_> = db.includes.keys().map(String::as_str).collect();
        let headers: Vec<_> = db.includes.values().collect();
        let n = names.len();
        let mut remaining = vec![0; n];
        let mut users = vec![vec![]; n];
        let mut deps = vec![vec![]; n];
        let mut ready = VecDeque::new();
        for (i, header) in headers.iter().enumerate() {
            remaining[i] = header.direct_includes.len();
            // A missing dependency never becomes ready.
            if header.own_global_names.len() != header.own_globals.len() {
                remaining[i] += 1;
            }
            for name in &header.direct_includes {
                if let Ok(id) = names.binary_search(&name.to_ascii_lowercase().as_str()) {
                    users[id].push(i);
                    deps[i].push(id);
                }
            }
            if remaining[i] == 0 {
                ready.push_back(i);
            }
        }
        // Topological order computes each dependency expansion once. Filter
        // duplicates in source order so diamond imports retain their layout.
        let mut expansions: Vec<Vec<usize>> = vec![vec![]; n];
        while let Some(i) = ready.pop_front() {
            let mut seen = HashSet::new();
            let mut order = vec![];
            for &dep in &deps[i] {
                for &block in &expansions[dep] {
                    if seen.insert(block) {
                        order.push(block);
                    }
                }
            }
            if !headers[i].own_globals.is_empty() {
                order.push(i);
            }
            expansions[i] = order;
            for &user in &users[i] {
                remaining[user] -= 1;
                if remaining[user] == 0 {
                    ready.push_back(user);
                }
            }
        }
        let patterns = SequenceIndex::new(
            &headers
                .iter()
                .map(|e| e.own_globals.as_slice())
                .collect::<Vec<_>>(),
        );
        Self {
            names,
            headers,
            expansions,
            patterns,
        }
    }

    /// Maximize explained prefix length, then minimize directive count.
    pub fn solve(&self, target: &[SerGlobalSlot]) -> PrefixResult {
        self.solve_bounded(target, 16_384, 1_048_576)
    }

    fn solve_bounded(
        &self,
        target: &[SerGlobalSlot],
        mut states: usize,
        mut work: usize,
    ) -> PrefixResult {
        if target.is_empty() {
            return PrefixResult::NoMatch;
        }
        let mut hits = HashSet::new();
        if self
            .patterns
            .visit(target, |hit| {
                if work == 0 {
                    return ControlFlow::Break(());
                }
                work -= 1;
                hits.insert((hit.start, hit.pattern));
                ControlFlow::Continue(())
            })
            .is_break()
        {
            return PrefixResult::BudgetExceeded;
        }
        let candidates: Vec<_> = self
            .expansions
            .iter()
            .enumerate()
            .filter(|(i, expansion)| {
                !expansion.is_empty() && !self.headers[*i].own_globals.is_empty()
            })
            .collect();
        let mut pending = BTreeMap::new();
        pending.insert(
            (0usize, vec![0u64; self.names.len().div_ceil(64)]),
            Plan {
                headers: vec![],
                tied: false,
            },
        );
        let mut best: Option<(usize, Plan)> = None;
        // All edges advance, so a popped state has received all possible
        // predecessor plans. More directives for that same state can never
        // catch up. Equally short predecessors propagate ambiguity downstream.
        while let Some(((pos, seen), plan)) = pending.pop_first() {
            if pos != 0 {
                let score = (pos, Reverse(plan.headers.len()));
                match &mut best {
                    Some((len, prior)) if (*len, Reverse(prior.headers.len())) >= score => {
                        if (*len, Reverse(prior.headers.len())) == score {
                            prior.tied = true;
                        }
                    }
                    _ => best = Some((pos, plan.clone())),
                }
            }
            if pos == target.len() {
                continue;
            }
            'next: for &(id, expansion) in &candidates {
                if work == 0 {
                    return PrefixResult::BudgetExceeded;
                }
                work -= 1;
                if contains(&seen, id) {
                    continue;
                }
                let mut end = pos;
                for &block in expansion {
                    if !contains(&seen, block) {
                        if !hits.contains(&(end, block)) {
                            continue 'next;
                        }
                        end += self.headers[block].own_globals.len();
                    }
                }
                let mut included = seen.clone();
                for &block in expansion {
                    insert(&mut included, block);
                }
                let mut next = plan.clone();
                next.headers.push(id);
                use std::collections::btree_map::Entry;
                match pending.entry((end, included)) {
                    Entry::Vacant(v) => {
                        if states == 0 {
                            return PrefixResult::BudgetExceeded;
                        }
                        states -= 1;
                        v.insert(next);
                    }
                    Entry::Occupied(mut v) => {
                        let prior = v.get_mut();
                        if next.headers.len() < prior.headers.len() {
                            *prior = next;
                        } else if next.headers.len() == prior.headers.len() {
                            prior.tied = true;
                        }
                    }
                }
            }
        }
        let Some((matched_slots, plan)) = best else {
            return PrefixResult::NoMatch;
        };
        if plan.tied {
            return PrefixResult::Ambiguous;
        }
        let mut seen = vec![0; self.names.len().div_ceil(64)];
        let mut global_names = Vec::with_capacity(matched_slots);
        let mut includes = Vec::new();
        for id in plan.headers {
            includes.push(self.names[id].to_owned());
            for &block in &self.expansions[id] {
                if !contains(&seen, block) {
                    insert(&mut seen, block);
                    global_names.extend_from_slice(&self.headers[block].own_global_names);
                }
            }
        }
        PrefixResult::Unique(GlobalIncludeMatch {
            includes,
            matched_slots,
            global_names,
        })
    }
}

fn contains(bits: &[u64], index: usize) -> bool {
    bits[index / 64] & (1 << (index % 64)) != 0
}

fn insert(bits: &mut [u64], index: usize) {
    bits[index / 64] |= 1 << (index % 64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::SerGlobalInit;

    fn slot(n: i64) -> SerGlobalSlot {
        SerGlobalSlot {
            rsadd_op: "RSADDI".into(),
            init: SerGlobalInit::Int(n),
        }
    }

    fn add(db: &mut IncludeDb, name: &str, deps: &[&str], values: &[i64]) {
        db.includes.insert(
            name.into(),
            IncludeEntry {
                name: name.into(),
                direct_includes: deps.iter().map(|d| d.to_string()).collect(),
                own_global_names: (0..values.len()).map(|i| format!("{name}_{i}")).collect(),
                own_globals: values.iter().copied().map(slot).collect(),
                expanded_globals: vec![],
                has_structs: false,
                functions: vec![],
            },
        );
    }

    #[test]
    fn diamond_order_crosses_bitset_words_and_drops_shared_storage() {
        let mut db = IncludeDb::default();
        add(&mut db, "a", &[], &[1]);
        for i in 0..70 {
            add(&mut db, &format!("dummy{i}"), &[], &[]);
        }
        add(&mut db, "left", &["a"], &[2]);
        add(&mut db, "wrap", &["a"], &[]);
        add(&mut db, "right", &["wrap"], &[3]);
        add(&mut db, "top", &["left", "right"], &[4]);
        let index = PrefixMatcher::new(&db);
        let target = [1, 3, 2, 4, 0].map(slot);
        assert_eq!(
            index.solve(&target),
            PrefixResult::Unique(GlobalIncludeMatch {
                includes: vec!["right".into(), "top".into()],
                matched_slots: 4,
                global_names: ["a_0", "right_0", "left_0", "top_0"]
                    .map(str::to_owned)
                    .to_vec()
            })
        );
        assert_eq!(
            index.solve_bounded(&target, 1, 100),
            PrefixResult::BudgetExceeded
        );
        assert_eq!(
            index.solve_bounded(&target, 100, 1),
            PrefixResult::BudgetExceeded
        );
    }

    #[test]
    fn ambiguity_propagates_through_identical_dependency_states() {
        let mut db = IncludeDb::default();
        add(&mut db, "a", &[], &[1]);
        add(&mut db, "b", &[], &[1]);
        add(&mut db, "c", &[], &[3]);
        assert_eq!(
            PrefixMatcher::new(&db).solve(&[1, 1, 3].map(slot)),
            PrefixResult::Ambiguous
        );
        // A shorter unique path to a previously tied state supersedes it.
        add(&mut db, "c", &["a", "b"], &[3]);
        assert_eq!(
            db.solve_globals_prefix(&[1, 1, 3].map(slot))
                .unwrap()
                .includes,
            ["c"]
        );
    }

    #[test]
    fn missing_and_cyclic_dependencies_disqualify_their_users() {
        let mut db = IncludeDb::default();
        add(&mut db, "a", &["b"], &[1]);
        add(&mut db, "b", &["a"], &[2]);
        add(&mut db, "c", &["unknown"], &[3]);
        assert_eq!(
            PrefixMatcher::new(&db).solve(&[2, 1, 3].map(slot)),
            PrefixResult::NoMatch
        );
    }

    // Independent oracle: expand all directive lists from scratch, without
    // caching or bitsets. Compare the full solution, including tie decisions.
    fn exhaustive(db: &IncludeDb, target: &[SerGlobalSlot]) -> PrefixResult {
        let mut todo = vec![(Vec::<String>::new(), 0)];
        let mut best = (0, Reverse(usize::MAX));
        let mut result = PrefixResult::NoMatch;
        while let Some((path, n)) = todo.pop() {
            for (name, header) in &db.includes {
                if header.own_globals.is_empty() || path.contains(name) {
                    continue;
                }
                let mut includes = path.clone();
                includes.push(name.clone());
                let (slots, global_names) = db.expand_includes(&includes);
                let matched_slots = slots.len();
                if matched_slots <= n || !target.starts_with(&slots) {
                    continue;
                }
                todo.push((includes.clone(), matched_slots));
                let score = (matched_slots, Reverse(includes.len()));
                if score > best {
                    best = score;
                    result = PrefixResult::Unique(GlobalIncludeMatch {
                        includes,
                        matched_slots,
                        global_names,
                    });
                } else if score == best {
                    result = PrefixResult::Ambiguous;
                }
            }
        }
        result
    }

    #[test]
    fn memoized_prefix_matches_exhaustive_search_on_small_dependency_graphs() {
        for mask in 0..8 {
            let mut db = IncludeDb::default();
            add(&mut db, "a", &[], &[0]);
            add(&mut db, "b", if mask & 1 != 0 { &["a"] } else { &[] }, &[1]);
            add(
                &mut db,
                "c",
                if mask & 2 != 0 { &["b", "a"] } else { &[] },
                &[0],
            );
            add(
                &mut db,
                "d",
                if mask & 4 != 0 { &["c", "b"] } else { &[] },
                &[0, 1],
            );
            let matcher = PrefixMatcher::new(&db);
            for n in 1u32..64 {
                let target: Vec<_> = (0..n.ilog2())
                    .map(|i| slot(i64::from((n >> i) & 1)))
                    .collect();
                assert_eq!(
                    matcher.solve(&target),
                    exhaustive(&db, &target),
                    "mask {mask}, n {n}"
                );
            }
        }
    }
}
