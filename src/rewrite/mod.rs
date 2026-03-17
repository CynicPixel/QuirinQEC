//! CNOT-Focused Equality Saturation for H-Separated Circuits
//!
//! This module implements equality saturation specifically for circuits that are
//! already in H-separated form (CNOT islands separated by Hadamard gates).
//! It focuses on CNOT-specific rewrite rules (R4-R10) to reduce gate count before
//! GF(2) matrix synthesis is applied to each island.
//!
//! The e-graph uses binary sequential composition (`seq`) so that associativity
//! rules allow egg to explore all possible sub-sequence groupings, enabling
//! pattern matching on any consecutive gate subsequence.

use egg::{*, rewrite as rw};
use crate::circuit::{Circuit, Gate, Qubit, QubitState};

// Define the language for CNOT+H quantum circuits.
// Uses binary `Seq([Id; 2])` instead of variadic so pattern matching works
// across any arity with associativity rules.
define_language! {
    pub enum QuantumCircuit {
        "cnot" = CNOT([Id; 2]),   // CNOT(control, target)
        "h" = H(Id),               // Hadamard(qubit)
        "seq" = Seq([Id; 2]),      // Binary sequential composition
        "id" = Identity,            // Identity (no-op)
        Qubit(i32),                 // Qubit index constant
    }
}

/// Cost function that minimizes CNOT gates (H gates have small nonzero cost
/// so the extractor prefers cancelling them over keeping them).
pub struct CnotCost;

impl CostFunction<QuantumCircuit> for CnotCost {
    type Cost = usize;

    fn cost<C>(&mut self, enode: &QuantumCircuit, mut costs: C) -> Self::Cost
    where
        C: FnMut(Id) -> Self::Cost,
    {
        let op_cost = match enode {
            QuantumCircuit::CNOT(_) => 100, // Primary optimisation target
            QuantumCircuit::H(_) => 1,      // Small cost — prefer fewer H gates
            QuantumCircuit::Qubit(_) => 0,
            QuantumCircuit::Identity => 0,
            QuantumCircuit::Seq([l, r]) => {
                return costs(*l) + costs(*r);
            }
        };
        op_cost + enode.fold(0, |sum, id| sum + costs(id))
    }
}

// ── Custom Applier: R8 Distribution ─────────────────────────────────────────
//
// CX(a,c) → CX(b,c) CX(a,b) CX(b,c) CX(a,b)  for each valid intermediate b.
//
// This cannot be expressed as a plain rw!() because the intermediate qubit b
// does not appear in the LHS pattern — it is a new qubit drawn from the
// circuit's qubit set.  We use a custom Applier that iterates over all
// candidate b values and builds the expansion for each.
struct R8Applier {
    a: Var,
    c: Var,
    num_qubits: usize,
}

impl Applier<QuantumCircuit, ()> for R8Applier {
    fn apply_one(
        &self,
        egraph: &mut EGraph<QuantumCircuit, ()>,
        eclass: Id,
        subst: &Subst,
        _searcher_ast: Option<&PatternAst<QuantumCircuit>>,
        _rule_name: Symbol,
    ) -> Vec<Id> {
        let a_id = subst[self.a];
        let c_id = subst[self.c];
        let mut added = Vec::new();

        for b_val in 0..self.num_qubits as i32 {
            // Look up (or create) the Qubit(b) node in the e-graph.
            let b_id = egraph.add(QuantumCircuit::Qubit(b_val));

            // Skip if b is the same e-class as a or c (would create CX(a,a)).
            if egraph.find(b_id) == egraph.find(a_id)
                || egraph.find(b_id) == egraph.find(c_id)
            {
                continue;
            }

            // Build: seq(CX(b,c), seq(CX(a,b), seq(CX(b,c), CX(a,b))))
            let cx_bc1 = egraph.add(QuantumCircuit::CNOT([b_id, c_id]));
            let cx_ab1 = egraph.add(QuantumCircuit::CNOT([a_id, b_id]));
            let cx_bc2 = egraph.add(QuantumCircuit::CNOT([b_id, c_id]));
            let cx_ab2 = egraph.add(QuantumCircuit::CNOT([a_id, b_id]));

            let s3  = egraph.add(QuantumCircuit::Seq([cx_bc2, cx_ab2]));
            let s2  = egraph.add(QuantumCircuit::Seq([cx_ab1, s3]));
            let exp = egraph.add(QuantumCircuit::Seq([cx_bc1, s2]));

            // Merge the expansion into the e-class of the original CX(a,c).
            let did_union = egraph.union(eclass, exp);
            if did_union {
                added.push(eclass);
            }
        }
        added
    }
}

