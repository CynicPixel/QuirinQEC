//! Circuit to Quirk JSON serializer
//!
//! Converts Quirin's sequential Circuit representation back to Quirk's
//! column-based JSON format for visualization.

use crate::circuit::{Circuit, Gate, QubitState};
use crate::quirk::parser::{QuirkCircuit, QuirkGate, QuirkError};

/// Convert a Circuit to Quirk JSON string
///
/// # Example
/// ```
/// use quirin::*;
/// use quirin::quirk::to_quirk_json;
///
/// let mut circuit = Circuit::new(2);
/// circuit.add_gate(Gate::H(0));
/// circuit.add_gate(Gate::CNOT(0, 1));
/// let json = to_quirk_json(&circuit).unwrap();
/// ```
pub fn to_quirk_json(circuit: &Circuit) -> Result<String, QuirkError> {
    let cols = gates_to_columns(circuit.gates(), circuit.num_qubits);

    // Build init array if there are any non-default initial states
    let init = if circuit.initial_states.is_empty() {
        None
    } else {
        let mut init_array = vec![0; circuit.num_qubits];
        for (qubit, state) in &circuit.initial_states {
            if *qubit < circuit.num_qubits {
                init_array[*qubit] = match state {
                    QubitState::Zero => 0,
                    QubitState::One => 1,
                    QubitState::Plus => 2,
                    QubitState::Minus => 3,
                    QubitState::Unknown => 0,
                };
            }
        }
        // Only include init if it has non-zero values
        if init_array.iter().any(|&v| v != 0) {
            Some(init_array)
        } else {
            None
        }
    };

    let quirk_circuit = QuirkCircuit { cols, init };

    serde_json::to_string(&quirk_circuit)
        .map_err(|e| QuirkError::JsonParseError(e.to_string()))
}

/// Convert a Circuit to a Quirk URL
///
/// # Example
/// ```
/// use quirin::*;
/// use quirin::quirk::to_quirk_url;
///
/// let mut circuit = Circuit::new(2);
/// circuit.add_gate(Gate::H(0));
/// let url = to_quirk_url(&circuit).unwrap();
/// assert!(url.starts_with("https://algassert.com/quirk#circuit="));
/// ```
pub fn to_quirk_url(circuit: &Circuit) -> Result<String, QuirkError> {
    let json = to_quirk_json(circuit)?;
    let encoded = urlencoding::encode(&json);
    Ok(format!("https://algassert.com/quirk#circuit={}", encoded))
}

/// Convert sequential gates to Quirk columns (one gate per column, conservative approach)
fn gates_to_columns(gates: &[Gate], num_qubits: usize) -> Vec<Vec<QuirkGate>> {
    gates.iter().map(|gate| gate_to_column(gate, num_qubits)).collect()
}

/// Convert a single gate to a Quirk column
fn gate_to_column(gate: &Gate, num_qubits: usize) -> Vec<QuirkGate> {
    let mut column = vec![QuirkGate::Identity(1); num_qubits];

    match gate {
        Gate::H(q) => {
            column[*q] = QuirkGate::Gate("H".to_string());
        }
        Gate::CNOT(ctrl, targ) => {
            column[*ctrl] = QuirkGate::Gate("•".to_string());
            column[*targ] = QuirkGate::Gate("X".to_string());
        }
        Gate::CZ(a, b) => {
            column[*a] = QuirkGate::Gate("•".to_string());
            column[*b] = QuirkGate::Gate("Z".to_string());
        }
    }

    column
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quirk::parse_quirk_json;

    #[test]
    fn test_hadamard_to_json() {
        let mut circuit = Circuit::new(1);
        circuit.add_gate(Gate::H(0));

        let json = to_quirk_json(&circuit).unwrap();
        assert!(json.contains("\"H\""));
    }

    #[test]
    fn test_cnot_to_json() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::CNOT(0, 1));

        let json = to_quirk_json(&circuit).unwrap();
        assert!(json.contains("\"•\""));
        assert!(json.contains("\"X\""));
    }

    #[test]
    fn test_round_trip() {
        let mut circuit = Circuit::new(2);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));

        let json = to_quirk_json(&circuit).unwrap();
        let parsed = parse_quirk_json(&json).unwrap();

        assert_eq!(circuit.num_qubits, parsed.num_qubits);
        assert_eq!(circuit.gates().len(), parsed.gates().len());
        assert_eq!(circuit.gates()[0], parsed.gates()[0]);
        assert_eq!(circuit.gates()[1], parsed.gates()[1]);
    }

    #[test]
    fn test_url_generation() {
        let mut circuit = Circuit::new(1);
        circuit.add_gate(Gate::H(0));

        let url = to_quirk_url(&circuit).unwrap();
        assert!(url.starts_with("https://algassert.com/quirk#circuit="));
    }
}
