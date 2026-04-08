//! E-graph structure analysis and visualization
//!
//! This module provides tools for analyzing the internal structure of the
//! e-graph produced during equality saturation.

use serde::{Serialize, Deserialize};
use egg::{EGraph, RecExpr};
use crate::rewrite::QuantumCircuit;

/// E-graph structure information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EGraphStructure {
    pub num_classes: usize,
    pub num_nodes: usize,
    pub class_samples: Vec<EClassInfo>,
}

/// Information about a single e-class
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EClassInfo {
    pub class_id: String,
    pub num_nodes: usize,
    pub representative: String,
}

/// Analyze e-graph structure and extract samples
///
/// Returns information about the e-graph's classes and nodes,
/// including samples of representative expressions from each class.
pub fn analyze_egraph(egraph: &EGraph<QuantumCircuit, ()>, max_samples: usize) -> EGraphStructure {
    let num_classes = egraph.number_of_classes();
    let num_nodes = egraph.total_number_of_nodes();

    let mut class_samples = Vec::new();

    // Sample up to max_samples classes
    for class in egraph.classes().take(max_samples) {
        let class_id = format!("{:?}", class.id);
        let num_nodes_in_class = class.nodes.len();

        // Pick a representative node (first one)
        let representative = if let Some(first_node) = class.nodes.first() {
            format!("{:?}", first_node)
        } else {
            "empty".to_string()
        };

        class_samples.push(EClassInfo {
            class_id,
            num_nodes: num_nodes_in_class,
            representative,
        });
    }

    EGraphStructure {
        num_classes,
        num_nodes,
        class_samples,
    }
}

/// Generate Graphviz DOT representation of the e-graph
///
/// This can be rendered with tools like `dot` or online visualizers.
/// For large e-graphs, this can produce very large output.
pub fn egraph_to_dot(egraph: &EGraph<QuantumCircuit, ()>) -> String {
    // Use egg's built-in dot export
    egraph.dot().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::{Circuit, Gate};
    use crate::rewrite::circuit_to_expr;

    #[test]
    fn test_egraph_analysis() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));

        let expr = circuit_to_expr(&circuit);
        let mut egraph = EGraph::<QuantumCircuit, ()>::default();
        egraph.add_expr(&expr);

        let analysis = analyze_egraph(&egraph, 10);

        assert!(analysis.num_classes > 0);
        assert!(analysis.num_nodes > 0);
        assert!(analysis.class_samples.len() > 0);
    }

    #[test]
    fn test_dot_export() {
        let mut circuit = Circuit::new(1);
        circuit.add_gate(Gate::H(0));

        let expr = circuit_to_expr(&circuit);
        let mut egraph = EGraph::<QuantumCircuit, ()>::default();
        egraph.add_expr(&expr);

        let dot = egraph_to_dot(&egraph);

        assert!(dot.contains("digraph"));
        assert!(!dot.is_empty());
    }
}
