//! Quirk JSON to Circuit parser

use crate::circuit::{Circuit, Gate, QubitState};
use crate::quirk::gate_mapping::{quirk_to_gate, is_control, is_identity};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Quirk gate value (can be string or integer for identity)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum QuirkGate {
    Gate(String),
    Identity(i32),
}

impl QuirkGate {
    pub fn as_str(&self) -> &str {
        match self {
            QuirkGate::Gate(s) => s.as_str(),
            QuirkGate::Identity(_) => "1",
        }
    }
}

/// Quirk circuit JSON structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuirkCircuit {
    pub cols: Vec<Vec<QuirkGate>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub init: Option<Vec<i32>>,
}

/// Errors that can occur during Quirk parsing
#[derive(Debug, Clone)]
pub enum QuirkError {
    InvalidUrl(String),
    JsonParseError(String),
    UnsupportedGate(String),
    MalformedControl { column: usize, control_qubit: usize },
    QubitOutOfBounds { qubit: usize, max: usize },
    EmptyCircuit,
}

impl fmt::Display for QuirkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QuirkError::InvalidUrl(msg) => write!(f, "Invalid Quirk URL: {}", msg),
            QuirkError::JsonParseError(msg) => write!(f, "JSON parse error: {}", msg),
            QuirkError::UnsupportedGate(gate) => {
                write!(f, "Unsupported gate '{}' (Quirin supports H, CNOT, CZ only)", gate)
            }
            QuirkError::MalformedControl { column, control_qubit } => {
                write!(f, "Control marker at column {}, qubit {} has no target", column, control_qubit)
            }
            QuirkError::QubitOutOfBounds { qubit, max } => {
                write!(f, "Qubit index {} exceeds circuit size {}", qubit, max)
            }
            QuirkError::EmptyCircuit => write!(f, "Circuit has no gates"),
        }
    }
}

impl std::error::Error for QuirkError {}

/// Parse a Quirk URL into a Circuit
///
/// # Example
/// ```
/// use quirin::quirk::parse_quirk_url;
///
/// let url = "https://algassert.com/quirk#circuit={\"cols\":[[\"H\"]]}";
/// let circuit = parse_quirk_url(url).unwrap();
/// ```
pub fn parse_quirk_url(url: &str) -> Result<Circuit, QuirkError> {
    // Extract fragment after #circuit=
    let fragment = url
        .split("#circuit=")
        .nth(1)
        .ok_or_else(|| QuirkError::InvalidUrl("No #circuit= fragment found".to_string()))?;

    // Try URL decoding
    let decoded = urlencoding::decode(fragment)
        .map_err(|e| QuirkError::InvalidUrl(format!("URL decode error: {}", e)))?;

    parse_quirk_json(&decoded)
}

/// Parse Quirk JSON string into a Circuit
///
/// # Example
/// ```
/// use quirin::quirk::parse_quirk_json;
///
/// let json = r#"{"cols":[["H"],["•","X"]]}"#;
/// let circuit = parse_quirk_json(json).unwrap();
/// assert_eq!(circuit.gates().len(), 2);
/// ```
pub fn parse_quirk_json(json: &str) -> Result<Circuit, QuirkError> {
    let quirk_circuit: QuirkCircuit = serde_json::from_str(json)
        .map_err(|e| QuirkError::JsonParseError(e.to_string()))?;

    if quirk_circuit.cols.is_empty() {
        return Err(QuirkError::EmptyCircuit);
    }

    // Determine number of qubits from max column length
    let num_qubits = quirk_circuit.cols
        .iter()
        .map(|col| col.len())
        .max()
        .unwrap_or(0);

    if num_qubits == 0 {
        return Err(QuirkError::EmptyCircuit);
    }

    let gates = columns_to_gates(&quirk_circuit.cols, num_qubits)?;

    let mut circuit = Circuit::new(num_qubits);

    // Parse initial states if provided
    if let Some(init) = &quirk_circuit.init {
        for (qubit, &value) in init.iter().enumerate() {
            if qubit >= num_qubits {
                continue; // Skip if init array is longer than circuit
            }
            let state = match value {
                0 => QubitState::Zero,
                1 => QubitState::One,
                // Quirk also supports 2 for |+⟩ and 3 for |-⟩ in some versions
                2 => QubitState::Plus,
                3 => QubitState::Minus,
                _ => QubitState::Unknown,
            };
            circuit.set_initial_state(qubit, state);
        }
    }

    for gate in gates {
        circuit.add_gate(gate);
    }

    Ok(circuit)
}

/// Convert Quirk columns to sequential gates
fn columns_to_gates(cols: &[Vec<QuirkGate>], num_qubits: usize) -> Result<Vec<Gate>, QuirkError> {
    let mut gates = Vec::new();

    for (col_idx, column) in cols.iter().enumerate() {
        let col_gates = process_column(column, col_idx, num_qubits)?;
        gates.extend(col_gates);
    }

    Ok(gates)
}