/// Generate CNOT-specific rewrite rules.
///
/// Rule set includes:
///  - Structural: associativity, identity elimination
///  - Cancellation: CNOT self-inverse, H self-inverse
///  - R6/R10: CNOT mirror (3→2 reduction)
///  - R7: CNOT reversal through Hadamards
///  - R9: CNOT commutation (same-control, same-target, and disjoint)
///  - R8: CNOT distribution (expansion, enables telescoping cancellations)
///
/// `num_qubits` is needed for R8, which must enumerate all candidate
/// intermediate qubits when expanding CX(a,c) → CX(b,c) CX(a,b) CX(b,c) CX(a,b).
pub fn make_cnot_rules(num_qubits: usize) -> Vec<Rewrite<QuantumCircuit, ()>> {
    // Parse variable names used in conditional and custom appliers.
    let va: Var = "?a".parse().unwrap();
    let vb: Var = "?b".parse().unwrap();
    let vc: Var = "?c".parse().unwrap();
    let vd: Var = "?d".parse().unwrap();

    let mut rules: Vec<Rewrite<QuantumCircuit, ()>> = vec![
        // ===== Associativity (critical for binary seq pattern matching) =====
        rw!("seq-assoc-lr";
            "(seq (seq ?a ?b) ?c)" => "(seq ?a (seq ?b ?c))"),
        rw!("seq-assoc-rl";
            "(seq ?a (seq ?b ?c))" => "(seq (seq ?a ?b) ?c)"),

        // ===== Identity elimination =====
        rw!("id-left";  "(seq id ?x)" => "?x"),
        rw!("id-right"; "(seq ?x id)" => "?x"),

        // ===== CNOT self-cancellation =====
        rw!("cnot-self-cancel";
            "(seq (cnot ?a ?b) (cnot ?a ?b))" => "id"),

        // ===== Hadamard cancellation =====
        rw!("h-cancel";
            "(seq (h ?a) (h ?a))" => "id"),

        // ===== R6/R10: CNOT Mirroring (3→2) =====
        // CX(a,b) CX(b,c) CX(a,b) → CX(b,c) CX(a,c)
        rw!("cnot-mirror-reduce-l";
            "(seq (seq (cnot ?a ?b) (cnot ?b ?c)) (cnot ?a ?b))" =>
            "(seq (cnot ?b ?c) (cnot ?a ?c))"),
        rw!("cnot-mirror-reduce-r";
            "(seq (cnot ?a ?b) (seq (cnot ?b ?c) (cnot ?a ?b)))" =>
            "(seq (cnot ?b ?c) (cnot ?a ?c))"),

        // ===== R9: CNOT Commutation (same-target, same-control) =====
        rw!("cnot-commute-same-target";
            "(seq (cnot ?a ?c) (cnot ?b ?c))" =>
            "(seq (cnot ?b ?c) (cnot ?a ?c))"),
        rw!("cnot-commute-same-control";
            "(seq (cnot ?a ?b) (cnot ?a ?c))" =>
            "(seq (cnot ?a ?c) (cnot ?a ?b))"),

        // ===== R7: CNOT Reversal (with Hadamards) =====
        rw!("cnot-reverse";
            "(seq (h ?a) (seq (h ?b) (seq (cnot ?a ?b) (seq (h ?a) (h ?b)))))" =>
            "(cnot ?b ?a)"),
        rw!("cnot-reverse-alt";
            "(seq (seq (seq (seq (h ?a) (h ?b)) (cnot ?a ?b)) (h ?a)) (h ?b))" =>
            "(cnot ?b ?a)"),
    ];

    // ===== R9: Disjoint CNOT Commutation =====
    // CX(a,b) and CX(c,d) commute iff neither feeds into the other:
    //   target-of-first ≠ control-of-second  (b ≠ c)
    //   control-of-first ≠ target-of-second  (a ≠ d)
    // A plain rw!() would also match non-commuting pairs (e.g. b=c), so we
    // guard with a ConditionalApplier that checks the two e-class constraints.
    {
        let disjoint_rule = Rewrite::new(
            "cnot-commute-disjoint",
            "(seq (cnot ?a ?b) (cnot ?c ?d))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    let d = egraph.find(subst[vd]);
                    // Commute only when neither gate feeds into the other.
                    b != c && a != d
                },
                applier: "(seq (cnot ?c ?d) (cnot ?a ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(disjoint_rule);
    }

    // ===== R8: Distribution (expansion) =====
    // CX(a,c) → CX(b,c) CX(a,b) CX(b,c) CX(a,b)
    // The intermediate qubit b is not in the LHS, so this cannot be written
    // as a rw!() macro. R8Applier iterates over all valid b ∈ 0..num_qubits.
    {
        let r8_rule = Rewrite::new(
            "cnot-distribute-expand",
            "(cnot ?a ?c)".parse::<Pattern<QuantumCircuit>>().unwrap(),
            R8Applier { a: va, c: vc, num_qubits },
        ).unwrap();
        rules.push(r8_rule);
    }

    rules
}

