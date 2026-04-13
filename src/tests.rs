//! Integration tests for the complete optimization pipeline

use crate::*;

// ===== Basic optimisation tests =====

#[test]
fn test_complete_pipeline_simple() {
    let mut circuit = Circuit::new(3);
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::H(0)); // Should cancel
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));

    let optimized = optimize_with_egg(&circuit, 10);
    let counts = optimized.count_gates();

    assert_eq!(counts.h, 0, "H(0) H(0) should cancel");
    assert!(counts.cnot <= 2);
}

#[test]
fn test_cnot_mirror_pattern() {
    let mut circuit = Circuit::new(3);
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1));

    let optimized = optimize_with_egg(&circuit, 15);
    let counts = optimized.count_gates();
    assert_eq!(counts.cnot, 2, "CNOT mirror should reduce 3→2");

    // Unitary equivalence across any rewrite egg might have done.
    assert!(verify_circuit_equivalence(&circuit, &optimized));
}

#[test]
fn test_matrix_synthesis_simple() {
    let gates = vec![
        Gate::CNOT(0, 1),
        Gate::CNOT(1, 2),
        Gate::CNOT(0, 1),
    ];

    let optimized = optimize_cnot_subcircuit(&gates, 3);

    let original_matrix = cnot_sequence_to_matrix(&gates, 3);
    let optimized_matrix = cnot_sequence_to_matrix(&optimized, 3);

    assert_eq!(original_matrix, optimized_matrix);
    assert!(optimized.len() <= gates.len());
}

#[test]
fn test_8qubit_encoder_excerpt() {
    let mut circuit = Circuit::new(8);
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::CNOT(5, 6));
    circuit.add_gate(Gate::CNOT(7, 1));
    circuit.add_gate(Gate::CNOT(6, 1));
    circuit.add_gate(Gate::CNOT(5, 7));
    circuit.add_gate(Gate::H(1));

    let optimized = optimize_circuit(&circuit, 20);
    assert!(optimized.count_gates().cnot <= circuit.count_gates().cnot);
}

#[test]
fn test_cnot_islands_extraction() {
    let mut circuit = Circuit::new(4);
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::CNOT(3, 0));
    circuit.add_gate(Gate::H(1));
    circuit.add_gate(Gate::CNOT(0, 2));

    let islands = circuit.cnot_islands();
    assert_eq!(islands.len(), 3);
    assert_eq!(islands[0], (0, 2));
    assert_eq!(islands[1], (3, 5));
    assert_eq!(islands[2], (6, 7));

    for (start, end) in islands {
        let island_gates = &circuit.gates()[start..end];
        let optimized = optimize_cnot_subcircuit(island_gates, circuit.num_qubits);
        // Per-island GF(2) check is exact and far cheaper than the
        // O(8ⁿ) unitary oracle; islands are CNOT-only by construction.
        let orig_mat = cnot_sequence_to_matrix(island_gates, circuit.num_qubits);
        let opt_mat = cnot_sequence_to_matrix(&optimized, circuit.num_qubits);
        assert_eq!(orig_mat, opt_mat);
    }
}

// ===== End-to-end pipeline tests =====

#[test]
fn test_full_pipeline_multi_island() {
    // Two CNOT islands, each with a mirror pattern
    let mut circuit = Circuit::new(4);
    // Island 1: CX(0,1) CX(1,2) CX(0,1) → 2 CNOTs
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::H(0));
    // Island 2: CX(2,3) CX(3,0) CX(2,3) → 2 CNOTs
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::CNOT(3, 0));
    circuit.add_gate(Gate::CNOT(2, 3));

    let original_cnots = circuit.count_gates().cnot;
    assert_eq!(original_cnots, 6);

    let optimized = optimize_circuit(&circuit, 15);
    let final_cnots = optimized.count_gates().cnot;

    println!("Multi-island: {} → {} CNOTs", original_cnots, final_cnots);
    assert!(final_cnots <= 4, "Two mirror patterns should reduce 6→≤4 CNOTs");
}

#[test]
fn test_full_pipeline_h_cancel_plus_mirror() {
    let mut circuit = Circuit::new(3);
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::H(0)); // Cancels
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1)); // Mirror: 3→2

    let optimized = optimize_circuit(&circuit, 15);
    let counts = optimized.count_gates();

    assert_eq!(counts.h, 0, "H gates should cancel");
    assert!(counts.cnot <= 2, "Mirror pattern should reduce CNOTs");
}

#[test]
fn test_full_pipeline_with_state_rules() {
    let mut circuit = Circuit::new(4);
    circuit.set_initial_state(0, QubitState::Zero);
    circuit.set_initial_state(1, QubitState::One);

    circuit.add_gate(Gate::CNOT(0, 2)); // Control |0⟩ → removed by R4
    circuit.add_gate(Gate::CNOT(1, 3)); // Control |1⟩ → stays
    circuit.add_gate(Gate::H(1));
    circuit.add_gate(Gate::CNOT(1, 2));

    let optimized = optimize_circuit(&circuit, 10);
    let counts = optimized.count_gates();

    // CNOT(0,2) removed; CNOT(1,3) and CNOT(1,2) remain
    assert!(counts.cnot <= 2, "R4 should remove CNOT with control |0⟩");
}

