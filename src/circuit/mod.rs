//! Quantum Circuit Representation
//!
//! This module defines the core data structures for representing quantum circuits
//! with CNOT and Hadamard gates.

use std::fmt;
use std::collections::HashMap;
use serde::{Serialize, Deserialize};

/// A qubit index (0-indexed)
pub type Qubit = usize;

/// Initial qubit state (for state-dependent optimizations)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QubitState {
    /// Computational basis |0⟩
    Zero,
    /// Computational basis |1⟩
    One,
    /// Superposition |+⟩ = (|0⟩ + |1⟩)/√2
    Plus,
    /// Superposition |-⟩ = (|0⟩ - |1⟩)/√2
    Minus,
    /// Unknown/arbitrary state
    Unknown,
}

impl Default for QubitState {
    fn default() -> Self {
        QubitState::Zero  // Default initialization to |0⟩
    }
}

/// Quantum gates supported in the circuit
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gate {
    /// Controlled-NOT gate: CNOT(control, target)
    CNOT(Qubit, Qubit),
    /// Hadamard gate: H(qubit)
    H(Qubit),
    /// Controlled-Z gate: CZ(qubit_a, qubit_b)
    /// Note: CZ is symmetric, order doesn't matter
    CZ(Qubit, Qubit),
}

impl fmt::Display for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Gate::CNOT(c, t) => write!(f, "CNOT({}, {})", c, t),
            Gate::H(q) => write!(f, "H({})", q),
            Gate::CZ(a, b) => write!(f, "CZ({}, {})", a, b),
        }
    }
}

impl Gate {
    /// Returns the qubits this gate acts on
    pub fn qubits(&self) -> Vec<Qubit> {
        match self {
            Gate::CNOT(c, t) => vec![*c, *t],
            Gate::H(q) => vec![*q],
            Gate::CZ(a, b) => vec![*a, *b],
        }
    }

    /// Check if this gate is disjoint from another (no shared qubits)
    pub fn is_disjoint(&self, other: &Gate) -> bool {
        let self_qubits: std::collections::HashSet<_> = self.qubits().into_iter().collect();
        let other_qubits: std::collections::HashSet<_> = other.qubits().into_iter().collect();
        self_qubits.is_disjoint(&other_qubits)
    }
}

/// A quantum circuit represented as a sequence of gates
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Circuit {
    /// Number of qubits in the circuit
    pub num_qubits: usize,
    /// Sequence of gates
    pub gates: Vec<Gate>,
    /// Initial state of each qubit (for state-dependent optimization)
    pub initial_states: HashMap<Qubit, QubitState>,
}

impl Circuit {
    /// Create a new empty circuit with the specified number of qubits.
    /// All qubits initialized to Unknown state by default.
    /// Use `set_initial_state()` to specify known states (e.g., |0⟩ for ancillas).
    pub fn new(num_qubits: usize) -> Self {
        Circuit {
            num_qubits,
            gates: Vec::new(),
            initial_states: HashMap::new(),
        }
    }

    /// Create a circuit with custom initial states
    pub fn with_initial_states(num_qubits: usize, states: HashMap<Qubit, QubitState>) -> Self {
        Circuit {
            num_qubits,
            gates: Vec::new(),
            initial_states: states,
        }
    }

    /// Set the initial state of a qubit
    pub fn set_initial_state(&mut self, qubit: Qubit, state: QubitState) {
        assert!(qubit < self.num_qubits, "Qubit index {} out of range", qubit);
        self.initial_states.insert(qubit, state);
    }

    /// Get the initial state of a qubit
    pub fn get_initial_state(&self, qubit: Qubit) -> &QubitState {
        self.initial_states.get(&qubit).unwrap_or(&QubitState::Unknown)
    }

    /// Add a gate to the circuit
    pub fn add_gate(&mut self, gate: Gate) {
        // Validate qubit indices
        for &q in &gate.qubits() {
            assert!(q < self.num_qubits, "Qubit index {} out of range", q);
        }
        self.gates.push(gate);
    }

    /// Count gates by type
    pub fn count_gates(&self) -> GateCount {
        let mut count = GateCount::default();
        for gate in &self.gates {
            match gate {
                Gate::CNOT(_, _) => count.cnot += 1,
                Gate::H(_) => count.h += 1,
                Gate::CZ(_, _) => count.cz += 1,
            }
        }
        count
    }