/// Rules R4 and R5 require knowledge of initial qubit states.
/// These are applied as a post-processing step with proper state tracking:
/// we propagate known qubit states through the circuit and only remove gates
/// where we can statically prove the control is |0⟩ (R4) or target is |+⟩ (R5).
pub fn apply_state_dependent_rules(circuit: &mut Circuit) {
    use std::collections::HashMap;
    
    // Track current known state for each qubit
    let mut current_state: HashMap<Qubit, QubitState> = circuit.initial_states.clone();
    let mut gates_to_remove = Vec::new();
    
    for (idx, gate) in circuit.gates.iter().enumerate() {
        match gate {
            Gate::CNOT(c, t) => {
                let ctrl_state = current_state.get(c).cloned().unwrap_or(QubitState::Unknown);
                let targ_state = current_state.get(t).cloned().unwrap_or(QubitState::Unknown);
                
                // R4: CNOT with control |0⟩ is identity (no effect)
                if ctrl_state == QubitState::Zero {
                    gates_to_remove.push(idx);
                    continue;
                }
                
                // R5: CNOT with target |+⟩ is identity (no effect)
                if targ_state == QubitState::Plus {
                    gates_to_remove.push(idx);
                    continue;
                }
                
                // CNOT(c,t) with control |1⟩ flips target: |0⟩↔|1⟩
                if ctrl_state == QubitState::One {
                    let new_targ = match targ_state {
                        QubitState::Zero => QubitState::One,
                        QubitState::One => QubitState::Zero,
                        _ => QubitState::Unknown,
                    };
                    current_state.insert(*t, new_targ);
                } else {
                    current_state.insert(*t, QubitState::Unknown);
                }
            }
            Gate::H(q) => {
                // H: |0⟩→|+⟩, |1⟩→|-⟩, |+⟩→|0⟩, |-⟩→|1⟩
                let new_state = match current_state.get(q).cloned().unwrap_or(QubitState::Unknown) {
                    QubitState::Zero => QubitState::Plus,
                    QubitState::One => QubitState::Minus,
                    QubitState::Plus => QubitState::Zero,
                    QubitState::Minus => QubitState::One,
                    QubitState::Unknown => QubitState::Unknown,
                };
                current_state.insert(*q, new_state);
            }
            Gate::CZ(a, b) => {
                current_state.insert(*a, QubitState::Unknown);
                current_state.insert(*b, QubitState::Unknown);
            }
        }
    }
    
    // Remove gates in reverse order to maintain indices
    for &idx in gates_to_remove.iter().rev() {
        circuit.gates.remove(idx);
    }
}

/// Convert a Circuit to an egg RecExpr using right-associated binary `seq`.
///
/// Gates [g1, g2, g3, g4] become: `seq(g1, seq(g2, seq(g3, g4)))`
pub fn circuit_to_expr(circuit: &Circuit) -> RecExpr<QuantumCircuit> {
    let mut expr = RecExpr::default();
    
    if circuit.gates.is_empty() {
        expr.add(QuantumCircuit::Identity);
        return expr;
    }
    
    // Build expression for each gate
    let gate_ids: Vec<Id> = circuit.gates.iter().filter_map(|gate| {
        match gate {
            Gate::CNOT(c, t) => {
                let ctrl = expr.add(QuantumCircuit::Qubit(*c as i32));
                let targ = expr.add(QuantumCircuit::Qubit(*t as i32));
                Some(expr.add(QuantumCircuit::CNOT([ctrl, targ])))
            }
            Gate::H(q) => {
                let qubit = expr.add(QuantumCircuit::Qubit(*q as i32));
                Some(expr.add(QuantumCircuit::H(qubit)))
            }
            Gate::CZ(_, _) => {
                eprintln!("Warning: CZ gate encountered in CNOT+H optimization");
                None
            }
        }
    }).collect();
    
    if gate_ids.is_empty() {
        expr.add(QuantumCircuit::Identity);
        return expr;
    }
    
    if gate_ids.len() == 1 {
        return expr;
    }
    
    // Build right-associated binary tree: seq(g1, seq(g2, seq(g3, g4)))
    let mut current = gate_ids[gate_ids.len() - 1];
    for i in (0..gate_ids.len() - 1).rev() {
        current = expr.add(QuantumCircuit::Seq([gate_ids[i], current]));
    }
    
    expr
}

