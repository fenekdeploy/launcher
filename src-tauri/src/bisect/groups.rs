//! The mods of a search and what each needs: a mod is never started
//! without what it needs, so every run turns on a set of mods with all they
//! need, and mods that need each other in a circle are one group.
//!
//! Needs come from the jars themselves (`depends` of `fabric.mod.json` and
//! `quilt.mod.json`, `mandatory` of `mods.toml`, through `mod_meta`) and from the
//! catalog's `requires` of the files it put in. A library that many mods need
//! stays on while the others are searched and is searched last.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The most jars a search takes; more is no installation a search helps.
pub const MAX_UNITS: usize = links::MAX_JARS;
/// The most needs kept for one jar, and in all.
const MAX_NEEDS_PER_UNIT: usize = links::MAX_NEEDS_PER_JAR;
const MAX_EDGES: usize = links::MAX_EDGES;
/// A jar this many others need is a common library.
pub const COMMON_NEEDED_BY: usize = 3;

use crate::mods::links;
pub(crate) use crate::mods::links::{UnitInfo, clean_id};

/// The jars of a search, what each needs and how they are grouped. Units are
/// indexes into the search's file list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Graph {
    /// For each unit, the units it needs.
    pub needs: Vec<Vec<u32>>,
    /// Units that need each other in a circle, as one group; every unit is in
    /// exactly one.
    pub groups: Vec<Vec<u32>>,
    /// The groups that are common libraries.
    pub common: Vec<u32>,
    /// Units that give a mod nearly every other one needs (the loader's API).
    pub kept: Vec<u32>,
}

impl Graph {
    /// Builds the graph of `units`; IDs and projects nobody gives are left out.
    pub fn build(units: &[UnitInfo]) -> Self {
        let n = units.len().min(MAX_UNITS);
        let units = &units[..n];
        let needs = links::needs_of(units);
        let groups = circles(&needs);
        let kept_ids = crate::launch::crash::fix::KEPT;
        let kept = (0..n as u32)
            .filter(|&u| {
                units[u as usize]
                    .ids
                    .iter()
                    .filter_map(|id| clean_id(id))
                    .any(|id| kept_ids.contains(&id.as_str()))
            })
            .collect();
        let mut graph = Self {
            needs,
            groups,
            common: Vec::new(),
            kept,
        };
        graph.common = graph.find_common();
        graph
    }

    /// Adds that `from` needs `to`, learned from a run (a loader said a mod is
    /// missing), and groups again. False when it was known or is no new need.
    pub fn learn(&mut self, from: u32, to: u32) -> bool {
        let units = self.needs.len();
        let Some(list) = self.needs.get_mut(from as usize) else {
            return false;
        };
        if from == to
            || to as usize >= units
            || list.contains(&to)
            || list.len() >= MAX_NEEDS_PER_UNIT
        {
            return false;
        }
        list.push(to);
        list.sort_unstable();
        self.groups = circles(&self.needs);
        self.common = self.find_common();
        true
    }

    fn find_common(&self) -> Vec<u32> {
        let n = self.needs.len();
        let mut needed_by = vec![0usize; n];
        for list in &self.needs {
            for &to in list {
                needed_by[to as usize] += 1;
            }
        }
        let mut common: BTreeSet<u32> = (0..n as u32)
            .filter(|&u| needed_by[u as usize] >= COMMON_NEEDED_BY || self.kept.contains(&u))
            .collect();
        // What a common library needs is common too.
        common = self.closure_of_units(common.iter().copied());
        let group_of = self.group_of();
        let mut groups: Vec<u32> = common.iter().map(|&u| group_of[u as usize]).collect();
        groups.sort_unstable();
        groups.dedup();
        // Never everything: then nothing would be searched.
        if groups.len() == self.groups.len() {
            return Vec::new();
        }
        groups
    }

    /// The group of each unit.
    pub fn group_of(&self) -> Vec<u32> {
        let mut of = vec![0u32; self.needs.len()];
        for (g, units) in self.groups.iter().enumerate() {
            for &u in units {
                of[u as usize] = g as u32;
            }
        }
        of
    }

