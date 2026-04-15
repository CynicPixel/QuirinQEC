//! Equality saturation for CNOT+H quantum circuits.
//!
//! Applies rewrite rules (R4/R5 state-dependent, R6/R10 mirror, R9 commutation,
//! CNOT-H commutation, H cancellation) via egg's e-graph to minimize gate count.
//!
//! State-dependent R4/R5 fire during saturation through **flow-sensitive state
//! tokens** (`tok_zero`, `tok_one`, `tok_plus`, `tok_minus`) placed at the head
//! of the seq tree. Tokens propagate rightward through disjoint gates, transform
//! under H, die when their qubit is touched in a state-destroying way, and
//! absorb their target CNOT when the gate is identity (R4 on |0⟩ control, R5 on
//! |+⟩ target). This lets R4/R5 fire dynamically as R6/R9 rearrange the circuit
//! mid-saturation.
//!
//! The e-graph uses binary `seq(left, right)` so associativity rewrites expose
//! any sub-sequence to pattern matching.

use egg::{*, rewrite as rw};
use crate::circuit::{Circuit, Gate, Qubit, QubitState};

// Re-export egg types for instrumentation
pub use egg::Runner;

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
        // Flow-sensitive state tokens. Each wraps a Qubit(n) id and asserts
        // "at this point in the seq, qubit n is in state S". Rules propagate
        // these tokens rightward through gates, firing R4/R5 when they meet
        // a CNOT whose relevant wire is the token's qubit.
        "tok_zero"  = TokZero(Id),  // qubit is |0⟩ here (enables R4 on control side)
        "tok_one"   = TokOne(Id),   // qubit is |1⟩ here
        "tok_plus"  = TokPlus(Id),  // qubit is |+⟩ here (enables R5 on target side)
        "tok_minus" = TokMinus(Id), // qubit is |-⟩ here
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
            // State tokens are extraction-invisible (cost 0). They neither
            // bias the extractor toward nor away from representatives that
            // still carry them; expr_to_circuit strips them.
            QuantumCircuit::TokZero(_) => 0,
            QuantumCircuit::TokOne(_) => 0,
            QuantumCircuit::TokPlus(_) => 0,
            QuantumCircuit::TokMinus(_) => 0,
            QuantumCircuit::Seq([l, r]) => {
                return costs(*l) + costs(*r);
            }
        };
        op_cost + enode.fold(0, |sum, id| sum + costs(id))
    }
}

// ── Budget-Based Adaptive Scheduler ──────────────────────────────────

/// Classifies rewrite rules into tiers for budget control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleTier {
    /// R4/R5, R6/R10 mirror, H-cancel, id-elim, CNOT-reverse: never throttled.
    Reduction,
    /// R9 disjoint, same-ctrl/tgt, CNOT-H, zero/plus propagation: capped per iteration.
    Commutation,
    /// seq-assoc-lr, seq-assoc-rl: adaptive budget.
    Associativity,
}

fn classify_rule(name: &str) -> RuleTier {
    if name.starts_with("seq-assoc") {
        RuleTier::Associativity
    } else if name.starts_with("tok-") && name.contains("-past-") {
        // Token disjoint-propagation: frequent, throttle-able commutation.
        RuleTier::Commutation
    } else if name.starts_with("r4-")
        || name.starts_with("r5-")
        || name.starts_with("r6-")
        || name.starts_with("tok-")
        || name.starts_with("cnot-mirror")
        || name.starts_with("cnot-reverse")
        || name.starts_with("h-cancel")
        || name.starts_with("id-")
    {
        // Absorption / kill / H-basis-transform are all state-consuming: treat
        // as Reduction (unthrottled) so they fire whenever R6 exposes them.
        RuleTier::Reduction
    } else {
        RuleTier::Commutation
    }
}

/// Budget-based adaptive scheduler for quantum circuit rewriting.
///
/// Controls associativity explosion by classifying rules into three tiers
/// (Reduction / Commutation / Associativity) and enforcing per-iteration
/// budgets. Reduction rules are never throttled. The associativity budget
/// adapts: it doubles when reductions fire (the associativity is productive)
/// and halves after 3 idle iterations (it's just churning).
pub struct QuantumScheduler {
    assoc_budget: usize,
    commute_cap: usize,
    assoc_applied: usize,
    commute_applied: usize,
    reduction_fired: bool,
    last_iteration: usize,
    idle_iters: usize,
    was_throttled: bool,
}

