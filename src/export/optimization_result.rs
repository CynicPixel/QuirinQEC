//! Comprehensive optimization result structure for JSON export

use serde::{Serialize, Deserialize};
use std::collections::HashMap;
use crate::circuit::{Circuit, Gate, QubitState};
use crate::instrumentation::{OptimizationTelemetry, Stage2Telemetry};

/// Complete optimization result suitable for UI consumption
#[derive(Debug, Serialize, Deserialize)]
pub struct OptimizationResult {
    pub metadata: ResultMetadata,
    pub input_circuit: CircuitSnapshot,
    pub output_circuit: CircuitSnapshot,
    /// Post-egg / pre-Stage-2 intermediate circuit. Populated only by the
    /// full-pipeline endpoint so the frontend can render the Stage 1 card
    /// and the Stage 2 CNOTs-In/Out delta from a single response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage1_output_circuit: Option<CircuitSnapshot>,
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
    /// Raw Quirk JSON string — used by the frontend to feed Stage 1 output
    /// into Stage 2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quirk_json: Option<String>,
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
        stage1_output_circuit: None,
        telemetry,
    }
}

/// Build an `OptimizationResult` for the full-pipeline endpoint, carrying the
/// post-egg intermediate circuit alongside the final Stage 2 output. The
/// frontend uses the intermediate to paint the Stage 1 card and the Stage 2
/// "CNOTs In → Out" delta from a single `/api/optimize` response.
pub fn build_result_full(
    input: &Circuit,
    after_egg: &Circuit,
    final_circuit: &Circuit,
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
        output_circuit: circuit_to_snapshot(final_circuit),
        stage1_output_circuit: Some(circuit_to_snapshot(after_egg)),
        telemetry,
    }
}

/// Stage 2 optimization result (commutation grouping + GF(2) synthesis).
///
/// Returned by the `/api/optimize/stage2` endpoint. Input is the post-Stage-1
/// circuit the client sends back as Quirk JSON; output is the final
/// synthesized circuit.
#[derive(Debug, Serialize, Deserialize)]
pub struct Stage2Result {
    pub metadata: ResultMetadata,
    pub input_circuit: CircuitSnapshot,
    pub output_circuit: CircuitSnapshot,
    pub stage2_telemetry: Stage2Telemetry,
}

/// Build a `Stage2Result` from the Stage-2 input (post-egg circuit), the
/// final circuit, and the Stage 2 telemetry record.
pub fn build_stage2_result(
    input: &Circuit,
    output: &Circuit,
    stage2_telemetry: Stage2Telemetry,
) -> Stage2Result {
    let timestamp = chrono::Utc::now().to_rfc3339();

    Stage2Result {
        metadata: ResultMetadata {
            quirin_version: env!("CARGO_PKG_VERSION").to_string(),
            timestamp,
            // Stage 2 doesn't run egg, so `egg_iterations` is meaningless here.
            egg_iterations: 0,
        },
        input_circuit: circuit_to_snapshot(input),
        output_circuit: circuit_to_snapshot(output),
        stage2_telemetry,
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
    let quirk_json = crate::quirk::to_quirk_json(circuit).ok();

    CircuitSnapshot {
        num_qubits: circuit.num_qubits,
        gate_count,
        gates,
        initial_states,
        quirk_url,
        quirk_json,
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
