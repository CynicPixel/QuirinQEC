//! Circuit to Quirk JSON serializer
//!
//! Converts Quirin's sequential Circuit representation back to Quirk's
//! column-based JSON format for visualization.

use crate::circuit::{Circuit, Gate, QubitState};
use crate::quirk::parser::{QuirkCircuit, QuirkGate, QuirkInit, QuirkError};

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

    // Build init array. `Unknown` qubits never become explicit `0` — Quirk's
    // format has no way to express Unknown, so we encode it via absence:
    // truncate the array at the last non-Unknown position. If an Unknown
    // sits between two known states, truncation would drop information, so
    // we omit `init` entirely in that case (on re-parse, every qubit falls
    // back to Unknown — pessimistic but sound).
    let init = if circuit.initial_states.is_empty() {
        None
    } else {
        let per_q: Vec<&QubitState> = (0..circuit.num_qubits)
            .map(|q| circuit.get_initial_state(q))
            .collect();
        let last_known = per_q.iter().rposition(|s| **s != QubitState::Unknown);
        match last_known {
            None => None,
            Some(end) => {
                let has_interior_unknown = per_q[..=end]
                    .iter()
                    .any(|s| **s == QubitState::Unknown);
                if has_interior_unknown {
                    None
                } else {
                    let arr: Vec<QuirkInit> = per_q[..=end]
                        .iter()
                        .map(|s| match s {
                            QubitState::Zero  => QuirkInit::Index(0),
                            QubitState::One   => QuirkInit::Index(1),
                            QubitState::Plus  => QuirkInit::Named("+".to_string()),
                            QubitState::Minus => QuirkInit::Named("-".to_string()),
                            QubitState::Unknown => unreachable!(),
                        })
                        .collect();
                    Some(arr)
                }
            }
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

    #[test]
    fn serializer_preserves_unknown_via_trailing_truncation() {
        // Known states only on q0 and q1; q2-5 are Unknown. Serializer should
        // truncate `init` at position 1 (trailing Unknowns → absent).
        let mut circuit = Circuit::new(6);
        circuit.set_initial_state(0, QubitState::One);
        circuit.set_initial_state(1, QubitState::Plus);
        circuit.add_gate(Gate::H(0));

        let json = to_quirk_json(&circuit).unwrap();
        let round = parse_quirk_json(&json).unwrap();

        assert_eq!(round.get_initial_state(0), &QubitState::One);
        assert_eq!(round.get_initial_state(1), &QubitState::Plus);
        assert_eq!(round.get_initial_state(2), &QubitState::Unknown);
        assert_eq!(round.get_initial_state(5), &QubitState::Unknown);
    }

    #[test]
    fn serializer_omits_init_when_interior_unknown() {
        // q0=One, q1=Unknown, q2=One — an Unknown sandwiched between known
        // states. We cannot truncate without losing q2, so `init` is omitted
        // entirely and re-parsing yields Unknown across the board.
        let mut circuit = Circuit::new(3);
        circuit.set_initial_state(0, QubitState::One);
        circuit.set_initial_state(2, QubitState::One);
        circuit.add_gate(Gate::H(0));

        let json = to_quirk_json(&circuit).unwrap();
        assert!(!json.contains("\"init\""), "expected omitted init; got {}", json);
        let round = parse_quirk_json(&json).unwrap();
        for q in 0..3 {
            assert_eq!(round.get_initial_state(q), &QubitState::Unknown);
        }
    }
}
