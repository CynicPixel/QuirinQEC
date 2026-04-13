//! Quirin: Compiler Infrastructure for Fault-Tolerant Quantum Systems
//!
//! This library provides quantum circuit optimization for stabilizer codes,
//! focusing on CNOT and Hadamard gate minimization using equality saturation
//! and GF(2) matrix synthesis.
//!
//! ## Two-Stage Pipeline
//!
//! Given a CNOT+H circuit:
//!
//! 1. **Equality saturation** (egg): Apply CNOT rewrite rules (R6-R10) and
//!    state-aware rules (R4/R5) to reduce gate count globally.
//! 2. **Commutation-DAG grouping + GF(2) synthesis**: Cluster CNOTs that can
//!    reach a common anchor under the full CNOT commutation ruleset
//!    (disjoint, same-control, same-target) — crossing H barriers when
//!    legal — then synthesize each cluster via PMH (greedy fallback).
//!
//! Use [`optimize_circuit`] for the complete pipeline, or call the stages
//! individually via [`optimize_with_egg`] and [`synthesize_via_commuting_groups`].

pub mod circuit;
pub mod rewrite;
pub mod matrix;
pub mod quirk;
pub mod instrumentation;
pub mod export;

pub use circuit::{Circuit, Gate, Qubit, QubitState};
pub use rewrite::{
    optimize_with_egg, optimize_with_egg_instrumented,
    Runner, QuantumCircuit
};
pub use egg::Id;
pub use matrix::{GF2Matrix, matrix_synthesis, optimize_cnot_subcircuit, cnot_sequence_to_matrix};
pub use matrix::unitary::{verify_circuit_equivalence, Complex, ComplexMatrix};
pub use quirk::{parse_quirk_url, parse_quirk_json, to_quirk_url, to_quirk_json, QuirkError};