/// Extract a Circuit from an egg expression (handles binary seq tree)
pub fn expr_to_circuit(expr: &RecExpr<QuantumCircuit>, num_qubits: usize) -> Circuit {
    let mut circuit = Circuit::new(num_qubits);
    
    fn extract_gates(
        expr: &RecExpr<QuantumCircuit>,
        id: Id,
        gates: &mut Vec<Gate>,
    ) {
        let node = &expr[id];
        match node {
            QuantumCircuit::CNOT([c_id, t_id]) => {
                if let (QuantumCircuit::Qubit(c), QuantumCircuit::Qubit(t)) =
                    (&expr[*c_id], &expr[*t_id])
                {
                    gates.push(Gate::CNOT(*c as usize, *t as usize));
                }
            }
            QuantumCircuit::H(q_id) => {
                if let QuantumCircuit::Qubit(q) = &expr[*q_id] {
                    gates.push(Gate::H(*q as usize));
                }
            }
            QuantumCircuit::Seq([l, r]) => {
                extract_gates(expr, *l, gates);
                extract_gates(expr, *r, gates);
            }
            QuantumCircuit::Identity => {}
            QuantumCircuit::Qubit(_) => {}
        }
    }
    
    let root = Id::from(expr.as_ref().len() - 1);
    extract_gates(expr, root, &mut circuit.gates);
    
    circuit
}

/// Optimize a CNOT+H circuit using equality saturation.
/// This is the main entry point for Stage 1 optimization.
pub fn optimize_with_egg(circuit: &Circuit, iterations: usize) -> Circuit {
    let expr = circuit_to_expr(circuit);
    
    let mut egraph = EGraph::<QuantumCircuit, ()>::default();
    let root = egraph.add_expr(&expr);

    let rules = make_cnot_rules(circuit.num_qubits);
    let runner = Runner::default()
        .with_egraph(egraph)
        .with_iter_limit(iterations)
        .with_node_limit(1_000_000)
        .run(&rules);

    let extractor = Extractor::new(&runner.egraph, CnotCost);
    let (_best_cost, best_expr) = extractor.find_best(root);

    let mut optimized = expr_to_circuit(&best_expr, circuit.num_qubits);

    // Note: no safety check here. All rewrite rules (R6/R7/R8/R9/R10, H-cancel,
    // self-cancel, associativity, identity) are proven quantum circuit identities.
    // A per-island GF(2) matrix comparison is incorrect for CNOT+H circuits because
    // H gates change the computational basis between islands — the GF(2) model is
    // only valid within a single CNOT-only island.

    optimized.initial_states = circuit.initial_states.clone();
    
    // Apply state-dependent rules (R4, R5)
    apply_state_dependent_rules(&mut optimized);
    
    optimized
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_circuit_to_expr() {
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(1, 2));
        
        let expr = circuit_to_expr(&circuit);
        assert!(expr.as_ref().len() > 0);
        
        // Should round-trip back to the same gates
        let recovered = expr_to_circuit(&expr, 3);
        assert_eq!(recovered.gates().len(), 3);
    }

    #[test]
    fn test_h_cancellation() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));
        
        let optimized = optimize_with_egg(&circuit, 10);
        
        let counts = optimized.count_gates();
        assert_eq!(counts.h, 0, "H(0) H(0) should cancel to identity");
        assert_eq!(counts.cnot, 1);
    }

    #[test]
    fn test_cnot_mirror() {
        let mut circuit = Circuit::new(3);
        // CX(0,1) CX(1,2) CX(0,1) should become CX(1,2) CX(0,2)
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(1, 2));
        circuit.add_gate(Gate::CNOT(0, 1));
        
        let optimized = optimize_with_egg(&circuit, 10);
        
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 2, "CNOT mirror should reduce 3→2");
    }

    #[test]
    fn test_control_zero_removal() {
        let mut circuit = Circuit::new(3);
        circuit.set_initial_state(0, QubitState::Zero);
        // q1, q2 are Unknown (default) — their CNOTs won't be removed by R4
        circuit.add_gate(Gate::CNOT(0, 1));  // Control q0 is |0⟩, removed
        circuit.add_gate(Gate::CNOT(1, 2));  // Control q1 is Unknown, stays
        
        let optimized = optimize_with_egg(&circuit, 10);
        
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 1, "Only the CNOT with control |0⟩ should be removed");
    }
}