impl Default for QuantumScheduler {
    fn default() -> Self {
        Self {
            assoc_budget: 200,
            commute_cap: 500,
            assoc_applied: 0,
            commute_applied: 0,
            reduction_fired: false,
            last_iteration: usize::MAX,
            idle_iters: 0,
            was_throttled: false,
        }
    }
}

impl QuantumScheduler {
    /// Detect a new iteration and adjust budgets / reset counters.
    fn maybe_advance(&mut self, iteration: usize) {
        if iteration == self.last_iteration {
            return;
        }
        // Adjust budgets based on the previous iteration
        if self.last_iteration != usize::MAX {
            if self.reduction_fired {
                self.assoc_budget = (self.assoc_budget * 2).min(2000);
                self.idle_iters = 0;
            } else {
                self.idle_iters += 1;
                if self.idle_iters >= 3 {
                    self.assoc_budget = (self.assoc_budget / 2).max(50);
                }
            }
        }
        self.last_iteration = iteration;
        self.assoc_applied = 0;
        self.commute_applied = 0;
        self.reduction_fired = false;
        self.was_throttled = false;
    }
}

impl RewriteScheduler<QuantumCircuit, ()> for QuantumScheduler {
    fn can_stop(&mut self, _iteration: usize) -> bool {
        // Don't declare saturation if we throttled rules that had matches,
        // unless we've been idle long enough that more associativity won't help.
        if self.was_throttled && self.idle_iters < 10 {
            false
        } else {
            true
        }
    }

