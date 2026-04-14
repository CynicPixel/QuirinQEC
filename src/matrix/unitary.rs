//! Full-unitary equivalence oracle for CNOT + H + CZ circuits.
//!
//! The parent [`super`] module ships a GF(2) matrix oracle
//! ([`super::cnot_sequence_to_matrix`]) that is exact and O(n²) but
//! restricted to pure CNOT sequences — it cannot see across H barriers.
//! This module ports the core of Quirk's complex-matrix math
//! (`Quirk/src/math/Matrix.js`, ~1.4k LOC of vanilla JS) as a minimal
//! Rust port so the optimizer can verify whole-pipeline correctness
//! including every rewrite that shuffles gates through Hadamards.
//!
//! The encoding convention is little-endian: qubit `q` is bit `q` of
//! the basis-state index. This matches Quirk (`Matrix.js:652`
//! `expandedForQubitInRegister`).
//!
//! The full Hilbert space has dimension 2ⁿ, so composing gates costs
//! O(4ⁿ) per multiply; callers should gate invocations on small n
//! (`Circuit::num_qubits ≤ 8` is the practical ceiling for
//! `debug_assert!`-sized budgets).

use crate::circuit::{Circuit, Gate};
use std::ops::{Add, Mul, Neg, Sub};

// ======================================================================
// Complex number
// ======================================================================