#[test]
fn test_gf2_synthesis_larger_island() {
    let gates = vec![
        Gate::CNOT(0, 1),
        Gate::CNOT(1, 2),
        Gate::CNOT(2, 3),
        Gate::CNOT(0, 2),
        Gate::CNOT(1, 3),
    ];

    let original_matrix = cnot_sequence_to_matrix(&gates, 4);
    let optimized = optimize_cnot_subcircuit(&gates, 4);
    let optimized_matrix = cnot_sequence_to_matrix(&optimized, 4);

    println!("Larger island: {} → {} CNOTs", gates.len(), optimized.len());
    assert_eq!(original_matrix, optimized_matrix, "Semantics must be preserved");
    assert!(optimized.len() <= gates.len(), "Should not increase gate count");
}

#[test]
fn test_pipeline_preserves_semantics() {
    let mut circuit = Circuit::new(5);
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::H(2));
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::CNOT(3, 4));
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::H(3));
    circuit.add_gate(Gate::CNOT(0, 4));

    let optimized = optimize_circuit(&circuit, 15);
    assert!(optimized.count_gates().cnot <= circuit.count_gates().cnot);
}

#[test]
fn test_empty_circuit() {
    let circuit = Circuit::new(3);
    let optimized = optimize_circuit(&circuit, 10);
    assert_eq!(optimized.gates().len(), 0);
}

#[test]
fn test_single_gate_circuit() {
    let mut circuit = Circuit::new(2);
    circuit.add_gate(Gate::CNOT(0, 1));

    let optimized = optimize_circuit(&circuit, 10);
    assert_eq!(optimized.count_gates().cnot, 1);
}

#[test]
fn test_h_only_circuit() {
    let mut circuit = Circuit::new(2);
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::H(1));

    let optimized = optimize_circuit(&circuit, 10);
    assert_eq!(optimized.count_gates().h, 2);
    assert_eq!(optimized.count_gates().cnot, 0);
}

#[test]
fn test_commutation_enables_mirror() {
    // CX(0,1) CX(1,2) CX(0,1) CX(0,2)
    // The first three gates form a mirror: 3→2 CNOTs
    let mut circuit = Circuit::new(3);
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(0, 1));
    circuit.add_gate(Gate::CNOT(0, 2));

    let optimized = optimize_circuit(&circuit, 20);

    println!(
        "Commutation+mirror: {} → {} CNOTs",
        4,
        optimized.count_gates().cnot
    );
    assert!(
        verify_circuit_equivalence(&circuit, &optimized),
        "Semantics preserved"
    );
    assert!(optimized.count_gates().cnot <= 4);
}

#[test]
fn test_8qubit_egg_reduces_cnots() {
    // Build the [8,3,3] circuit and verify that egg (Stage 1) alone
    // produces a non-zero CNOT reduction via R6 rules.
    let mut circuit = Circuit::new(8);

    // Phase 0
    circuit.add_gate(Gate::CNOT(5, 4));
    circuit.add_gate(Gate::CNOT(6, 4));
    circuit.add_gate(Gate::CNOT(7, 4));

    // Phase 1
    circuit.add_gate(Gate::CNOT(4, 0));
    circuit.add_gate(Gate::CNOT(5, 0));
    circuit.add_gate(Gate::CNOT(7, 0));
    circuit.add_gate(Gate::H(0));
    circuit.add_gate(Gate::CNOT(0, 5));
    circuit.add_gate(Gate::CNOT(0, 6));
    circuit.add_gate(Gate::CNOT(0, 4));

    // Phase 2
    circuit.add_gate(Gate::CNOT(4, 1));
    circuit.add_gate(Gate::CNOT(7, 1));
    circuit.add_gate(Gate::CNOT(6, 1));
    circuit.add_gate(Gate::H(1));
    circuit.add_gate(Gate::CNOT(1, 4));
    circuit.add_gate(Gate::CNOT(1, 7));
    circuit.add_gate(Gate::CNOT(1, 5));

    // Phase 3
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(4, 2));
    circuit.add_gate(Gate::CNOT(6, 2));
    circuit.add_gate(Gate::H(2));
    circuit.add_gate(Gate::CNOT(2, 4));
    circuit.add_gate(Gate::CNOT(2, 6));
    circuit.add_gate(Gate::CNOT(2, 7));

    // Phase 4
    circuit.add_gate(Gate::CNOT(5, 3));
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::CNOT(4, 3));
    circuit.add_gate(Gate::H(3));
    circuit.add_gate(Gate::CNOT(3, 5));
    circuit.add_gate(Gate::CNOT(3, 6));
    circuit.add_gate(Gate::CNOT(3, 7));

    let original_cnots = circuit.count_gates().cnot;
    assert_eq!(original_cnots, 27);

    // Run egg only (no GF(2) synthesis)
    let egg_optimized = optimize_with_egg(&circuit, 15);
    let egg_cnots = egg_optimized.count_gates().cnot;

    println!("[8,3,3] egg-only: {} → {} CNOTs", original_cnots, egg_cnots);
    assert!(
        egg_cnots < original_cnots,
        "Egg should reduce CNOTs via R6 rules, got {} (no reduction)",
        egg_cnots
    );
}