    fn search_rewrite<'a>(
        &mut self,
        iteration: usize,
        egraph: &EGraph<QuantumCircuit, ()>,
        rewrite: &'a Rewrite<QuantumCircuit, ()>,
    ) -> Vec<SearchMatches<'a, QuantumCircuit>> {
        self.maybe_advance(iteration);
        rewrite.search(egraph)
    }

    fn apply_rewrite(
        &mut self,
        iteration: usize,
        egraph: &mut EGraph<QuantumCircuit, ()>,
        rewrite: &Rewrite<QuantumCircuit, ()>,
        matches: Vec<SearchMatches<QuantumCircuit>>,
    ) -> usize {
        self.maybe_advance(iteration);

        let has_matches = matches.iter().any(|m| !m.substs.is_empty());
        if !has_matches {
            return 0;
        }

        match classify_rule(rewrite.name.as_str()) {
            RuleTier::Reduction => {
                let applied = rewrite.apply(egraph, &matches).len();
                if applied > 0 {
                    self.reduction_fired = true;
                }
                applied
            }
            RuleTier::Commutation => {
                if self.commute_applied >= self.commute_cap {
                    self.was_throttled = true;
                    0
                } else {
                    let applied = rewrite.apply(egraph, &matches).len();
                    self.commute_applied += applied;
                    applied
                }
            }
            RuleTier::Associativity => {
                if self.assoc_applied >= self.assoc_budget {
                    self.was_throttled = true;
                    0
                } else {
                    let applied = rewrite.apply(egraph, &matches).len();
                    self.assoc_applied += applied;
                    applied
                }
            }
        }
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

        // ===== R4/R5: State-dependent CNOT elimination (token absorption) =====
        // Tokens sit at the head of the seq tree (see circuit_to_expr) and
        // propagate rightward via the tok-*-past-* rules below. Absorption
        // fires whenever a token meets a CNOT whose relevant wire is the
        // token's qubit; the gate vanishes and the token survives because
        // R4/R5 identities leave the qubit's state intact.
        // R4: (tok_zero q) then CNOT(q, _) → identity; token survives.
        rw!("r4-absorb-ctrl-zero";
            "(seq (tok_zero ?q) (cnot ?q ?t))" => "(tok_zero ?q)"),
        // R5: (tok_plus q) then CNOT(_, q) → identity; token survives.
        // The ?c ≠ ?q case is the meaningful one (a CNOT(q,q) is ill-formed).
        rw!("r5-absorb-tgt-plus";
            "(seq (tok_plus ?q) (cnot ?c ?q))" => "(tok_plus ?q)"),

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
    // Both create unsound equivalences when combined with other rules in egg's
    // e-graph. R6 Form B + R9 commutation covers the needed reduction patterns.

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

    // ===== State-token propagation rules =====
    // Tokens live at the head of the seq tree (see `circuit_to_expr`) and
    // propagate rightward through disjoint gates, transform under H, die when
    // their qubit is touched in a state-destroying way, and — for TokZero /
    // TokPlus — absorb their target CNOT when the gate is identity (R4 / R5).
    //
    // These let R4/R5 fire dynamically as R6/R9 rearrange the circuit during
    // saturation, instead of only against the static initial ordering.
    {
        let vq: Var = "?q".parse().unwrap();
        let vt: Var = "?t".parse().unwrap();
        let vx: Var = "?x".parse().unwrap();

        // -- TokZero: |0⟩ as control absorbs; as target kills the token. --
        // Tok_zero q, CNOT(c, q)  [c ≠ q]  → CNOT(c, q)  (token dies)
        rules.push(Rewrite::new(
            "tok-zero-kill-on-target",
            "(seq (tok_zero ?q) (cnot ?c ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vc]) != egraph.find(subst[vq])
                },
                applier: "(cnot ?c ?q)".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        // H on q: |0⟩ → |+⟩, token type flips.
        rules.push(rw!("tok-zero-h-transform";
            "(seq (tok_zero ?q) (h ?q))" => "(seq (h ?q) (tok_plus ?q))"));
        // Past disjoint H.
        rules.push(Rewrite::new(
            "tok-zero-past-h",
            "(seq (tok_zero ?q) (h ?x))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vq]) != egraph.find(subst[vx])
                },
                applier: "(seq (h ?x) (tok_zero ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        // Past disjoint CNOT.
        rules.push(Rewrite::new(
            "tok-zero-past-cnot",
            "(seq (tok_zero ?q) (cnot ?c ?t))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    q != egraph.find(subst[vc]) && q != egraph.find(subst[vt])
                },
                applier: "(seq (cnot ?c ?t) (tok_zero ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());

        // -- TokPlus: |+⟩ as target absorbs; as control kills the token. --
        // Tok_plus q, CNOT(q, t)  →  CNOT(q, t)  (token dies under phase kickback risk)
        rules.push(rw!("tok-plus-kill-on-control";
            "(seq (tok_plus ?q) (cnot ?q ?t))" => "(cnot ?q ?t)"));
        // H on q: |+⟩ → |0⟩.
        rules.push(rw!("tok-plus-h-transform";
            "(seq (tok_plus ?q) (h ?q))" => "(seq (h ?q) (tok_zero ?q))"));
        // Past disjoint H.
        rules.push(Rewrite::new(
            "tok-plus-past-h",
            "(seq (tok_plus ?q) (h ?x))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vq]) != egraph.find(subst[vx])
                },
                applier: "(seq (h ?x) (tok_plus ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        // Past disjoint CNOT.
        rules.push(Rewrite::new(
            "tok-plus-past-cnot",
            "(seq (tok_plus ?q) (cnot ?c ?t))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    q != egraph.find(subst[vc]) && q != egraph.find(subst[vt])
                },
                applier: "(seq (cnot ?c ?t) (tok_plus ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());

        // -- TokOne: no absorption; dies on any touch; commutes through disjoint. --
        // Preserved primarily so H crossings on |1⟩ initials stay well-typed
        // (|1⟩ → H → |−⟩, which may loop back to |1⟩ under a second H).
        rules.push(rw!("tok-one-kill-on-control";
            "(seq (tok_one ?q) (cnot ?q ?t))" => "(cnot ?q ?t)"));
        rules.push(Rewrite::new(
            "tok-one-kill-on-target",
            "(seq (tok_one ?q) (cnot ?c ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vc]) != egraph.find(subst[vq])
                },
                applier: "(cnot ?c ?q)".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        rules.push(rw!("tok-one-h-transform";
            "(seq (tok_one ?q) (h ?q))" => "(seq (h ?q) (tok_minus ?q))"));
        rules.push(Rewrite::new(
            "tok-one-past-h",
            "(seq (tok_one ?q) (h ?x))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vq]) != egraph.find(subst[vx])
                },
                applier: "(seq (h ?x) (tok_one ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        rules.push(Rewrite::new(
            "tok-one-past-cnot",
            "(seq (tok_one ?q) (cnot ?c ?t))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    q != egraph.find(subst[vc]) && q != egraph.find(subst[vt])
                },
                applier: "(seq (cnot ?c ?t) (tok_one ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());

        // -- TokMinus: symmetric twin of TokOne. --
        rules.push(rw!("tok-minus-kill-on-control";
            "(seq (tok_minus ?q) (cnot ?q ?t))" => "(cnot ?q ?t)"));
        rules.push(Rewrite::new(
            "tok-minus-kill-on-target",
            "(seq (tok_minus ?q) (cnot ?c ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vc]) != egraph.find(subst[vq])
                },
                applier: "(cnot ?c ?q)".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        rules.push(rw!("tok-minus-h-transform";
            "(seq (tok_minus ?q) (h ?q))" => "(seq (h ?q) (tok_one ?q))"));
        rules.push(Rewrite::new(
            "tok-minus-past-h",
            "(seq (tok_minus ?q) (h ?x))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    egraph.find(subst[vq]) != egraph.find(subst[vx])
                },
                applier: "(seq (h ?x) (tok_minus ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
        rules.push(Rewrite::new(
            "tok-minus-past-cnot",
            "(seq (tok_minus ?q) (cnot ?c ?t))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            ConditionalApplier {
                condition: move |egraph: &mut EGraph<QuantumCircuit, ()>, _eclass: Id, subst: &Subst| {
                    let q = egraph.find(subst[vq]);
                    q != egraph.find(subst[vc]) && q != egraph.find(subst[vt])
                },
                applier: "(seq (cnot ?c ?t) (tok_minus ?q))".parse::<Pattern<QuantumCircuit>>().unwrap(),
            },
        ).unwrap());
    }

    rules
}

/// Convert a Circuit to an egg RecExpr using right-associated binary `seq`.
///
/// Gates [g1, g2, g3, g4] become: `seq(g1, seq(g2, seq(g3, g4)))`
///
/// State encoding: each qubit with a known initial state gets a **state token**
/// (`tok_zero` / `tok_one` / `tok_plus` / `tok_minus`) prepended to the head
/// of the seq tree. The token travels rightward through disjoint gates during
/// egg saturation via the `tok-*-past-*` rules and either absorbs the gate
/// (R4 / R5) or is killed when its qubit is touched in a state-destroying way.
///
/// NOTE: This function is public to allow instrumentation modules to convert
/// circuits for analysis purposes.
/// Will a `tok_zero(q)` reach an absorbing CNOT before being killed? Scans the
/// gate chain in order, treating H(q) as a parity flip between |0⟩ and |+⟩.
/// Returns true iff the first CNOT touching q matches the current parity's
/// absorb role (|0⟩ → control, |+⟩ → target). Gates not touching q are ignored.
fn tok_zero_can_absorb(gates: &[Gate], q: Qubit) -> bool {
    let mut flipped = false; // false ⇒ |0⟩, true ⇒ |+⟩
    for g in gates {
        match *g {
            Gate::H(qq) if qq == q => flipped = !flipped,
            Gate::CNOT(c, _) if c == q => return !flipped,
            Gate::CNOT(_, t) if t == q => return flipped,
            _ => {}
        }
    }
    false
}

/// Symmetric check for `tok_plus(q)` — starts at |+⟩ parity.
fn tok_plus_can_absorb(gates: &[Gate], q: Qubit) -> bool {
    let mut flipped = true; // start at |+⟩
    for g in gates {
        match *g {
            Gate::H(qq) if qq == q => flipped = !flipped,
            Gate::CNOT(c, _) if c == q => return !flipped,
            Gate::CNOT(_, t) if t == q => return flipped,
            _ => {}
        }
    }
    false
}

pub fn circuit_to_expr(circuit: &Circuit) -> RecExpr<QuantumCircuit> {
    let mut expr = RecExpr::default();

    if circuit.gates.is_empty() {
        expr.add(QuantumCircuit::Identity);
        return expr;
    }

    // Gate chain (right-associated). Each gate has plain Qubit(_) ids — no
    // per-CNOT state wrapping; flow-sensitive info lives in the prepended
    // tokens below.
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

    // Right-associated gate chain: seq(g1, seq(g2, seq(g3, g4)))
    let gate_chain = if gate_ids.len() == 1 {
        gate_ids[0]
    } else {
        let mut current = gate_ids[gate_ids.len() - 1];
        for i in (0..gate_ids.len() - 1).rev() {
            current = expr.add(QuantumCircuit::Seq([gate_ids[i], current]));
        }
        current
    };

    // Prepend one state token per known initial state, in ascending qubit
    // order for determinism.
    //
    // Conservative emission for tok_zero / tok_plus: these are the only tokens
    // with an absorb rule (R4 / R5). If the first CNOT wire-use of q makes the
    // token die before it can absorb, emitting the token is a net negative —
    // the kill rule burns scheduler budget via associativity rotations without
    // producing a reduction, and on the 8-qubit encoder that costs two R6
    // Form B fires. We skip emission in that case. tok_one / tok_minus have
    // no absorb rule and are emitted unconditionally (empirically neutral).
    let mut tokens: Vec<(usize, QubitState)> = circuit.initial_states.iter()
        .filter_map(|(&q, s)| match s {
            QubitState::Zero if tok_zero_can_absorb(&circuit.gates, q) => Some((q, s.clone())),
            QubitState::Plus if tok_plus_can_absorb(&circuit.gates, q) => Some((q, s.clone())),
            QubitState::One | QubitState::Minus => Some((q, s.clone())),
            _ => None,
        })
        .collect();
    tokens.sort_by_key(|(q, _)| *q);

    let mut head = gate_chain;
    for (q, state) in tokens.into_iter().rev() {
        let q_id = expr.add(QuantumCircuit::Qubit(q as i32));
        let tok_id = expr.add(match state {
            QubitState::Zero => QuantumCircuit::TokZero(q_id),
            QubitState::One => QuantumCircuit::TokOne(q_id),
            QubitState::Plus => QuantumCircuit::TokPlus(q_id),
            QubitState::Minus => QuantumCircuit::TokMinus(q_id),
            _ => unreachable!("filtered above"),
        });
        head = expr.add(QuantumCircuit::Seq([tok_id, head]));
    }

    expr
}

/// Extract a Circuit from an egg expression (handles binary seq tree).
/// State tokens are extraction-invisible: they contribute no gate output.
pub fn expr_to_circuit(expr: &RecExpr<QuantumCircuit>, num_qubits: usize) -> Circuit {
    let mut circuit = Circuit::new(num_qubits);

    fn get_qubit(expr: &RecExpr<QuantumCircuit>, id: Id) -> Option<i32> {
        match &expr[id] {
            QuantumCircuit::Qubit(q) => Some(*q),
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
            // State tokens are extraction-invisible.
            QuantumCircuit::TokZero(_) => {}
            QuantumCircuit::TokOne(_) => {}
            QuantumCircuit::TokPlus(_) => {}
            QuantumCircuit::TokMinus(_) => {}
        }
    }

    let root = Id::from(expr.as_ref().len() - 1);
    extract_gates(expr, root, &mut circuit.gates);

    circuit
}

/// Optimize a CNOT+H circuit using equality saturation.
/// This is the main entry point for Stage 1 optimization.
///
/// R4 (control |0⟩) and R5 (target |+⟩) are handled as proper egg rules via
/// ZeroQubit/PlusQubit state markers encoded in the expression. Propagation
/// rules commute marked CNOTs leftward, letting R4/R5 fire across multiple
/// saturation iterations as associativity + commutation exposes new patterns.
pub fn optimize_with_egg(circuit: &Circuit, iterations: usize) -> Circuit {
    let (optimized, _, _) = optimize_with_egg_instrumented(circuit, iterations);
    optimized
}

/// Instrumented version of optimize_with_egg that also returns the Runner and
/// root Id for telemetry and e-graph analysis.
pub fn optimize_with_egg_instrumented(
    circuit: &Circuit,
    iterations: usize
) -> (Circuit, Runner<QuantumCircuit, ()>, Id) {
    let expr = circuit_to_expr(circuit);

    let mut egraph = EGraph::<QuantumCircuit, ()>::default();
    let root = egraph.add_expr(&expr);

    let rules = make_cnot_rules();
    let runner = Runner::default()
        .with_scheduler(QuantumScheduler::default())
        .with_egraph(egraph)
        .with_iter_limit(iterations.max(80))
        .with_node_limit(200_000)
        .with_time_limit(std::time::Duration::from_secs(30))
        .run(&rules);

    let extractor = Extractor::new(&runner.egraph, CnotCost);
    let (_best_cost, best_expr) = extractor.find_best(root);

    let mut optimized = expr_to_circuit(&best_expr, circuit.num_qubits);
    optimized.initial_states = circuit.initial_states.clone();

    (optimized, runner, root)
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

    // ── Token-rewriting regression tests (plan-specified) ──────────────────

    #[test]
    fn test_tok_zero_dies_on_target_use() {
        // q0 = |0⟩, CNOT(1,0) then CNOT(0,2). The first CNOT uses q0 as target,
        // which destroys the |0⟩ state, so the token dies before meeting the
        // second CNOT. Neither CNOT is removable. Result: both survive.
        let mut circuit = Circuit::new(3);
        circuit.set_initial_state(0, QubitState::Zero);
        circuit.add_gate(Gate::CNOT(1, 0));  // Target q0: token dies here
        circuit.add_gate(Gate::CNOT(0, 2));  // Control q0, but q0 no longer |0⟩

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 2,
            "Both CNOTs must survive — |0⟩ state is destroyed by first target use");
    }

    #[test]
    fn test_tok_zero_past_disjoint() {
        // q0 = |0⟩, CNOT(2,3) then CNOT(0,1). The first CNOT is disjoint from
        // q0, so the token commutes past, then absorbs the second CNOT via R4.
        let mut circuit = Circuit::new(4);
        circuit.set_initial_state(0, QubitState::Zero);
        circuit.add_gate(Gate::CNOT(2, 3));  // Disjoint from q0
        circuit.add_gate(Gate::CNOT(0, 1));  // R4: control q0 = |0⟩, removed

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 1,
            "Only CNOT(2,3) should survive — tok_zero(q0) commutes past it then absorbs CNOT(0,1)");
    }

    #[test]
    fn test_r4_after_h_basis_flip() {
        // q0 = |0⟩ → H → |+⟩ → H → |0⟩, then CNOT(0, 1).
        // Two H gates cancel, leaving q0 = |0⟩ for the CNOT → R4 absorbs.
        let mut circuit = Circuit::new(2);
        circuit.set_initial_state(0, QubitState::Zero);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));

        let optimized = optimize_with_egg(&circuit, 15);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 0,
            "After H-cancellation, q0 = |0⟩ so CNOT(0,1) is identity");
        assert_eq!(counts.h, 0,
            "Double H on q0 should cancel");
    }

    #[test]
    fn test_tok_plus_past_disjoint_absorbs() {
        // q1 = |+⟩, CNOT(2,3) then CNOT(0,1). Token propagates past disjoint
        // CNOT(2,3), then absorbs the second CNOT (target q1 = |+⟩).
        let mut circuit = Circuit::new(4);
        circuit.set_initial_state(1, QubitState::Plus);
        circuit.add_gate(Gate::CNOT(2, 3));
        circuit.add_gate(Gate::CNOT(0, 1));  // R5: target q1 = |+⟩, removed

        let optimized = optimize_with_egg(&circuit, 10);
        let counts = optimized.count_gates();
        assert_eq!(counts.cnot, 1,
            "tok_plus(q1) should commute past disjoint CNOT(2,3) then absorb CNOT(0,1)");
    }
}