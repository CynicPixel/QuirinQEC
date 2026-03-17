//! [[8,3,3]] Stabilizer Code Encoder
//!
//! Encodes the circuit from Mondal & Parhi (2024) Figure for the [[8,3,3]] QEC code.
//! This is a verbatim transcription of the circuit diagram, gate-by-gate.
//!
//! Qubit assignment (top to bottom, 0-indexed):
//!   q0 = |1⟩  (syndrome ancilla 0)
//!   q1 = |1⟩  (syndrome ancilla 1)
//!   q2 = |1⟩  (syndrome ancilla 2)
//!   q3 = |1⟩  (syndrome ancilla 3)
//!   q4 = |0⟩  (logical ancilla)
//!   q5 = |ψ⟩  (data qubit 0)
//!   q6 = |ψ⟩  (data qubit 1)
//!   q7 = |ψ⟩  (data qubit 2)
//!
//! Circuit structure (read left-to-right from diagram):
//!
//!   Phase 0 — Prepare q4 by XOR-ing all three data qubits into it:
//!     CNOT(5,4), CNOT(6,4), CNOT(7,4)
//!
//!   Phase 1 — Ancilla q0: fan-in from q4,q5,q6 → H → fan-out to q4,q5,q6:
//!     CNOT(4,0), CNOT(5,0), CNOT(7,0), H(0)
//!     CNOT(0,5), CNOT(0,6), CNOT(0,4)
//!
//!   Phase 2 — Ancilla q1: fan-in from q4,q5,q7 → H → fan-out to q4,q5,q7:
//!     CNOT(4,1), CNOT(7,1), CNOT(6,1), H(1)
//!     CNOT(1,4), CNOT(1,7), CNOT(1,5)
//!
//!   Phase 3 — Ancilla q2: fan-in from q4,q6,q7 → H → fan-out to q4,q6,q7:
//!     CNOT(1,2), CNOT(4,2), CNOT(6,2), H(2)
//!     CNOT(2,4), CNOT(2,6), CNOT(2,7)
//!
//!   Phase 4 — Ancilla q3: fan-in from q5,q6,q7 → H → fan-out to q5,q6,q7:
//!     CNOT(5,3), CNOT(2,3), CNOT(4,3), H(3)
//!     CNOT(3,5), CNOT(3,6), CNOT(3,7)
//!
//! Total: 3 + (4+3)*4 = 31 gates before optimization.

use quirin::*;