/// Complete two-stage optimization pipeline for CNOT+H circuits.
///
/// # Stages
/// 1. **Egg rewriting**: Applies CNOT-specific rewrite rules (mirror, commutation,
///    reversal) and H cancellation via equality saturation, plus state-dependent
///    rules R4 (control |0⟩) and R5 (target |+⟩) if initial states are set.
///    Followed by the R4/R5 post-pass that walks the circuit forward tracking
///    known |0⟩/|+⟩ states.
/// 2. **Commutation-DAG grouping + GF(2) synthesis**: Clusters CNOTs into
///    commuting groups (using all three CNOT-CNOT swap rules — disjoint, same
///    control, same target — including across intervening H gates when the H
///    is disjoint from the mover), then runs PMH matrix synthesis per group
///    with greedy fallback.
///
/// # Arguments
/// * `circuit` - The input CNOT+H circuit to optimize
/// * `egg_iterations` - Max iterations for equality saturation (10-20 typical)
///
/// # Returns
/// The optimized circuit with equivalent semantics and (hopefully) fewer gates.
///
/// # Example
/// ```
/// use quirin::*;
///
/// let mut circuit = Circuit::new(3);
/// circuit.add_gate(Gate::CNOT(0, 1));
/// circuit.add_gate(Gate::CNOT(1, 2));
/// circuit.add_gate(Gate::CNOT(0, 1)); // Mirror pattern: 3→2 CNOTs
///
/// let optimized = optimize_circuit(&circuit, 15);
/// assert!(optimized.count_gates().cnot <= circuit.count_gates().cnot);
/// ```
pub fn optimize_circuit(circuit: &Circuit, egg_iterations: usize) -> Circuit {
    println!("=== Quirin Optimization Pipeline ===");
    let original_counts = circuit.count_gates();
    println!("Input:  {} CNOTs, {} H gates ({} total)",
             original_counts.cnot, original_counts.h,
             original_counts.cnot + original_counts.h + original_counts.cz);

    // --- Stage 1: Equality saturation ---
    // R4/R5 fire as egg rules via ZeroQubit/PlusQubit state markers.
    // Propagation rules commute marked CNOTs leftward so R4/R5 can trigger
    // across multiple saturation iterations.
    let after_egg = optimize_with_egg(circuit, egg_iterations);
    let egg_counts = after_egg.count_gates();
    println!("After egg saturation: {} CNOTs, {} H gates", egg_counts.cnot, egg_counts.h);

    // --- Stage 1.5: State-aware R4/R5 post-pass ---
    // Walk the extracted circuit tracking |0⟩/|+⟩ states and prune CNOTs that
    // became identity after egg rearranged gate order.
    let after_r4 = r4_postpass(&after_egg);
    let r4_counts = after_r4.count_gates();
    if r4_counts.cnot < egg_counts.cnot {
        println!("After R4/R5 post-pass: {} CNOTs (removed {})",
                 r4_counts.cnot, egg_counts.cnot - r4_counts.cnot);
    }

    // --- Stage 2: Commutation-DAG grouping + GF(2) synthesis ---
    // Abandon the island abstraction. Cluster CNOTs that can legally
    // reach a common anchor under the full commutation ruleset
    // (disjoint, same control, same target) and synthesize each cluster
    // with PMH.
    let final_circuit = synthesize_via_commuting_groups(&after_r4);

    // Full-pipeline unitary-equivalence assertion. This is the "hot
    // path" wiring — in debug builds every call to `optimize_circuit`
    // cross-checks input and output using the complex-matrix oracle
    // ported from Quirk's `Matrix.js`.
    //
    // Scope: runs only when (a) the circuit is small enough
    // (n ≤ 8 — composing 2ⁿ × 2ⁿ matrices is O(8ⁿ) and blows up fast)
    // and (b) no initial states are declared. With declared states,
    // R4/R5 may legally produce a circuit that's equivalent *under the
    // declared input state* but NOT globally unitarily equivalent — the
    // oracle would reject such output, which is too strict. For
    // state-free circuits, the pipeline must be a true unitary
    // rewrite and any failure here is a real bug.
    #[cfg(debug_assertions)]
    {
        if circuit.num_qubits <= 8 && circuit.initial_states.is_empty() {
            debug_assert!(
                verify_circuit_equivalence(circuit, &final_circuit),
                "optimize_circuit produced a non-equivalent output \
                 (n={} qubits, {} → {} gates): the unitary oracle found \
                 a phase-independent difference between input and output.",
                circuit.num_qubits,
                circuit.gates().len(),
                final_circuit.gates().len(),
            );
        }
    }

    let final_counts = final_circuit.count_gates();
    println!("Final:  {} CNOTs, {} H gates", final_counts.cnot, final_counts.h);

    let cnot_reduction = if original_counts.cnot > 0 {
        100.0 * (1.0 - final_counts.cnot as f64 / original_counts.cnot as f64)
    } else {
        0.0
    };
    println!("CNOT reduction: {:.1}%", cnot_reduction);
    println!("=== Pipeline complete ===\n");

    final_circuit
}