/// Process a single column and extract all gates
fn process_column(column: &[QuirkGate], col_idx: usize, num_qubits: usize) -> Result<Vec<Gate>, QuirkError> {
    let mut gates = Vec::new();
    let mut control_indices = Vec::new();

    // First pass: identify control markers
    for (qubit, gate) in column.iter().enumerate() {
        let gate_str = gate.as_str();
        if is_control(gate_str) {
            control_indices.push(qubit);
        }
    }

    // Second pass: process gates and bind controls
    let mut used_controls = vec![false; control_indices.len()];

    for (qubit, gate) in column.iter().enumerate() {
        let gate_str = gate.as_str();

        if qubit >= num_qubits {
            return Err(QuirkError::QubitOutOfBounds { qubit, max: num_qubits });
        }

        if is_control(gate_str) || is_identity(gate_str) {
            continue; // Skip control markers and identities
        }

        // Check if this gate is a known Quirk gate
        if !matches!(gate_str, "H" | "X" | "Z" | "Y" | "Swap") {
            return Err(QuirkError::UnsupportedGate(gate_str.to_string()));
        }

        // Find nearest control (above or below this qubit)
        // Prefer control above, but if none, look below
        let control = control_indices
            .iter()
            .enumerate()
            .rev()
            .find(|(_, &ctrl_qubit)| ctrl_qubit < qubit)
            .or_else(|| {
                control_indices
                    .iter()
                    .enumerate()
                    .find(|(_, &ctrl_qubit)| ctrl_qubit > qubit)
            })
            .map(|(idx, &ctrl_qubit)| {
                used_controls[idx] = true;
                ctrl_qubit
            });

        if let Some(parsed_gate) = quirk_to_gate(gate_str, control, qubit) {
            gates.push(parsed_gate);
        } else if gate_str == "Y" {
            // Pauli-Y not directly supported
            return Err(QuirkError::UnsupportedGate(format!("Y (use H-X-H decomposition)")));
        } else if gate_str == "Swap" {
            // SWAP not directly supported
            return Err(QuirkError::UnsupportedGate(format!("Swap (use 3-CNOT decomposition)")));
        }
    }

    // Check for unused controls
    for (idx, &used) in used_controls.iter().enumerate() {
        if !used {
            return Err(QuirkError::MalformedControl {
                column: col_idx,
                control_qubit: control_indices[idx],
            });
        }
    }

    Ok(gates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_hadamard() {
        let json = r#"{"cols":[["H"]]}"#;
        let circuit = parse_quirk_json(json).unwrap();
        assert_eq!(circuit.num_qubits, 1);
        assert_eq!(circuit.gates().len(), 1);
        assert_eq!(circuit.gates()[0], Gate::H(0));
    }

    #[test]
    fn test_parse_cnot() {
        let json = r#"{"cols":[["•","X"]]}"#;
        let circuit = parse_quirk_json(json).unwrap();
        assert_eq!(circuit.num_qubits, 2);
        assert_eq!(circuit.gates().len(), 1);
        assert_eq!(circuit.gates()[0], Gate::CNOT(0, 1));
    }

    #[test]
    fn test_parse_multiple_columns() {
        let json = r#"{"cols":[["H"],["•","X"]]}"#;
        let circuit = parse_quirk_json(json).unwrap();
        assert_eq!(circuit.gates().len(), 2);
        assert_eq!(circuit.gates()[0], Gate::H(0));
        assert_eq!(circuit.gates()[1], Gate::CNOT(0, 1));
    }

    #[test]
    fn test_parse_with_identity() {
        let json = r#"{"cols":[[1,"H"]]}"#;
        let circuit = parse_quirk_json(json).unwrap();
        assert_eq!(circuit.num_qubits, 2);
        assert_eq!(circuit.gates().len(), 1);
        assert_eq!(circuit.gates()[0], Gate::H(1));
    }

    #[test]
    fn test_unsupported_gate() {
        let json = r#"{"cols":[["RX"]]}"#;
        let result = parse_quirk_json(json);
        assert!(matches!(result, Err(QuirkError::UnsupportedGate(_))));
    }

    #[test]
    fn test_malformed_control() {
        let json = r#"{"cols":[["•"]]}"#;
        let result = parse_quirk_json(json);
        assert!(matches!(result, Err(QuirkError::MalformedControl { .. })));
    }

    #[test]
    fn test_empty_circuit() {
        let json = r#"{"cols":[]}"#;
        let result = parse_quirk_json(json);
        assert!(matches!(result, Err(QuirkError::EmptyCircuit)));
    }
}