    /// Get the circuit depth (critical path length)
    pub fn depth(&self) -> usize {
        let mut qubit_times = vec![0; self.num_qubits];
        
        for gate in self.gates() {
            let qubits = gate.qubits();
            let max_time = qubits.iter().map(|&q| qubit_times[q]).max().unwrap_or(0);
            for &q in &qubits {
                qubit_times[q] = max_time + 1;
            }
        }
        
        qubit_times.into_iter().max().unwrap_or(0)
    }

    /// Get gates as a slice
    pub fn gates(&self) -> &[Gate] {
        &self.gates
    }

    /// Extract CNOT-only subcircuits separated by Hadamard gates
    /// Returns a vector of (start_idx, end_idx) pairs for CNOT islands
    pub fn cnot_islands(&self) -> Vec<(usize, usize)> {
        let mut islands = Vec::new();
        let mut island_start = None;

        for (idx, gate) in self.gates.iter().enumerate() {
            match gate {
                Gate::CNOT(_, _) => {
                    if island_start.is_none() {
                        island_start = Some(idx);
                    }
                }
                Gate::H(_) | Gate::CZ(_, _) => {
                    if let Some(start) = island_start {
                        islands.push((start, idx));
                        island_start = None;
                    }
                }
            }
        }

        // Handle trailing CNOT island
        if let Some(start) = island_start {
            islands.push((start, self.gates.len()));
        }

        islands
    }
}

impl fmt::Display for Circuit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Circuit({} qubits):", self.num_qubits)?;
        writeln!(f, "Initial states:")?;
        for q in 0..self.num_qubits {
            writeln!(f, "  q{}: {:?}", q, self.get_initial_state(q))?;
        }
        writeln!(f, "Gates:")?;
        for (idx, gate) in self.gates.iter().enumerate() {
            writeln!(f, "  {}: {}", idx, gate)?;
        }
        Ok(())
    }
}

/// Gate count statistics
#[derive(Debug, Default, Clone, Copy)]
pub struct GateCount {
    pub cnot: usize,
    pub h: usize,
    pub cz: usize,
}

impl fmt::Display for GateCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CNOT: {}, H: {}, CZ: {}",
            self.cnot, self.h, self.cz
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_circuit_creation() {
        let mut circuit = Circuit::new(3);
        circuit.add_gate(Gate::H(0));
        circuit.add_gate(Gate::CNOT(0, 1));
        circuit.add_gate(Gate::CNOT(1, 2));
        
        assert_eq!(circuit.gates.len(), 3);
        let counts = circuit.count_gates();
        assert_eq!(counts.cnot, 2);
        assert_eq!(counts.h, 1);
    }

    #[test]
    fn test_initial_states() {
        let mut circuit = Circuit::new(3);
        // Default state is Unknown
        assert_eq!(circuit.get_initial_state(0), &QubitState::Unknown);
        
        circuit.set_initial_state(0, QubitState::Zero);
        assert_eq!(circuit.get_initial_state(0), &QubitState::Zero);
        
        circuit.set_initial_state(1, QubitState::Plus);
        assert_eq!(circuit.get_initial_state(1), &QubitState::Plus);
    }

    #[test]
    fn test_gate_disjoint() {
        let gate1 = Gate::CNOT(0, 1);
        let gate2 = Gate::CNOT(2, 3);
        let gate3 = Gate::CNOT(1, 2);

        assert!(gate1.is_disjoint(&gate2));
        assert!(!gate1.is_disjoint(&gate3));
    }

    #[test]
    fn test_cnot_islands() {
        let mut circuit = Circuit::new(4);
        circuit.add_gate(Gate::CNOT(0, 1));  // Island 1 start
        circuit.add_gate(Gate::CNOT(1, 2));
        circuit.add_gate(Gate::H(0));         // Separator
        circuit.add_gate(Gate::CNOT(2, 3));  // Island 2 start
        circuit.add_gate(Gate::CNOT(3, 0));
        circuit.add_gate(Gate::H(1));         // Separator
        circuit.add_gate(Gate::CNOT(0, 2));  // Island 3 start

        let islands = circuit.cnot_islands();
        assert_eq!(islands.len(), 3);
        assert_eq!(islands[0], (0, 2));
        assert_eq!(islands[1], (3, 5));
        assert_eq!(islands[2], (6, 7));
    }
}