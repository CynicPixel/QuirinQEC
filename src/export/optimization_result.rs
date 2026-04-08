//! Comprehensive optimization result structure for JSON export

use serde::{Serialize, Deserialize};
use std::collections::HashMap;
use crate::circuit::{Circuit, Gate, QubitState};
use crate::instrumentation::OptimizationTelemetry;

/// Complete optimization result suitable for UI consumption
#[derive(Debug, Serialize, Deserialize)]
pub struct OptimizationResult {
    pub metadata: ResultMetadata,
    pub input_circuit: CircuitSnapshot,
    pub output_circuit: CircuitSnapshot,
    pub telemetry: OptimizationTelemetry,
}

/// Metadata about the optimization run
#[derive(Debug, Serialize, Deserialize)]
pub struct ResultMetadata {
    pub quirin_version: String,
    pub timestamp: String,
    pub egg_iterations: usize,
}

/// Gate count statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateCount {
    pub cnot: usize,
    pub h: usize,
    pub cz: usize,
    pub total: usize,
}

/// Snapshot of a circuit at a point in time
#[derive(Debug, Serialize, Deserialize)]
pub struct CircuitSnapshot {
    pub num_qubits: usize,
    pub gate_count: GateCount,
    pub gates: Vec<SerializedGate>,
    pub initial_states: HashMap<usize, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quirk_url: Option<String>,
}

/// Serialized gate representation
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SerializedGate {
    CNOT { control: usize, target: usize },
    H { qubit: usize },
    CZ { qubit_a: usize, qubit_b: usize },
}

impl From<&Gate> for SerializedGate {
    fn from(gate: &Gate) -> Self {
        match gate {
            Gate::CNOT(c, t) => SerializedGate::CNOT { control: *c, target: *t },
            Gate::H(q) => SerializedGate::H { qubit: *q },
            Gate::CZ(a, b) => SerializedGate::CZ { qubit_a: *a, qubit_b: *b },
        }
    }
}

/// Build an OptimizationResult from circuits and telemetry
pub fn build_result(
    input: &Circuit,
    output: &Circuit,
    telemetry: OptimizationTelemetry,
    egg_iterations: usize,
) -> OptimizationResult {
    let timestamp = chrono::Utc::now().to_rfc3339();

    OptimizationResult {
        metadata: ResultMetadata {
            quirin_version: env!("CARGO_PKG_VERSION").to_string(),
            timestamp,
            egg_iterations,
        },
        input_circuit: circuit_to_snapshot(input),
        output_circuit: circuit_to_snapshot(output),
        telemetry,
    }
}

/// Convert a Circuit to a CircuitSnapshot
fn circuit_to_snapshot(circuit: &Circuit) -> CircuitSnapshot {
    let gate_counts = circuit.count_gates();
    let gate_count = GateCount {
        cnot: gate_counts.cnot,
        h: gate_counts.h,
        cz: gate_counts.cz,
        total: gate_counts.cnot + gate_counts.h + gate_counts.cz,
    };

    let gates: Vec<SerializedGate> = circuit.gates().iter().map(|g| g.into()).collect();

    let initial_states: HashMap<usize, String> = circuit
        .initial_states
        .iter()
        .map(|(q, state)| (*q, qubit_state_to_string(state)))
        .collect();

    let quirk_url = crate::quirk::to_quirk_url(circuit).ok();

    CircuitSnapshot {
        num_qubits: circuit.num_qubits,
        gate_count,
        gates,
        initial_states,
        quirk_url,
    }
}

fn qubit_state_to_string(state: &QubitState) -> String {
    match state {
        QubitState::Zero => "Zero".to_string(),
        QubitState::One => "One".to_string(),
        QubitState::Plus => "Plus".to_string(),
        QubitState::Minus => "Minus".to_string(),
        QubitState::Unknown => "Unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_circuit_snapshot() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));

        let snapshot = circuit_to_snapshot(&circuit);

        assert_eq!(snapshot.num_qubits, 2);
        assert_eq!(snapshot.gate_count.h, 1);
        assert_eq!(snapshot.gate_count.cnot, 1);
        assert_eq!(snapshot.gates.len(), 2);
    }
}
