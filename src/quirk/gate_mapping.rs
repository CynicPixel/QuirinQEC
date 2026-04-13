//! Gate mapping between Quirk strings and Quirin Gate enum

use crate::circuit::Gate;

/// Quirk gate string representations
pub const HADAMARD: &str = "H";
pub const PAULI_X: &str = "X";
pub const PAULI_Z: &str = "Z";
pub const CONTROL: &str = "•";
/// Quirk anti-control (negative control, fires when the controlling qubit is |0⟩).
/// See `Quirk/src/gates/Controls.js:45-62`. We reject columns containing this
/// marker with `QuirkError::UnsupportedGate("◦")`; full decomposition
/// (`H(c); CNOT(c,t); H(c)`) is future work.
pub const ANTI_CONTROL: &str = "◦";
pub const IDENTITY: &str = "1";
pub const SWAP: &str = "Swap";

/// Convert a Quirk gate string to a Quirin Gate
///
/// # Arguments
/// * `quirk_str` - The Quirk gate string (e.g., "H", "X", "•")
/// * `control` - Optional control qubit index (for CNOT)
/// * `qubit` - The qubit this gate acts on
///
/// # Returns
/// * `Some(Gate)` if this is a complete gate
/// * `None` if this is a control marker or identity
pub fn quirk_to_gate(
    quirk_str: &str,
    control: Option<usize>,
    qubit: usize
) -> Option<Gate> {
    match (quirk_str, control) {
        (HADAMARD, None) => Some(Gate::H(qubit)),
        (PAULI_X, Some(ctrl)) => Some(Gate::CNOT(ctrl, qubit)),
        (PAULI_Z, Some(ctrl)) => {
            let (a, b) = if ctrl < qubit { (ctrl, qubit) } else { (qubit, ctrl) };
            Some(Gate::CZ(a, b))
        }
        (CONTROL, _) => None, // Control marker, not a complete gate
        (IDENTITY, _) => None, // Identity/no-op
        _ => None,
    }
}

/// Check if a Quirk string represents a control marker
pub fn is_control(s: &str) -> bool {
    s == CONTROL
}

/// Check if a Quirk string represents identity/no-op
pub fn is_identity(s: &str) -> bool {
    s == IDENTITY || s.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hadamard_mapping() {
        let gate = quirk_to_gate("H", None, 0);
        assert_eq!(gate, Some(Gate::H(0)));
    }

    #[test]
    fn test_cnot_mapping() {
        let gate = quirk_to_gate("X", Some(0), 1);
        assert_eq!(gate, Some(Gate::CNOT(0, 1)));
    }

    #[test]
    fn test_cz_mapping() {
        let gate = quirk_to_gate("Z", Some(1), 0);
        assert_eq!(gate, Some(Gate::CZ(0, 1))); // Normalized order
    }

    #[test]
    fn test_control_marker() {
        assert!(is_control("•"));
        assert!(!is_control("H"));
    }

    #[test]
    fn test_identity() {
        assert!(is_identity("1"));
        assert!(is_identity(""));
        assert!(!is_identity("H"));
    }
}