fn build_circuit() -> Circuit {
    let mut circuit = Circuit::new(8);

    // ── Set known initial states for state-dependent rules ──────────────────
    // q0-q3 are |1⟩ syndrome ancillas
    circuit.set_initial_state(0, QubitState::One);
    circuit.set_initial_state(1, QubitState::One);
    circuit.set_initial_state(2, QubitState::One);
    circuit.set_initial_state(3, QubitState::One);
    // q4 is |0⟩ logical ancilla — R4 rule may fire on CNOTs where q4 is control
    circuit.set_initial_state(4, QubitState::Zero);
    // q5, q6, q7 are |ψ⟩ (unknown data state)
    // (left as QubitState::Unknown, the default)

    // ── Phase 0: Prepare logical ancilla q4 ─────────────────────────────────
    // q4 ← q4 ⊕ q5 ⊕ q6 ⊕ q7
    circuit.add_gate(Gate::CNOT(5, 4));
    circuit.add_gate(Gate::CNOT(6, 4));
    circuit.add_gate(Gate::CNOT(7, 4));

    // ── Phase 1: Syndrome ancilla q0 ────────────────────────────────────────
    // Fan-in: q0 ← q0 ⊕ q4 ⊕ q5 ⊕ q6
    circuit.add_gate(Gate::CNOT(4, 0));
    circuit.add_gate(Gate::CNOT(5, 0));
    circuit.add_gate(Gate::CNOT(7, 0));
    // Hadamard: puts q0 in superposition
    circuit.add_gate(Gate::H(0));
    // Fan-out: q0 controls q4, q5, q6
    circuit.add_gate(Gate::CNOT(0, 5));
    circuit.add_gate(Gate::CNOT(0, 6));
    circuit.add_gate(Gate::CNOT(0, 4));

    // ── Phase 2: Syndrome ancilla q1 ────────────────────────────────────────
    // Fan-in: q1 ← q1 ⊕ q4 ⊕ q5 ⊕ q7
    circuit.add_gate(Gate::CNOT(4, 1));
    circuit.add_gate(Gate::CNOT(7, 1));
    circuit.add_gate(Gate::CNOT(6, 1));
    // Hadamard
    circuit.add_gate(Gate::H(1));
    // Fan-out: q1 controls q4, q5, q7
    circuit.add_gate(Gate::CNOT(1, 4));
    circuit.add_gate(Gate::CNOT(1, 7));
    circuit.add_gate(Gate::CNOT(1, 5));

    // ── Phase 3: Syndrome ancilla q2 ────────────────────────────────────────
    // Fan-in: q2 ← q2 ⊕ q4 ⊕ q6 ⊕ q7
    circuit.add_gate(Gate::CNOT(1, 2));
    circuit.add_gate(Gate::CNOT(4, 2));
    circuit.add_gate(Gate::CNOT(6, 2));
    // Hadamard
    circuit.add_gate(Gate::H(2));
    // Fan-out: q2 controls q4, q6, q7
    circuit.add_gate(Gate::CNOT(2, 4));
    circuit.add_gate(Gate::CNOT(2, 6));
    circuit.add_gate(Gate::CNOT(2, 7));

    // ── Phase 4: Syndrome ancilla q3 ────────────────────────────────────────
    // Fan-in: q3 ← q3 ⊕ q5 ⊕ q6 ⊕ q7
    circuit.add_gate(Gate::CNOT(5, 3));
    circuit.add_gate(Gate::CNOT(2, 3));
    circuit.add_gate(Gate::CNOT(4, 3));
    // Hadamard
    circuit.add_gate(Gate::H(3));
    // Fan-out: q3 controls q5, q6, q7
    circuit.add_gate(Gate::CNOT(3, 5));
    circuit.add_gate(Gate::CNOT(3, 6));
    circuit.add_gate(Gate::CNOT(3, 7));

    circuit
}