/// State-aware R4/R5 post-pass.
///
/// Walks the circuit in gate order tracking each qubit's known state:
/// - **R4**: CNOT(c, t) with c == |0⟩ is identity — dropped.
/// - **R5**: CNOT(c, t) with t == |+⟩ is identity — dropped.
/// - Non-identity CNOT invalidates the target's state (control unchanged).
/// - H(q) swaps |0⟩ ↔ |+⟩ (and |1⟩ ↔ |-⟩) on its qubit.
///
/// Preserves gate order for everything that survives.
pub fn r4_postpass(circuit: &Circuit) -> Circuit {
    let mut out = Circuit::new(circuit.num_qubits);
    out.initial_states = circuit.initial_states.clone();

    // Local tracked state per qubit, seeded from the circuit's initial states.
    let mut state: Vec<QubitState> = (0..circuit.num_qubits)
        .map(|q| circuit.get_initial_state(q).clone())
        .collect();

    for gate in circuit.gates() {
        match gate {
            Gate::CNOT(c, t) => {
                // R4: control is |0⟩ — CNOT acts as identity.
                if state[*c] == QubitState::Zero {
                    continue;
                }
                // R5: target is |+⟩ — CNOT acts as identity.
                if state[*t] == QubitState::Plus {
                    continue;
                }
                // Otherwise: real CNOT. Target state becomes unknown unless
                // we can reason about the specific control/target combo.
                state[*t] = QubitState::Unknown;
                out.add_gate(gate.clone());
            }
            Gate::H(q) => {
                state[*q] = match state[*q] {
                    QubitState::Zero => QubitState::Plus,
                    QubitState::Plus => QubitState::Zero,
                    QubitState::One => QubitState::Minus,
                    QubitState::Minus => QubitState::One,
                    QubitState::Unknown => QubitState::Unknown,
                };
                out.add_gate(gate.clone());
            }
            Gate::CZ(a, b) => {
                // CZ leaves |0⟩ and |+⟩ unchanged only when both are |0⟩ or similar;
                // conservatively invalidate both qubits.
                state[*a] = QubitState::Unknown;
                state[*b] = QubitState::Unknown;
                out.add_gate(gate.clone());
            }
        }
    }

    out
}

/// Two CNOTs commute iff any of the three valid CNOT-CNOT swap rules holds:
/// - their qubit supports are disjoint (free slider),
/// - they share the same control qubit, or
/// - they share the same target qubit.
///
/// They do NOT commute iff control-of-one equals target-of-other.
fn cnots_commute(a: &Gate, b: &Gate) -> bool {
    match (a, b) {
        (Gate::CNOT(c1, t1), Gate::CNOT(c2, t2)) => {
            let disjoint = c1 != c2 && c1 != t2 && t1 != c2 && t1 != t2;
            let same_control = c1 == c2;
            let same_target = t1 == t2;
            disjoint || same_control || same_target
        }
        _ => false,
    }
}

/// A CNOT can slide past a gate `g` iff:
/// - `g` is another CNOT and `cnots_commute` accepts the pair, OR
/// - `g` is any other gate (H, CZ) and every qubit of `g` is outside the
///   CNOT's support (disjoint).
fn cnot_commutes_past(cnot: &Gate, g: &Gate) -> bool {
    match g {
        Gate::CNOT(_, _) => cnots_commute(cnot, g),
        _ => cnot.is_disjoint(g),
    }
}

/// Check whether the set of CNOT indices in `group` can be legally gathered
/// at the anchor position (the max index in the group), i.e. each group CNOT
/// slides from its original position to the anchor past every intervening
/// gate using only valid commutations.
///
/// This is a forward walk: for each CNOT at index `i < anchor`, we verify
/// every gate strictly between `i` and `anchor` commutes past the mover. If
/// the intervening gate is another CNOT in the same group, it is ignored
/// (the group is moving as a block — pairwise rule applied during merge
/// already guaranteed intra-group commutation).
fn group_is_consolidatable(group: &[usize], gates: &[Gate]) -> bool {
    if group.len() <= 1 {
        return true;
    }
    let anchor = *group.iter().max().unwrap();
    let in_group: std::collections::HashSet<usize> = group.iter().copied().collect();

    for &idx in group {
        if idx == anchor {
            continue;
        }
        let mover = &gates[idx];
        for k in (idx + 1)..anchor {
            if in_group.contains(&k) {
                // Another group member — already guaranteed commutable with
                // `mover` by the pairwise merge rule.
                continue;
            }
            if !cnot_commutes_past(mover, &gates[k]) {
                return false;
            }
        }
    }
    true
}

