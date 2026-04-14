//! Multi-extraction strategies for exploring cost trade-offs
//!
//! This module runs extraction with multiple cost functions to show
//! alternative optimization strategies (min CNOT vs. min depth vs. balanced).

use serde::{Serialize, Deserialize};
use egg::{CostFunction, Extractor, EGraph, Id, Language};
use crate::rewrite::{QuantumCircuit, expr_to_circuit, circuit_to_expr};
use crate::circuit::{Circuit, Gate};

/// Result from a single extraction strategy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractionResult {
    pub strategy: String,
    pub cost: usize,
    pub cnot_count: usize,
    pub h_count: usize,
    pub total_gates: usize,
}

/// Depth-minimizing cost function
struct DepthCost;

impl CostFunction<QuantumCircuit> for DepthCost {
    type Cost = usize;

    fn cost<C>(&mut self, enode: &QuantumCircuit, mut costs: C) -> Self::Cost
    where
        C: FnMut(Id) -> Self::Cost,
    {
        match enode {
            QuantumCircuit::CNOT(_) => 10, // Gates have depth cost
            QuantumCircuit::H(_) => 10,
            QuantumCircuit::Qubit(_) => 0,
            QuantumCircuit::Identity => 0,
            QuantumCircuit::TokZero(_) => 0,
            QuantumCircuit::TokOne(_) => 0,
            QuantumCircuit::TokPlus(_) => 0,
            QuantumCircuit::TokMinus(_) => 0,
            QuantumCircuit::Seq([l, r]) => {
                // Sequential: depth adds (not concurrent)
                costs(*l) + costs(*r)
            }
        }
    }
}

/// Total gate count minimizing cost
struct TotalGateCost;

impl CostFunction<QuantumCircuit> for TotalGateCost {
    type Cost = usize;

    fn cost<C>(&mut self, enode: &QuantumCircuit, mut costs: C) -> Self::Cost
    where
        C: FnMut(Id) -> Self::Cost,
    {
        let op_cost = match enode {
            QuantumCircuit::CNOT(_) => 1,
            QuantumCircuit::H(_) => 1,
            QuantumCircuit::Qubit(_) => 0,
            QuantumCircuit::Identity => 0,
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

/// CNOT-prioritizing cost (current default)
struct CnotPriorityCost;

impl CostFunction<QuantumCircuit> for CnotPriorityCost {
    type Cost = usize;

    fn cost<C>(&mut self, enode: &QuantumCircuit, mut costs: C) -> Self::Cost
    where
        C: FnMut(Id) -> Self::Cost,
    {
        let op_cost = match enode {
            QuantumCircuit::CNOT(_) => 100, // High cost - minimize CNOTs
            QuantumCircuit::H(_) => 1,      // Low cost - H is cheap
            QuantumCircuit::Qubit(_) => 0,
            QuantumCircuit::Identity => 0,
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

/// Extract circuits using multiple cost strategies
pub fn extract_multiple_strategies(
    egraph: &EGraph<QuantumCircuit, ()>,
    root: Id,
    num_qubits: usize,
) -> Vec<ExtractionResult> {
    let mut results = Vec::new();

    // Strategy 1: Minimize CNOTs (default)
    let extractor_cnot = Extractor::new(egraph, CnotPriorityCost);
    let (cost_cnot, expr_cnot) = extractor_cnot.find_best(root);
    let circuit_cnot = expr_to_circuit(&expr_cnot, num_qubits);
    let counts_cnot = circuit_cnot.count_gates();
    results.push(ExtractionResult {
        strategy: "min_cnot".to_string(),
        cost: cost_cnot,
        cnot_count: counts_cnot.cnot,
        h_count: counts_cnot.h,
        total_gates: counts_cnot.cnot + counts_cnot.h + counts_cnot.cz,
    });

    // Strategy 2: Minimize depth
    let extractor_depth = Extractor::new(egraph, DepthCost);
    let (cost_depth, expr_depth) = extractor_depth.find_best(root);
    let circuit_depth = expr_to_circuit(&expr_depth, num_qubits);
    let counts_depth = circuit_depth.count_gates();
    results.push(ExtractionResult {
        strategy: "min_depth".to_string(),
        cost: cost_depth,
        cnot_count: counts_depth.cnot,
        h_count: counts_depth.h,
        total_gates: counts_depth.cnot + counts_depth.h + counts_depth.cz,
    });

    // Strategy 3: Minimize total gates
    let extractor_total = Extractor::new(egraph, TotalGateCost);
    let (cost_total, expr_total) = extractor_total.find_best(root);
    let circuit_total = expr_to_circuit(&expr_total, num_qubits);
    let counts_total = circuit_total.count_gates();
    results.push(ExtractionResult {
        strategy: "min_total_gates".to_string(),
        cost: cost_total,
        cnot_count: counts_total.cnot,
        h_count: counts_total.h,
        total_gates: counts_total.cnot + counts_total.h + counts_total.cz,
    });

    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::Circuit;
    use crate::rewrite::circuit_to_expr;

    #[test]
    fn test_multi_extraction() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));

        let expr = circuit_to_expr(&circuit);
        let mut egraph = EGraph::<QuantumCircuit, ()>::default();
        let root = egraph.add_expr(&expr);

        let results = extract_multiple_strategies(&egraph, root, 2);

        assert_eq!(results.len(), 3);
        assert!(results.iter().any(|r| r.strategy == "min_cnot"));
        assert!(results.iter().any(|r| r.strategy == "min_depth"));
        assert!(results.iter().any(|r| r.strategy == "min_total_gates"));
    }
}