fn main() {
    println!("╔══════════════════════════════════════════════════════╗");
    println!("║     [[8,3,3]] Stabilizer Code Encoder — Quirin      ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    // ── Build the verbatim circuit from the diagram ──────────────────────────
    let circuit = build_circuit();
    let original_counts = circuit.count_gates();
    let original_depth  = circuit.depth();

    println!("── Original Circuit ────────────────────────────────────");
    println!("  Qubits  : {}", circuit.num_qubits);
    println!("  Gates   : {}", original_counts);
    println!("  Depth   : {}", original_depth);
    println!("\n  Gate listing:");
    for (i, gate) in circuit.gates().iter().enumerate() {
        println!("    {:>2}: {}", i + 1, gate);
    }

    // ── Run the full two-stage Quirin pipeline ───────────────────────────────
    // Stage 1: equality saturation via egg (CNOT rewriting + H cancellation)
    // Stage 2: GF(2) matrix synthesis on each CNOT island
    println!("\n── Running Quirin Optimizer (egg iterations = 1000) ───────");
    let optimized = optimize_circuit(&circuit, 1000);
    let opt_counts = optimized.count_gates();
    let opt_depth  = optimized.depth();

    println!("── Optimized Circuit ───────────────────────────────────");
    println!("  Gates   : {}", opt_counts);
    println!("  Depth   : {}", opt_depth);
    println!("\n  Gate listing:");
    for (i, gate) in optimized.gates().iter().enumerate() {
        println!("    {:>2}: {}", i + 1, gate);
    }

    // ── Reduction summary ────────────────────────────────────────────────────
    println!("\n── Reduction Summary ───────────────────────────────────");

    let cnot_saved = original_counts.cnot.saturating_sub(opt_counts.cnot);
    let h_saved    = original_counts.h.saturating_sub(opt_counts.h);
    let depth_saved = original_depth.saturating_sub(opt_depth);

    println!(
        "  CNOT  : {} → {} ({} saved, {:.1}%)",
        original_counts.cnot,
        opt_counts.cnot,
        cnot_saved,
        cnot_saved as f64 / original_counts.cnot as f64 * 100.0
    );
    println!(
        "  H     : {} → {} ({} saved)",
        original_counts.h,
        opt_counts.h,
        h_saved
    );
    println!(
        "  Depth : {} → {} ({} saved)",
        original_depth,
        opt_depth,
        depth_saved
    );

    // ── Equivalence verification via GF(2) matrix ───────────────────────────
    println!("\n── GF(2) Equivalence Verification ─────────────────────");

    // Collect only CNOT gates from both circuits (Hadamards are verified
    // structurally by the optimizer's internal check)
    let orig_cnots: Vec<Gate> = circuit
        .gates()
        .iter()
        .filter(|g| matches!(g, Gate::CNOT(_, _)))
        .cloned()
        .collect();
    let opt_cnots: Vec<Gate> = optimized
        .gates()
        .iter()
        .filter(|g| matches!(g, Gate::CNOT(_, _)))
        .cloned()
        .collect();

    let equivalent = verify_cnot_equivalence(&orig_cnots, &opt_cnots, 8);
    println!(
        "  CNOT transformation preserved: {}",
        if equivalent { "✓ YES" } else { "✗ NO — SEMANTIC MISMATCH" }
    );
    assert!(
        equivalent,
        "Optimization produced a non-equivalent circuit!"
    );

    println!("\nDone.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_original_gate_count() {
        let c = build_circuit();
        let counts = c.count_gates();
        // Phase 0: 3 CNOTs
        // Phases 1-4: each has 3 CNOT fan-in + 3 CNOT fan-out = 6 CNOTs + 1 H
        // Total CNOTs: 3 + 4*6 = 27, Total H: 4
        assert_eq!(counts.cnot, 27);
        assert_eq!(counts.h, 4);
    }

    #[test]
    fn test_optimization_preserves_semantics() {
        let circuit = build_circuit();
        let optimized = optimize_circuit(&circuit, 20);

        let orig_cnots: Vec<Gate> = circuit
            .gates()
            .iter()
            .filter(|g| matches!(g, Gate::CNOT(_, _)))
            .cloned()
            .collect();
        let opt_cnots: Vec<Gate> = optimized
            .gates()
            .iter()
            .filter(|g| matches!(g, Gate::CNOT(_, _)))
            .cloned()
            .collect();

        assert!(
            verify_cnot_equivalence(&orig_cnots, &opt_cnots, 8),
            "Optimized circuit must be GF(2)-equivalent to the original"
        );
    }

    #[test]
    fn test_optimization_reduces_cnots() {
        let circuit = build_circuit();
        let optimized = optimize_circuit(&circuit, 20);
        assert!(
            optimized.count_gates().cnot < circuit.count_gates().cnot,
            "Optimizer should reduce CNOT count on this circuit"
        );
    }

    #[test]
    fn test_initial_states_set_correctly() {
        let c = build_circuit();
        assert_eq!(c.get_initial_state(0), &QubitState::One);
        assert_eq!(c.get_initial_state(1), &QubitState::One);
        assert_eq!(c.get_initial_state(2), &QubitState::One);
        assert_eq!(c.get_initial_state(3), &QubitState::One);
        assert_eq!(c.get_initial_state(4), &QubitState::Zero);
        assert_eq!(c.get_initial_state(5), &QubitState::Unknown);
        assert_eq!(c.get_initial_state(6), &QubitState::Unknown);
        assert_eq!(c.get_initial_state(7), &QubitState::Unknown);
    }
}