/// Check whether two groups can merge into a single cluster that can
/// legally be consolidated at the max-index anchor of the union.
///
/// Requirements:
/// 1. Every pair (x ∈ A, y ∈ B) must be CNOT-CNOT commutable under
///    `cnots_commute` — this is the full three-rule check, not just
///    disjoint.
/// 2. The merged group's block move must be consolidatable past every
///    non-member gate in the span (see `group_is_consolidatable`).
fn groups_can_merge(a: &[usize], b: &[usize], gates: &[Gate]) -> bool {
    // Pairwise commutation between A and B (full CNOT ruleset, incl. shared
    // control / shared target — this is what lets CNOTs cross H barriers).
    for &i in a {
        for &j in b {
            if !cnots_commute(&gates[i], &gates[j]) {
                return false;
            }
        }
    }
    // Block consolidation check on the union.
    let mut merged: Vec<usize> = a.iter().chain(b.iter()).copied().collect();
    merged.sort();
    group_is_consolidatable(&merged, gates)
}

/// Compute commuting CNOT groups via greedy largest-first merging.
///
/// Starts with one group per CNOT index. On each round, finds the pair of
/// groups whose merge maximizes combined size (ties broken by total distinct
/// qubits touched for more PMH leverage) and merges them. Stops at fixpoint.
///
/// Returns groups as sorted vectors of CNOT indices (non-CNOT gate indices
/// are never included).
pub fn commuting_cnot_groups(gates: &[Gate]) -> Vec<Vec<usize>> {
    let cnot_indices: Vec<usize> = (0..gates.len())
        .filter(|&i| matches!(gates[i], Gate::CNOT(_, _)))
        .collect();

    let mut groups: Vec<Vec<usize>> = cnot_indices.iter().map(|&i| vec![i]).collect();

    loop {
        let mut best: Option<(usize, usize)> = None;
        let mut best_size = 0usize;
        let mut best_qubits = 0usize;

        for i in 0..groups.len() {
            for j in (i + 1)..groups.len() {
                if groups_can_merge(&groups[i], &groups[j], gates) {
                    let combined = groups[i].len() + groups[j].len();
                    if combined < best_size {
                        continue;
                    }
                    // Tie-breaker: total distinct qubits touched after merge.
                    let mut qset = std::collections::HashSet::new();
                    for &idx in groups[i].iter().chain(groups[j].iter()) {
                        for q in gates[idx].qubits() {
                            qset.insert(q);
                        }
                    }
                    let qubits = qset.len();
                    if combined > best_size
                        || (combined == best_size && qubits > best_qubits)
                    {
                        best_size = combined;
                        best_qubits = qubits;
                        best = Some((i, j));
                    }
                }
            }
        }

        match best {
            Some((i, j)) => {
                // Remove higher index first to keep `i` valid.
                let gj = groups.remove(j);
                groups[i].extend(gj);
                groups[i].sort();
            }
            None => break,
        }
    }

    groups
}

