//! Quirin: Compiler Infrastructure for Fault-Tolerant Quantum Systems
//!
//! This library provides quantum circuit optimization for stabilizer codes,
//! focusing on CNOT and Hadamard gate minimization using equality saturation
//! and GF(2) matrix synthesis.
//!
//! ## Two-Stage Pipeline
//!
//! Given a CNOT+H circuit (CNOT islands separated by Hadamard gates):
//!
//! 1. **Equality saturation** (egg): Apply CNOT rewrite rules (R6-R10) to
//!    reduce gate count globally across the circuit.
//! 2. **GF(2) matrix synthesis**: For each CNOT-only island, encode as an
//!    n×n binary matrix, reduce via greedy heuristic + Gaussian elimination,
//!    then synthesize a minimal CNOT sequence.
//!
//! Use [`optimize_circuit`] for the complete pipeline, or call the stages
//! individually via [`optimize_with_egg`] and [`optimize_cnot_subcircuit`].

pub mod circuit;
pub mod rewrite;
pub mod matrix;

pub use circuit::{Circuit, Gate, Qubit, QubitState};
pub use rewrite::{optimize_with_egg, optimize_with_phased_saturation, apply_state_dependent_rules};
pub use matrix::{GF2Matrix, matrix_synthesis, optimize_cnot_subcircuit, cnot_sequence_to_matrix};

/// Complete two-stage optimization pipeline for CNOT+H circuits.
///
/// # Stages
/// 1. **Egg rewriting**: Applies CNOT-specific rewrite rules (mirror, commutation,
///    reversal) and H cancellation via equality saturation, plus state-dependent
///    rules R4 (control |0⟩) and R5 (target |+⟩) if initial states are set.
/// 2. **GF(2) synthesis**: Extracts CNOT islands (maximal CNOT-only subcircuits
///    separated by H gates), encodes each as a GF(2) matrix, and synthesizes an
///    optimized CNOT sequence using greedy reduction with Gaussian fallback.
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
    
    // --- Stage 1: Equality saturation (phased) ---
    // Split iterations: 70% commutation, 30% reduction (based on associativity dominance)
    let comm_iters = (egg_iterations as f64 * 0.7) as usize;
    let reduce_iters = egg_iterations - comm_iters;
    let after_egg = optimize_with_phased_saturation(circuit, comm_iters, reduce_iters);
    let egg_counts = after_egg.count_gates();
    println!("After phased saturation: {} CNOTs, {} H gates", egg_counts.cnot, egg_counts.h);

    // --- Stage 1b: State-dependent rules (R4/R5) ---
    let mut after_r45 = after_egg.clone();
    after_r45.initial_states = circuit.initial_states.clone();
    apply_state_dependent_rules(&mut after_r45);
    let r45_counts = after_r45.count_gates();
    if r45_counts.cnot < egg_counts.cnot {
        println!("After R4/R5: {} CNOTs ({} removed)",
                 r45_counts.cnot, egg_counts.cnot - r45_counts.cnot);
    }
    let after_egg = after_r45;  // Use R4/R5-optimized version

    // --- Stage 2: GF(2) matrix synthesis per CNOT island ---
    let islands = after_egg.cnot_islands();
    println!("CNOT islands found: {}", islands.len());
    
    let mut final_circuit = Circuit::new(circuit.num_qubits);
    final_circuit.initial_states = after_egg.initial_states.clone();
    let mut gate_idx = 0;
    
    for (start, end) in &islands {
        // Copy non-CNOT gates before this island
        while gate_idx < *start {
            final_circuit.add_gate(after_egg.gates()[gate_idx].clone());
            gate_idx += 1;
        }
        
        // Optimize the CNOT island via GF(2) synthesis
        let island_gates = &after_egg.gates()[*start..*end];
        let island_cnots = island_gates.len();
        
        let optimized_island = optimize_cnot_subcircuit(island_gates, circuit.num_qubits);
        let new_cnots = optimized_island.len();

        // Only use GF(2) result if it doesn't increase gate count
        let use_optimized = new_cnots <= island_cnots;

        if island_cnots != new_cnots {
            println!("  Island [{}, {}): {} → {} CNOTs{}", start, end, island_cnots, new_cnots,
                     if !use_optimized { " (keeping original)" } else { "" });
        }

        // Verify equivalence: the GF(2) matrices must match
        #[cfg(debug_assertions)]
        if use_optimized {
            let original_matrix = cnot_sequence_to_matrix(island_gates, circuit.num_qubits);
            let optimized_matrix = cnot_sequence_to_matrix(&optimized_island, circuit.num_qubits);
            debug_assert_eq!(
                original_matrix, optimized_matrix,
                "GF(2) synthesis changed circuit semantics in island [{}, {})",
                start, end
            );
        }

        let gates_to_add = if use_optimized { &optimized_island } else { island_gates };
        for gate in gates_to_add {
            final_circuit.add_gate(gate.clone());
        }
        gate_idx = *end;
    }
    
    // Copy remaining gates after the last island
    while gate_idx < after_egg.gates().len() {
        final_circuit.add_gate(after_egg.gates()[gate_idx].clone());
        gate_idx += 1;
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

/// Verify that two CNOT-only gate sequences are equivalent by comparing
/// their GF(2) matrix representations.
pub fn verify_cnot_equivalence(original: &[Gate], optimized: &[Gate], num_qubits: usize) -> bool {
    let m1 = cnot_sequence_to_matrix(original, num_qubits);
    let m2 = cnot_sequence_to_matrix(optimized, num_qubits);
    m1 == m2
}

#[cfg(test)]
mod tests;
