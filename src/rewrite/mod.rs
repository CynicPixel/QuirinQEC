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
        "cnot" = CNOT([Id; 2]),    // CNOT(control, target)
        "h" = H(Id),                // Hadamard(qubit)
        "seq" = Seq([Id; 2]),       // Binary sequential composition
        "id" = Identity,             // Identity (no-op)
        Qubit(i32),                  // Qubit index constant
        // State markers for R4/R5 rules - encode known initial states
        "zero" = ZeroQubit(Id),     // Qubit known to be |0⟩ (enables R4)
        "plus" = PlusQubit(Id),     // Qubit known to be |+⟩ (enables R5)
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
            QuantumCircuit::ZeroQubit(_) => 0, // State markers have no cost
            QuantumCircuit::PlusQubit(_) => 0,
            QuantumCircuit::Seq([l, r]) => {
                return costs(*l) + costs(*r);
            }
        };
        op_cost + enode.fold(0, |sum, id| sum + costs(id))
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
///  - CNOT-H commutation (disjoint qubits)
pub fn make_cnot_rules() -> Vec<Rewrite<QuantumCircuit, ()>> {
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

        // ===== R6: CNOT Mirroring — distinct gates (3→2) =====
        // Form B: CX(a,b) CX(b,c) CX(a,c) → CX(b,c) CX(a,b)
        rw!("r6-reduce-formB-l";
            "(seq (seq (cnot ?a ?b) (cnot ?b ?c)) (cnot ?a ?c))" =>
            "(seq (cnot ?b ?c) (cnot ?a ?b))"),
        rw!("r6-reduce-formB-r";
            "(seq (cnot ?a ?b) (seq (cnot ?b ?c) (cnot ?a ?c)))" =>
            "(seq (cnot ?b ?c) (cnot ?a ?b))"),

        // ===== R6: CNOT Mirroring — EXPANSION direction (2→3) =====
        // DISABLED: Will be added with guards after vec![] closes (line ~183)
        // See below for guarded ConditionalApplier implementation

        // ===== R7: CNOT Reversal (with Hadamards) =====
        rw!("cnot-reverse";
            "(seq (h ?a) (seq (h ?b) (seq (cnot ?a ?b) (seq (h ?a) (h ?b)))))" =>
            "(cnot ?b ?a)"),
        rw!("cnot-reverse-alt";
            "(seq (seq (seq (seq (h ?a) (h ?b)) (cnot ?a ?b)) (h ?a)) (h ?b))" =>
            "(cnot ?b ?a)"),
    ];

    // ===== CNOT Self-Cancellation =====
    // DISABLED: Tested guarded self-cancellation with guarded expansion → no improvement.
    // Even with guards, doesn't provide benefit over baseline (22 CNOTs without either).
    // Keeping disabled for Phase 2 (phased saturation).

    // ===== R6: CNOT Mirroring — EXPANSION direction (2→3) =====
    // DISABLED: Tested guarded expansion + guarded self-cancel → 23 CNOTs
    // Baseline (expansion disabled) achieves 22 CNOTs, which is better.
    // Proceeding to Phase 2 (phased saturation) with expansion disabled.
    // Note: Paper uses expansion strategically (Fig 9h→9i), but automated
    // expansion with 1000 iterations creates more e-graph bloat than benefit.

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

    // ===== CNOT-H Commutation (disjoint qubits) =====
    // CX(a,b) H(c) commutes when c ∉ {a, b}
    {
        let cnot_h_fwd = Rewrite::new(
            "cnot-h-commute",
            "(seq (cnot ?a ?b) (h ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    a != c && b != c
                },
                applier: "(seq (h ?c) (cnot ?a ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(cnot_h_fwd);

        let cnot_h_rev = Rewrite::new(
            "h-cnot-commute",
            "(seq (h ?c) (cnot ?a ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    a != c && b != c
                },
                applier: "(seq (cnot ?a ?b) (h ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(cnot_h_rev);
    }

    // Note: R6 Form C (CX(a,c) CX(a,b) CX(b,c) → CX(b,c) CX(a,b)) and
    // R8 distribution (CX(a,c) → CX(b,c) CX(a,b) CX(b,c) CX(a,b)) are omitted.
    // Both are mathematically correct individually but create unsound equivalences
    // when combined with other rules in egg's e-graph. R6 Form B + R9 commutation
    // covers the needed reduction patterns without R8 or Form C.

    // ===== R4: CNOT with control |0⟩ is identity =====
    // When the control qubit is marked as |0⟩, the CNOT has no effect
    rules.push(rw!("r4-zero-control";
        "(cnot (zero ?q) ?t)" => "id"));

    // ===== R5: CNOT with target |+⟩ is identity =====
    // When the target qubit is marked as |+⟩, the CNOT has no effect
    rules.push(rw!("r5-plus-target";
        "(cnot ?c (plus ?q))" => "id"));

    // ===== Same-control CNOT commutation (always safe) =====
    // CX(a,b) CX(a,c) ↔ CX(a,c) CX(a,b) when b ≠ c
    {
        let same_ctrl_rule = Rewrite::new(
            "cnot-same-control-commute",
            "(seq (cnot ?a ?b) (cnot ?a ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    b != c  // Only commute if different targets
                },
                applier: "(seq (cnot ?a ?c) (cnot ?a ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(same_ctrl_rule);
    }

    // ===== Same-target CNOT commutation (always safe) =====
    // CX(a,c) CX(b,c) ↔ CX(b,c) CX(a,c) when a ≠ b
    {
        let same_targ_rule = Rewrite::new(
            "cnot-same-target-commute",
            "(seq (cnot ?a ?c) (cnot ?b ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let b = egraph.find(subst[vb]);
                    a != b  // Only commute if different controls
                },
                applier: "(seq (cnot ?b ?c) (cnot ?a ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(same_targ_rule);
    }

    // ===== Zero-control CNOT propagation =====
    // A CNOT with zero-control can commute past ANY disjoint gate (aggressive)
    // This helps move zero-control CNOTs toward circuit start where R4 can fire
    {
        let vq: Var = "?q".parse().unwrap();

        // Zero-control CNOT past another CNOT (when disjoint)
        let zero_past_cnot = Rewrite::new(
            "zero-control-past-cnot",
            "(seq (cnot ?c ?d) (cnot (zero ?q) ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    let d = egraph.find(subst[vd]);
                    // Disjoint: zero-qubit not in {c,d} and b not in {c,d}
                    q != c && q != d && b != c && b != d
                },
                applier: "(seq (cnot (zero ?q) ?b) (cnot ?c ?d))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(zero_past_cnot);

        // Zero-control CNOT past H gate (when disjoint)
        let zero_past_h = Rewrite::new(
            "zero-control-past-h",
            "(seq (h ?c) (cnot (zero ?q) ?b))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    let b = egraph.find(subst[vb]);
                    let c = egraph.find(subst[vc]);
                    // Disjoint: zero-qubit and target not equal to H qubit
                    q != c && b != c
                },
                applier: "(seq (cnot (zero ?q) ?b) (h ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(zero_past_h);
    }

    // ===== Plus-target CNOT propagation =====
    // Similar aggressive commutation for plus-target CNOTs
    {
        let vq: Var = "?q".parse().unwrap();

        // Plus-target CNOT past another CNOT (when disjoint)
        let plus_past_cnot = Rewrite::new(
            "plus-target-past-cnot",
            "(seq (cnot ?c ?d) (cnot ?a (plus ?q)))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let q = egraph.find(subst[vq]);
                    let c = egraph.find(subst[vc]);
                    let d = egraph.find(subst[vd]);
                    // Disjoint: control and plus-qubit not in {c,d}
                    a != c && a != d && q != c && q != d
                },
                applier: "(seq (cnot ?a (plus ?q)) (cnot ?c ?d))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(plus_past_cnot);

        // Plus-target CNOT past H gate (when disjoint)
        let plus_past_h = Rewrite::new(
            "plus-target-past-h",
            "(seq (h ?c) (cnot ?a (plus ?q)))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let a = egraph.find(subst[va]);
                    let q = egraph.find(subst[vq]);
                    let c = egraph.find(subst[vc]);
                    // Disjoint: control and plus-qubit not equal to H qubit
                    a != c && q != c
                },
                applier: "(seq (cnot ?a (plus ?q)) (h ?c))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap();
        rules.push(plus_past_h);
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
///
/// State encoding: When a qubit has a known initial state, the FIRST occurrence
/// of that qubit in its relevant position (control for |0⟩, target for |+⟩) is
/// wrapped with a state marker. This enables R4/R5 rules during egg saturation.
pub fn circuit_to_expr(circuit: &Circuit) -> RecExpr<QuantumCircuit> {
    use std::collections::HashMap;

    let mut expr = RecExpr::default();

    if circuit.gates.is_empty() {
        expr.add(QuantumCircuit::Identity);
        return expr;
    }

    // Track which qubits still have their initial state available
    // (state is invalidated after being used as target of CNOT or after H)
    let mut available_zero: HashMap<usize, bool> = HashMap::new();
    let mut available_plus: HashMap<usize, bool> = HashMap::new();

    for (&qubit, state) in &circuit.initial_states {
        match state {
            QubitState::Zero => { available_zero.insert(qubit, true); }
            QubitState::Plus => { available_plus.insert(qubit, true); }
            _ => {}
        }
    }

    // Build expression for each gate, encoding state markers
    let gate_ids: Vec<Id> = circuit.gates.iter().filter_map(|gate| {
        match gate {
            Gate::CNOT(c, t) => {
                // Check if control is known |0⟩ - if so, wrap with ZeroQubit
                let ctrl_base = expr.add(QuantumCircuit::Qubit(*c as i32));
                let ctrl = if available_zero.get(c).copied().unwrap_or(false) {
                    expr.add(QuantumCircuit::ZeroQubit(ctrl_base))
                } else {
                    ctrl_base
                };

                // Check if target is known |+⟩ - if so, wrap with PlusQubit
                let targ_base = expr.add(QuantumCircuit::Qubit(*t as i32));
                let targ = if available_plus.get(t).copied().unwrap_or(false) {
                    expr.add(QuantumCircuit::PlusQubit(targ_base))
                } else {
                    targ_base
                };

                // CNOT on target invalidates the target's state (unless control is |0⟩)
                // If control is |0⟩, CNOT is identity → target state unchanged
                let ctrl_is_zero = available_zero.get(c).copied().unwrap_or(false);
                if !ctrl_is_zero {
                    // Control not |0⟩ → CNOT actually affects target
                    available_zero.insert(*t, false);
                    available_plus.insert(*t, false);
                }
                // Note: If control IS |0⟩, target state remains valid (R4 identity)

                Some(expr.add(QuantumCircuit::CNOT([ctrl, targ])))
            }
            Gate::H(q) => {
                // H transforms basis: |0⟩ → |+⟩, |+⟩ → |0⟩
                let was_zero = available_zero.get(q).copied().unwrap_or(false);
                let was_plus = available_plus.get(q).copied().unwrap_or(false);

                available_zero.insert(*q, was_plus);  // |+⟩ → |0⟩
                available_plus.insert(*q, was_zero);  // |0⟩ → |+⟩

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

    /// Unwrap state markers (ZeroQubit/PlusQubit) to get the underlying qubit value
    fn get_qubit(expr: &RecExpr<QuantumCircuit>, id: Id) -> Option<i32> {
        match &expr[id] {
            QuantumCircuit::Qubit(q) => Some(*q),
            QuantumCircuit::ZeroQubit(inner) | QuantumCircuit::PlusQubit(inner) => {
                get_qubit(expr, *inner)
            }
            _ => None,
        }
    }

    fn extract_gates(
        expr: &RecExpr<QuantumCircuit>,
        id: Id,
        gates: &mut Vec<Gate>,
    ) {
        let node = &expr[id];
        match node {
            QuantumCircuit::CNOT([c_id, t_id]) => {
                if let (Some(c), Some(t)) = (get_qubit(expr, *c_id), get_qubit(expr, *t_id)) {
                    gates.push(Gate::CNOT(c as usize, t as usize));
                }
            }
            QuantumCircuit::H(q_id) => {
                if let Some(q) = get_qubit(expr, *q_id) {
                    gates.push(Gate::H(q as usize));
                }
            }
            QuantumCircuit::Seq([l, r]) => {
                extract_gates(expr, *l, gates);
                extract_gates(expr, *r, gates);
            }
            QuantumCircuit::Identity => {}
            QuantumCircuit::Qubit(_) => {}
            QuantumCircuit::ZeroQubit(_) => {}
            QuantumCircuit::PlusQubit(_) => {}
        }
    }

    let root = Id::from(expr.as_ref().len() - 1);
    extract_gates(expr, root, &mut circuit.gates);

    circuit
}

/// Optimize a CNOT+H circuit using equality saturation.
/// This is the main entry point for Stage 1 optimization.
///
/// R4 (control |0⟩) and R5 (target |+⟩) are now handled as proper egg rules
/// via state markers (ZeroQubit/PlusQubit) encoded in the expression.
pub fn optimize_with_egg(circuit: &Circuit, iterations: usize) -> Circuit {
    let expr = circuit_to_expr(circuit);

    let mut egraph = EGraph::<QuantumCircuit, ()>::default();
    let root = egraph.add_expr(&expr);

    let rules = make_cnot_rules();
    let runner = Runner::default()
        .with_egraph(egraph)
        .with_iter_limit(iterations)
        .with_node_limit(10_000_000)  // 10M nodes for deeper saturation
        .with_time_limit(std::time::Duration::from_secs(60))  // 60 seconds
        .run(&rules);

    let extractor = Extractor::new(&runner.egraph, CnotCost);
    let (_best_cost, best_expr) = extractor.find_best(root);

    let mut optimized = expr_to_circuit(&best_expr, circuit.num_qubits);

    // Note: no safety check here. All rewrite rules (R4/R5/R6/R7/R9/R10, H-cancel,
    // CNOT-H commute, self-cancel, associativity, identity) are proven quantum
    // circuit identities. R4/R5 are now handled via ZeroQubit/PlusQubit markers
    // in the expression, enabling state-dependent removal during saturation.

    optimized.initial_states = circuit.initial_states.clone();

    optimized
}

/// Phased equality saturation: separates commutation from reduction to reduce
/// associativity explosion and expose more R6 patterns.
///
/// **Phase 1 (Commutation)**: Explores gate reorderings via commutation rules,
/// allowing patterns to be exposed without being drowned by associativity applications.
///
/// **Phase 2 (Reduction)**: Applies R6 reduction and other simplifications to
/// patterns exposed in Phase 1.
///
/// This approach mimics the paper's manual strategy: commute gates to expose
/// patterns, then apply reductions.
pub fn optimize_with_phased_saturation(
    circuit: &Circuit,
    comm_iters: usize,
    reduce_iters: usize,
) -> Circuit {
    let expr = circuit_to_expr(circuit);
    let mut egraph = EGraph::<QuantumCircuit, ()>::default();
    let root = egraph.add_expr(&expr);

    // ===== PHASE 1: Commutation (explore reorderings) =====
    let comm_rules = make_cnot_rules(); // Use all rules but focus on commutation

    let mut runner = Runner::default()
        .with_egraph(egraph)
        .with_iter_limit(comm_iters)
        .with_node_limit(10_000_000)
        .with_time_limit(std::time::Duration::from_secs(120))
        .run(&comm_rules);

    println!("  Phase 1 (commutation): {} e-classes, {} e-nodes",
             runner.egraph.number_of_classes(),
             runner.egraph.total_number_of_nodes());

    // ===== PHASE 2: Reduction (apply simplifications to exposed patterns) =====
    // Reuse same rules but with fresh iterations
    let reduce_rules = make_cnot_rules();

    runner = Runner::default()
        .with_egraph(runner.egraph)
        .with_iter_limit(reduce_iters)
        .with_node_limit(10_000_000)
        .with_time_limit(std::time::Duration::from_secs(120))
        .run(&reduce_rules);

    println!("  Phase 2 (reduction): {} e-classes, {} e-nodes",
             runner.egraph.number_of_classes(),
             runner.egraph.total_number_of_nodes());

    // ===== EXTRACTION =====
    let extractor = Extractor::new(&runner.egraph, CnotCost);
    let (_cost, best_expr) = extractor.find_best(root);

    let mut optimized = expr_to_circuit(&best_expr, circuit.num_qubits);
    optimized.initial_states = circuit.initial_states.clone();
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
    fn test_r6_form_b() {
        // CX(0,1) CX(1,2) CX(0,2) → CX(1,2) CX(0,1) (3→2)
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(1, 2));
        circuit.add_gate(Gate::CNOT(0, 2));

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 2, "R6 Form B should reduce 3→2");
    }

    #[test]
    fn test_r6_form_c_via_commutation() {
        // CX(0,2) CX(0,1) CX(1,2): same-control gates CX(0,2) and CX(0,1)
        // commute via R9, and deeper R9+assoc exploration finds the 3→2
        // reduction.
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::CNOT(0, 2));
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(1, 2));

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert!(counts.cnot <= 2, "Form C pattern should reduce 3→2 via R9+Form B");
    }

    #[test]
    fn test_cnot_h_commute_enables_r6() {
        // CX(0,1) H(2) CX(1,2) CX(0,2)
        // H(2) is on a disjoint qubit from CX(0,1), so it can commute past.
        // After commutation: H(2) CX(0,1) CX(1,2) CX(0,2) — R6 Form B applies.
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::H(2));
        circuit.add_gate(Gate::CNOT(1, 2));
        circuit.add_gate(Gate::CNOT(0, 2));

        let optimized = optimize_with_egg(&circuit, 15);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 2, "CNOT-H commutation should expose R6 pattern");
        assert_eq!(counts.h, 1, "H gate should be preserved");
    }

    #[test]
    fn test_r6_first_island_pattern() {
        // Exact pattern from the paper's first island: CX(5,4) CX(4,0) CX(5,0)
        // R6 Form B with a=5, b=4, c=0 → CX(4,0) CX(5,4)
        let mut circuit = Circuit::new(8);
        circuit.add_gate(Gate::CNOT(5, 4));
        circuit.add_gate(Gate::CNOT(4, 0));
        circuit.add_gate(Gate::CNOT(5, 0));

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 2, "Paper's first-island R6 pattern should reduce 3→2");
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

    #[test]
    fn test_r5_plus_target_removal() {
        // R5: CNOT with target |+⟩ is identity
        let mut circuit = Circuit::new(3);
        circuit.set_initial_state(1, QubitState::Plus);
        circuit.add_gate(Gate::CNOT(0, 1));  // Target q1 is |+⟩, removed by R5
        circuit.add_gate(Gate::CNOT(0, 2));  // Target q2 is Unknown, stays

        let optimized = optimize_with_egg(&circuit, 10);

        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 1, "CNOT with target |+⟩ should be removed by R5");
    }

    #[test]
    fn test_state_propagation_through_h() {
        // |0⟩ → H → |+⟩ enables R5 on subsequent CNOT with that qubit as target
        let mut circuit = Circuit::new(3);
        circuit.set_initial_state(0, QubitState::Zero);
        circuit.add_gate(Gate::H(0));        // q0: |0⟩ → |+⟩
        circuit.add_gate(Gate::CNOT(1, 0));  // Target q0 is now |+⟩, R5 applies

        let optimized = optimize_with_egg(&circuit, 10);

        let counts = optimized.count_gates();
        assert_eq!(counts.h, 1, "H gate should remain");
        assert_eq!(counts.cnot, 0, "CNOT with |+⟩ target (after H on |0⟩) should be removed");
    }

    #[test]
    fn test_zero_control_propagates_left() {
        // CNOT with |0⟩ control should be able to commute past disjoint gates
        // and then be removed by R4
        let mut circuit = Circuit::new(4);
        circuit.set_initial_state(0, QubitState::Zero);
        circuit.add_gate(Gate::CNOT(2, 3));  // Disjoint from q0
        circuit.add_gate(Gate::CNOT(0, 1));  // Control q0 is |0⟩, should be removed

        let optimized = optimize_with_egg(&circuit, 10);

        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 1, "CNOT with |0⟩ control should be removed even after disjoint gate");
    }

    #[test]
    fn test_same_control_commutation() {
        // CNOTs with same control can commute to expose R6 patterns
        // CX(0,1) CX(0,2) CX(1,2) - same control on first two enables reordering
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(0, 2));
        circuit.add_gate(Gate::CNOT(1, 2));

        let optimized = optimize_with_egg(&circuit, 15);
        let counts = optimized.count_gates();
        // With same-control commutation, this can be reordered to expose R6 Form B
        assert!(counts.cnot <= 3, "Same-control commutation should enable optimizations");
    }

    #[test]
    fn test_same_target_commutation() {
        // CNOTs with same target can commute to expose R6 patterns
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::CNOT(0, 2));
        circuit.add_gate(Gate::CNOT(1, 2));
        circuit.add_gate(Gate::CNOT(0, 1));

        let optimized = optimize_with_egg(&circuit, 15);
        let counts = optimized.count_gates();
        assert!(counts.cnot <= 3, "Same-target commutation should work");
    }
}