/// Stage 2 entry point: cluster CNOTs via commutation grouping and
/// synthesize each cluster with GF(2) matrix synthesis (PMH primary,
/// greedy fallback), emitting the synthesized block at the cluster's
/// anchor position (max index in the group).
///
/// Non-CNOT gates (H, CZ) are emitted in their original order; CNOT indices
/// that are not anchors are skipped because their contribution is absorbed
/// by the anchor's synthesized block.
pub fn synthesize_via_commuting_groups(circuit: &Circuit) -> Circuit {
    let gates = circuit.gates();
    let groups = commuting_cnot_groups(gates);

    println!("Commuting CNOT groups: {}", groups.len());

    // Map every CNOT index → (group id, anchor index).
    let mut group_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut anchor_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for (gid, group) in groups.iter().enumerate() {
        let anchor = *group.iter().max().unwrap();
        for &idx in group {
            group_of.insert(idx, gid);
            anchor_of.insert(idx, anchor);
        }
    }

    // Synthesize each group: build its matrix from original order and run
    // the reduction pipeline. Regression guard: only accept if gate count
    // does not increase.
    let synthesized: Vec<Vec<Gate>> = groups
        .iter()
        .map(|group| {
            let mut sorted = group.clone();
            sorted.sort();
            let block: Vec<Gate> = sorted.iter().map(|&i| gates[i].clone()).collect();
            let optimized = optimize_cnot_subcircuit(&block, circuit.num_qubits);

            // GF(2) equivalence check in debug builds.
            #[cfg(debug_assertions)]
            {
                let m_before = cnot_sequence_to_matrix(&block, circuit.num_qubits);
                let m_after = cnot_sequence_to_matrix(&optimized, circuit.num_qubits);
                debug_assert_eq!(
                    m_before, m_after,
                    "GF(2) synthesis changed circuit semantics for group {:?}",
                    sorted
                );
            }

            if optimized.len() <= block.len() {
                if optimized.len() < block.len() {
                    println!(
                        "  Group of {} CNOTs → {} CNOTs (saved {})",
                        block.len(),
                        optimized.len(),
                        block.len() - optimized.len()
                    );
                }
                optimized
            } else {
                block
            }
        })
        .collect();

    // Walk the original gate list. Non-CNOT gates pass through in order.
    // CNOT gates: emit only at their anchor position (replaced by their
    // group's synthesized block); otherwise skip.
    let mut out = Circuit::new(circuit.num_qubits);
    out.initial_states = circuit.initial_states.clone();

    for (i, g) in gates.iter().enumerate() {
        match g {
            Gate::CNOT(_, _) => {
                let gid = group_of[&i];
                if anchor_of[&i] == i {
                    for sg in &synthesized[gid] {
                        out.add_gate(sg.clone());
                    }
                }
                // non-anchor CNOTs: skip (absorbed at anchor)
            }
            _ => out.add_gate(g.clone()),
        }
    }

    out
}

/// Telemetry-friendly variant of [`synthesize_via_commuting_groups`].
///
/// Returns the optimized circuit plus a [`Stage2Stats`] record describing
/// the number of groups produced and the total CNOT count before/after
/// synthesis. This is used by the web-server Stage 2 endpoint.
pub fn synthesize_via_commuting_groups_instrumented(
    circuit: &Circuit,
) -> (Circuit, Stage2Stats) {
    let gates = circuit.gates();
    let groups = commuting_cnot_groups(gates);

    let mut group_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut anchor_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for (gid, group) in groups.iter().enumerate() {
        let anchor = *group.iter().max().unwrap();
        for &idx in group {
            group_of.insert(idx, gid);
            anchor_of.insert(idx, anchor);
        }
    }

    let mut cnots_in: usize = 0;
    let mut cnots_out: usize = 0;

    let synthesized: Vec<Vec<Gate>> = groups
        .iter()
        .map(|group| {
            let mut sorted = group.clone();
            sorted.sort();
            let block: Vec<Gate> = sorted.iter().map(|&i| gates[i].clone()).collect();
            let optimized = optimize_cnot_subcircuit(&block, circuit.num_qubits);
            cnots_in += block.len();
            let chosen = if optimized.len() <= block.len() {
                optimized
            } else {
                block
            };
            cnots_out += chosen.len();
            chosen
        })
        .collect();

    let mut out = Circuit::new(circuit.num_qubits);
    out.initial_states = circuit.initial_states.clone();
    for (i, g) in gates.iter().enumerate() {
        match g {
            Gate::CNOT(_, _) => {
                let gid = group_of[&i];
                if anchor_of[&i] == i {
                    for sg in &synthesized[gid] {
                        out.add_gate(sg.clone());
                    }
                }
            }
            _ => out.add_gate(g.clone()),
        }
    }

    let stats = Stage2Stats {
        group_count: groups.len(),
        largest_group_size: groups.iter().map(|g| g.len()).max().unwrap_or(0),
        cnot_count_before_synthesis: cnots_in,
        cnot_count_after_synthesis: cnots_out,
    };

    (out, stats)
}

/// Summary statistics from commutation-grouping + GF(2) synthesis.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Stage2Stats {
    pub group_count: usize,
    pub largest_group_size: usize,
    pub cnot_count_before_synthesis: usize,
    pub cnot_count_after_synthesis: usize,
}

#[cfg(test)]
mod tests;