/// Complex number in rectangular form (f64 real + f64 imaginary).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };

    pub const fn new(re: f64, im: f64) -> Self {
        Complex { re, im }
    }

    /// The imaginary unit i.
    pub const fn i() -> Self {
        Complex { re: 0.0, im: 1.0 }
    }

    /// Complex conjugate: (a + bi)* = a - bi.
    pub fn conj(self) -> Self {
        Complex {
            re: self.re,
            im: -self.im,
        }
    }

    /// Squared modulus: |z|² = a² + b². Faster than `abs` when only a
    /// relative comparison is needed.
    pub fn norm2(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// Modulus: |z| = √(a² + b²).
    pub fn abs(self) -> f64 {
        self.norm2().sqrt()
    }
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, rhs: Self) -> Complex {
        Complex {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl Sub for Complex {
    type Output = Complex;
    fn sub(self, rhs: Self) -> Complex {
        Complex {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, rhs: Self) -> Complex {
        Complex {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

impl Neg for Complex {
    type Output = Complex;
    fn neg(self) -> Complex {
        Complex {
            re: -self.re,
            im: -self.im,
        }
    }
}

// ======================================================================
// Complex dense matrix
// ======================================================================

/// Dense row-major complex matrix. Row-major lets us pass rows as
/// contiguous slices for locality, matching Quirk's JS `buffer` layout.
#[derive(Clone, Debug)]
pub struct ComplexMatrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<Complex>,
}

impl ComplexMatrix {
    pub fn zeros(rows: usize, cols: usize) -> Self {
        ComplexMatrix {
            rows,
            cols,
            data: vec![Complex::ZERO; rows * cols],
        }
    }

    pub fn identity(n: usize) -> Self {
        let mut m = Self::zeros(n, n);
        for i in 0..n {
            m.set(i, i, Complex::ONE);
        }
        m
    }

    #[inline]
    pub fn get(&self, r: usize, c: usize) -> Complex {
        self.data[r * self.cols + c]
    }

    #[inline]
    pub fn set(&mut self, r: usize, c: usize, v: Complex) {
        self.data[r * self.cols + c] = v;
    }

    /// Standard O(n·m·p) matrix multiplication. Skips zero rows of
    /// `self` to speed up gate matrices, which are sparse (CNOT is a
    /// permutation, CZ is diagonal, expand_single-H is block-diagonal).
    pub fn multiply(&self, other: &Self) -> Self {
        assert_eq!(
            self.cols, other.rows,
            "matrix dimension mismatch: ({}x{}) · ({}x{})",
            self.rows, self.cols, other.rows, other.cols
        );
        let mut out = Self::zeros(self.rows, other.cols);
        for i in 0..self.rows {
            for k in 0..self.cols {
                let a = self.get(i, k);
                if a == Complex::ZERO {
                    continue;
                }
                for j in 0..other.cols {
                    let cur = out.get(i, j);
                    out.set(i, j, cur + a * other.get(k, j));
                }
            }
        }
        out
    }

    /// Conjugate transpose (Hermitian adjoint): `(A†)[j,i] = conj(A[i,j])`.
    /// Port of `Matrix.js:281 adjoint`.
    pub fn conjugate_transpose(&self) -> Self {
        let mut out = Self::zeros(self.cols, self.rows);
        for i in 0..self.rows {
            for j in 0..self.cols {
                out.set(j, i, self.get(i, j).conj());
            }
        }
        out
    }

    /// True iff `A · A† ≈ I` within ε. Port of `Matrix.js:315 isUnitary`.
    pub fn is_unitary_within(&self, eps: f64) -> bool {
        if self.rows != self.cols {
            return false;
        }
        let p = self.multiply(&self.conjugate_transpose());
        let id = Self::identity(self.rows);
        p.approx_eq(&id, eps)
    }

    /// Entry-wise comparison: every pair (a[i,j], b[i,j]) satisfies
    /// |a - b| ≤ ε.
    pub fn approx_eq(&self, other: &Self, eps: f64) -> bool {
        if self.rows != other.rows || self.cols != other.cols {
            return false;
        }
        for (lhs, rhs) in self.data.iter().zip(other.data.iter()) {
            if (*lhs - *rhs).abs() > eps {
                return false;
            }
        }
        true
    }
}

// ======================================================================
// Single-gate matrices
// ======================================================================

/// Hadamard 2×2: (1/√2)[[1, 1], [1, -1]].
fn h_2x2() -> ComplexMatrix {
    let s = 1.0 / 2.0_f64.sqrt();
    let mut m = ComplexMatrix::zeros(2, 2);
    m.set(0, 0, Complex::new(s, 0.0));
    m.set(0, 1, Complex::new(s, 0.0));
    m.set(1, 0, Complex::new(s, 0.0));
    m.set(1, 1, Complex::new(-s, 0.0));
    m
}

/// Expand a single-qubit 2×2 unitary to act on qubit `q` of an n-qubit
/// register, identity on the other n-1 qubits. Little-endian: bit `q`
/// of the basis-state index addresses qubit `q`. Port of
/// `Matrix.js:652 expandedForQubitInRegister` (simplified — we
/// enumerate entries directly instead of composing Kronecker products).
fn expand_single(m: &ComplexMatrix, q: usize, n: usize) -> ComplexMatrix {
    assert_eq!(m.rows, 2, "single-qubit gate must be 2x2");
    assert_eq!(m.cols, 2, "single-qubit gate must be 2x2");
    assert!(q < n, "qubit index {} out of range for {} qubits", q, n);

    let size = 1usize << n;
    let mask = 1usize << q;
    let mut out = ComplexMatrix::zeros(size, size);

    for i in 0..size {
        for j in 0..size {
            // All bits except `q` must agree — otherwise the
            // identity-on-other-qubits factor kills the entry.
            if (i & !mask) != (j & !mask) {
                continue;
            }
            let i_q = (i >> q) & 1;
            let j_q = (j >> q) & 1;
            out.set(i, j, m.get(i_q, j_q));
        }
    }
    out
}

/// Build the full 2ⁿ×2ⁿ unitary for a single `Gate` acting on an
/// n-qubit register.
///
/// - **H(q)**: block-diagonal expansion of the 2×2 Hadamard.
/// - **CNOT(c,t)**: permutation matrix. For each basis state |i⟩,
///   if bit c of i is 1 we write `1` at `[i^bit_t, i]` (target flip),
///   otherwise at `[i, i]`.
/// - **CZ(a,b)**: diagonal matrix with -1 on basis states where both
///   bit a and bit b are 1, +1 everywhere else.
pub fn gate_matrix(g: &Gate, n: usize) -> ComplexMatrix {
    let size = 1usize << n;
    match g {
        Gate::H(q) => expand_single(&h_2x2(), *q, n),
        Gate::CNOT(c, t) => {
            assert!(*c < n && *t < n, "CNOT({},{}) qubit out of range (n={})", c, t, n);
            assert_ne!(c, t, "CNOT control and target must differ");
            let mut m = ComplexMatrix::zeros(size, size);
            let cb = 1usize << *c;
            let tb = 1usize << *t;
            for i in 0..size {
                let j = if (i & cb) != 0 { i ^ tb } else { i };
                m.set(j, i, Complex::ONE);
            }
            m
        }
        Gate::CZ(a, b) => {
            assert!(*a < n && *b < n, "CZ({},{}) qubit out of range (n={})", a, b, n);
            let mut m = ComplexMatrix::zeros(size, size);
            let ab = 1usize << *a;
            let bb = 1usize << *b;
            let neg_one = Complex::new(-1.0, 0.0);
            for i in 0..size {
                let phase = if (i & ab) != 0 && (i & bb) != 0 {
                    neg_one
                } else {
                    Complex::ONE
                };
                m.set(i, i, phase);
            }
            m
        }
    }
}

// ======================================================================
// Circuit composition and equivalence
// ======================================================================

/// Compose gate matrices in circuit order: for gates `[G₁, G₂, …, G_L]`
/// the returned unitary is `U = U_L · … · U₂ · U₁` (matrices compose
/// right-to-left because they act on column vectors).
pub fn circuit_unitary(c: &Circuit) -> ComplexMatrix {
    let n = c.num_qubits;
    let mut u = ComplexMatrix::identity(1usize << n);
    for gate in c.gates() {
        let m = gate_matrix(gate, n);
        u = m.multiply(&u);
    }
    u
}

/// True iff two unitaries are equal up to a global phase: `U_a = e^{iθ} U_b`
/// within ε. Equivalently, `M = U_a · U_b†` is a scalar multiple of I.
///
/// Algorithm: form `M`, read the candidate phase `φ = M[0,0]`, and
/// verify every entry matches (`φ` on the diagonal, `0` off-diagonal).
/// The check rejects the comparison early if `|φ|` is not ≈1 (which
/// would mean `U_a` and `U_b` differ by more than a phase).
pub fn equal_up_to_phase(a: &ComplexMatrix, b: &ComplexMatrix, eps: f64) -> bool {
    if a.rows != b.rows || a.cols != b.cols || a.rows != a.cols {
        return false;
    }
    let m = a.multiply(&b.conjugate_transpose());
    let phi = m.get(0, 0);
    // Phase must be a unit-modulus complex number. If |φ| isn't ≈1, a
    // and b are not related by a phase.
    if (phi.abs() - 1.0).abs() > eps {
        return false;
    }
    let n = m.rows;
    for i in 0..n {
        for j in 0..n {
            let expected = if i == j { phi } else { Complex::ZERO };
            if (m.get(i, j) - expected).abs() > eps {
                return false;
            }
        }
    }
    true
}

/// Whole-circuit equivalence up to global phase. Two circuits compile
/// into unitaries `U_a` and `U_b`; they are equivalent iff
/// `U_a = e^{iθ} U_b` within a small numerical tolerance.
///
/// Cost: O(L · 4ⁿ) for each circuit's composition plus O(8ⁿ) for the
/// final `U_a · U_b†` multiply. Callers should gate on `num_qubits`
/// (n ≤ 8 keeps `debug_assert!` invocations sub-second).
///
/// Returns `false` on qubit-count mismatch (caller-side error, but
/// safer than a panic inside a sanity check).
pub fn verify_circuit_equivalence(a: &Circuit, b: &Circuit) -> bool {
    if a.num_qubits != b.num_qubits {
        return false;
    }
    let u_a = circuit_unitary(a);
    let u_b = circuit_unitary(b);
    equal_up_to_phase(&u_a, &u_b, 1e-9)
}

// ======================================================================
// Tests
// ======================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::{Circuit, Gate};

    const EPS: f64 = 1e-9;

    // ---------- Complex arithmetic ----------

    #[test]
    fn complex_arithmetic_identities() {
        let z = Complex::new(3.0, 4.0);
        assert_eq!(z.conj(), Complex::new(3.0, -4.0));
        assert!((z.abs() - 5.0).abs() < EPS);
        assert!((z * z.conj() - Complex::new(25.0, 0.0)).abs() < EPS);
        let i = Complex::i();
        assert_eq!(i * i, Complex::new(-1.0, 0.0));
    }

    // ---------- Matrix primitives ----------

    #[test]
    fn identity_matrix_is_unitary() {
        for n in 1..=4 {
            assert!(ComplexMatrix::identity(1 << n).is_unitary_within(EPS));
        }
    }

    #[test]
    fn hadamard_matrix_is_unitary() {
        let h = h_2x2();
        assert!(h.is_unitary_within(EPS), "2x2 H is unitary");
        assert!(
            expand_single(&h, 0, 3).is_unitary_within(EPS),
            "H on qubit 0 of 3-qubit register is unitary"
        );
        assert!(
            expand_single(&h, 2, 3).is_unitary_within(EPS),
            "H on qubit 2 of 3-qubit register is unitary"
        );
    }

    #[test]
    fn cnot_matrix_is_unitary() {
        let u = gate_matrix(&Gate::CNOT(0, 1), 3);
        assert!(u.is_unitary_within(EPS));
    }

    #[test]
    fn cz_matrix_is_unitary() {
        let u = gate_matrix(&Gate::CZ(0, 1), 3);
        assert!(u.is_unitary_within(EPS));
    }

    // ---------- Circuit-level equivalence ----------

    #[test]
    fn empty_circuits_equivalent() {
        let a = Circuit::new(3);
        let b = Circuit::new(3);
        assert!(verify_circuit_equivalence(&a, &b));
    }

    #[test]
    fn two_hadamards_cancel() {
        let mut c = Circuit::new(1);
        c.add_gate(Gate::H(0));
        c.add_gate(Gate::H(0));
        let empty = Circuit::new(1);
        assert!(verify_circuit_equivalence(&c, &empty));
    }

    #[test]
    fn two_cnots_cancel() {
        let mut c = Circuit::new(2);
        c.add_gate(Gate::CNOT(0, 1));
        c.add_gate(Gate::CNOT(0, 1));
        let empty = Circuit::new(2);
        assert!(verify_circuit_equivalence(&c, &empty));
    }

    #[test]
    fn two_cz_cancel() {
        let mut c = Circuit::new(2);
        c.add_gate(Gate::CZ(0, 1));
        c.add_gate(Gate::CZ(0, 1));
        let empty = Circuit::new(2);
        assert!(verify_circuit_equivalence(&c, &empty));
    }

    #[test]
    fn cnot_mirror_three_to_two_r6() {
        // CX(0,1) · CX(1,2) · CX(0,1) ≡ CX(1,2) · CX(0,2) (R6 mirror).
        let mut a = Circuit::new(3);
        a.add_gate(Gate::CNOT(0, 1));
        a.add_gate(Gate::CNOT(1, 2));
        a.add_gate(Gate::CNOT(0, 1));
        let mut b = Circuit::new(3);
        b.add_gate(Gate::CNOT(1, 2));
        b.add_gate(Gate::CNOT(0, 2));
        assert!(verify_circuit_equivalence(&a, &b));
    }

    #[test]
    fn hadamard_sandwich_converts_cnot_to_cz() {
        // H(t) · CX(c,t) · H(t) = CZ(c,t). This is the canonical
        // cross-H-barrier identity that a GF(2) oracle cannot verify.
        let mut a = Circuit::new(2);
        a.add_gate(Gate::H(1));
        a.add_gate(Gate::CNOT(0, 1));
        a.add_gate(Gate::H(1));
        let mut b = Circuit::new(2);
        b.add_gate(Gate::CZ(0, 1));
        assert!(
            verify_circuit_equivalence(&a, &b),
            "H·CX·H should equal CZ (cross-H-barrier identity)"
        );
    }

    #[test]
    fn rejects_nonequivalent_circuits() {
        // CX(0,1) and CX(1,0) are distinct unitaries.
        let mut a = Circuit::new(2);
        a.add_gate(Gate::CNOT(0, 1));
        let mut b = Circuit::new(2);
        b.add_gate(Gate::CNOT(1, 0));
        assert!(!verify_circuit_equivalence(&a, &b));
    }

    #[test]
    fn rejects_qubit_count_mismatch() {
        let a = Circuit::new(2);
        let b = Circuit::new(3);
        assert!(!verify_circuit_equivalence(&a, &b));
    }

    #[test]
    fn phase_invariance_accepted() {
        // A · A† = I has global phase 1, trivially equal up to phase.
        // Now verify that multiplying one side by -1 (global phase π)
        // is still considered equivalent by `equal_up_to_phase`.
        let id = ComplexMatrix::identity(4);
        let mut minus_id = id.clone();
        for i in 0..4 {
            minus_id.set(i, i, Complex::new(-1.0, 0.0));
        }
        assert!(
            equal_up_to_phase(&id, &minus_id, EPS),
            "I and -I differ by a global phase of π"
        );
    }
}