    fn closure_of_units(&self, start: impl Iterator<Item = u32>) -> BTreeSet<u32> {
        let mut on: BTreeSet<u32> = BTreeSet::new();
        let mut stack: Vec<u32> = start.collect();
        while let Some(u) = stack.pop() {
            if (u as usize) < self.needs.len() && on.insert(u) {
                stack.extend(self.needs[u as usize].iter().copied());
            }
        }
        on
    }

    /// The units on when `groups` are: theirs and everything they need.
    pub fn closure(&self, groups: &[u32]) -> BTreeSet<u32> {
        self.closure_of_units(
            groups
                .iter()
                .filter_map(|&g| self.groups.get(g as usize))
                .flatten()
                .copied(),
        )
    }

    /// The groups that `groups` need, without themselves.
    pub fn needed_by(&self, groups: &[u32]) -> Vec<u32> {
        let of = self.group_of();
        let needed: BTreeSet<u32> = self
            .closure(groups)
            .into_iter()
            .map(|u| of[u as usize])
            .filter(|g| !groups.contains(g))
            .collect();
        needed.into_iter().collect()
    }

    /// The groups that are not common libraries.
    pub fn searched(&self) -> Vec<u32> {
        (0..self.groups.len() as u32)
            .filter(|g| !self.common.contains(g))
            .collect()
    }

    /// Whether it is one [`Graph::build`] could make for `units` units: every
    /// index in range and every unit in one group. For a graph read back from
    /// a file.
    pub fn is_sound(&self, units: usize) -> bool {
        if self.needs.len() != units || units > MAX_UNITS {
            return false;
        }
        let edges: usize = self.needs.iter().map(Vec::len).sum();
        if edges > MAX_EDGES + MAX_NEEDS_PER_UNIT * 64
            || self
                .needs
                .iter()
                .any(|l| l.len() > MAX_NEEDS_PER_UNIT || l.iter().any(|&t| t as usize >= units))
        {
            return false;
        }
        let mut seen = vec![false; units];
        for group in &self.groups {
            if group.is_empty() {
                return false;
            }
            for &u in group {
                if u as usize >= units || std::mem::replace(&mut seen[u as usize], true) {
                    return false;
                }
            }
        }
        seen.iter().all(|s| *s)
            && self.common.len() < self.groups.len().max(1)
            && self
                .common
                .iter()
                .all(|&g| (g as usize) < self.groups.len())
            && self.common.windows(2).all(|w| w[0] < w[1])
            && self.kept.iter().all(|&u| (u as usize) < units)
    }
}

/// The strongly connected parts of the needs, in a stable order (Kosaraju,
/// without recursion: a deep chain of needs never overflows the stack).
fn circles(needs: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let n = needs.len();
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    for start in 0..n {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![(start, 0usize)];
        while let Some((u, next)) = stack.last_mut() {
            let u = *u;
            if let Some(&to) = needs[u].get(*next) {
                *next += 1;
                if !seen[to as usize] {
                    seen[to as usize] = true;
                    stack.push((to as usize, 0));
                }
            } else {
                order.push(u);
                stack.pop();
            }
        }
    }
    let mut back: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (u, list) in needs.iter().enumerate() {
        for &to in list {
            back[to as usize].push(u as u32);
        }
    }
    let mut part = vec![usize::MAX; n];
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for &start in order.iter().rev() {
        if part[start] != usize::MAX {
            continue;
        }
        let g = groups.len();
        let mut members = Vec::new();
        let mut stack = vec![start];
        part[start] = g;
        while let Some(u) = stack.pop() {
            members.push(u as u32);
            for &from in &back[u] {
                if part[from as usize] == usize::MAX {
                    part[from as usize] = g;
                    stack.push(from as usize);
                }
            }
        }
        members.sort_unstable();
        groups.push(members);
    }
    // By their first unit, so the same folder gives the same groups.
    groups.sort_unstable_by_key(|g| g[0]);
    groups
}
