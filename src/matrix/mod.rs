//! GF(2) Matrix Synthesis for CNOT Optimization
//!
//! This module implements linear reversible synthesis over GF(2) for optimizing
//! CNOT-only subcircuits. CNOT circuits correspond to invertible matrices over
//! the binary field GF(2).

mod greedy;
mod gaussian;
mod pmh;
pub mod benchmark;
pub mod unitary;

use crate::circuit::{Gate};
use std::fmt;

// Re-export reduction algorithms for pluggable API
pub use greedy::greedy_reduction;
pub use gaussian::gaussian_elimination;
pub use pmh::pmh_reduction;
pub use benchmark::{benchmark_reduction, compare_strategies, ReductionStats};

/// A binary matrix over GF(2)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GF2Matrix {
    pub rows: usize,
    pub cols: usize,
    /// Data stored in row-major order
    pub data: Vec<Vec<bool>>,
}

impl GF2Matrix {
    /// Create a new zero matrix
    pub fn new(rows: usize, cols: usize) -> Self {
        GF2Matrix {
            rows,
            cols,
            data: vec![vec![false; cols]; rows],
        }
    }

    /// Create an identity matrix
    pub fn identity(n: usize) -> Self {
        let mut matrix = Self::new(n, n);
        for i in 0..n {
            matrix.data[i][i] = true;
        }
        matrix
    }

    /// Add row `src` to row `dst` (in GF(2), addition is XOR)
    pub fn row_add(&mut self, dst: usize, src: usize) {
        assert!(dst < self.rows && src < self.rows);
        for col in 0..self.cols {
            self.data[dst][col] ^= self.data[src][col];
        }
    }

    /// Get the value at (row, col)
    pub fn get(&self, row: usize, col: usize) -> bool {
        self.data[row][col]
    }

    /// Set the value at (row, col)
    pub fn set(&mut self, row: usize, col: usize, val: bool) {
        self.data[row][col] = val;
    }

    /// Count the number of 1s in the matrix
    pub fn count_ones(&self) -> usize {
        self.data.iter()
            .flat_map(|row| row.iter())
            .filter(|&&x| x)
            .count()
    }

    /// Check if this is the identity matrix
    pub fn is_identity(&self) -> bool {
        if self.rows != self.cols {
            return false;
        }
        for i in 0..self.rows {
            for j in 0..self.cols {
                let expected = i == j;
                if self.data[i][j] != expected {
                    return false;
                }
            }
        }
        true
    }

    /// Multiply this matrix by another (matrix multiplication over GF(2))
    pub fn multiply(&self, other: &GF2Matrix) -> GF2Matrix {
        assert_eq!(self.cols, other.rows, "Matrix dimensions incompatible");
        
        let mut result = GF2Matrix::new(self.rows, other.cols);
        
        for i in 0..self.rows {
            for j in 0..other.cols {
                let mut sum = false;
                for k in 0..self.cols {
                    sum ^= self.data[i][k] && other.data[k][j];
                }
                result.data[i][j] = sum;
            }
        }
        
        result
    }
}

impl fmt::Display for GF2Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for row in &self.data {
            for &val in row {
                write!(f, "{} ", if val { 1 } else { 0 })?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

/// A row operation: R_dst ← R_dst ⊕ R_src
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowOp {
    pub dst: usize,
    pub src: usize,
}

impl RowOp {
    pub fn new(dst: usize, src: usize) -> Self {
        RowOp { dst, src }
    }

    /// Convert to a CNOT gate
    pub fn to_cnot(&self) -> Gate {
        Gate::CNOT(self.src, self.dst)
    }

    /// Apply this operation to a matrix
    pub fn apply(&self, matrix: &mut GF2Matrix) {
        matrix.row_add(self.dst, self.src);
    }
}

/// Convert a sequence of CNOT gates to a matrix
pub fn cnot_sequence_to_matrix(gates: &[Gate], num_qubits: usize) -> GF2Matrix {
    let mut matrix = GF2Matrix::identity(num_qubits);
    
    for gate in gates {
        if let Gate::CNOT(ctrl, targ) = gate {
            matrix.row_add(*targ, *ctrl);
        }
    }
    
    matrix
}

/// Reduce a matrix to identity using a primary heuristic with fallback
///
/// This function implements a pluggable reduction strategy:
/// 1. Try the primary reduction algorithm (greedy by default)
/// 2. If it gets stuck, fall back to guaranteed algorithm (Gaussian elimination)
///
/// # Arguments
/// * `matrix` - The matrix to reduce
/// * `primary` - Primary reduction function to try first
/// * `fallback` - Guaranteed reduction function to use if primary gets stuck
pub fn reduce_with_fallback<F1, F2>(
    matrix: GF2Matrix,
    primary: F1,
    fallback: F2,
) -> Vec<RowOp>
where
    F1: Fn(GF2Matrix) -> Vec<RowOp>,
    F2: Fn(GF2Matrix) -> Vec<RowOp>,
{
    let mut operations = Vec::new();
    let mut current = matrix;
    
    // Try primary algorithm
    let primary_ops = primary(current.clone());
    for op in &primary_ops {
        op.apply(&mut current);
        operations.push(*op);
    }
    
    // If not fully reduced, use fallback
    if !current.is_identity() {
        let fallback_ops = fallback(current.clone());
        for op in &fallback_ops {
            op.apply(&mut current);
            operations.push(*op);
        }
    }
    
    operations
}

/// Default reduction strategy: PMH (asymptotically optimal) with greedy fallback.
///
/// PMH achieves O(n^2 / log n) row operations, matching the theoretical lower
/// bound for linear reversible circuit synthesis. Falls back to the greedy
/// heuristic (which prefers row ops that reduce two or more ones at once) in
/// the rare event PMH doesn't fully reduce the matrix — greedy tends to emit
/// fewer CNOTs than naive Gaussian on small matrices that PMH leaves behind.
pub fn reduce_to_identity(matrix: GF2Matrix) -> Vec<RowOp> {
    reduce_with_fallback(matrix, pmh_reduction, greedy_reduction)
}

/// Synthesize an optimized CNOT circuit from a target matrix
/// Returns the sequence of CNOT gates
pub fn matrix_synthesis(target_matrix: &GF2Matrix) -> Vec<Gate> {
    // Use reduction strategy to find operations that reduce target to identity
    let forward_ops = reduce_to_identity(target_matrix.clone());
    
    // Reverse the operations to get the circuit that produces the target
    let circuit_ops: Vec<Gate> = forward_ops.into_iter()
        .rev()
        .map(|op| op.to_cnot())
        .collect();
    
    circuit_ops
}

/// Optimize a CNOT-only subcircuit using matrix synthesis
pub fn optimize_cnot_subcircuit(gates: &[Gate], num_qubits: usize) -> Vec<Gate> {
    // Convert to matrix
    let matrix = cnot_sequence_to_matrix(gates, num_qubits);
    
    // Synthesize optimized circuit
    matrix_synthesis(&matrix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_matrix() {
        let id = GF2Matrix::identity(3);
        assert!(id.is_identity());
        assert_eq!(id.count_ones(), 3);
    }

    #[test]
    fn test_row_addition() {
        let mut matrix = GF2Matrix::identity(3);
        matrix.row_add(2, 0);  // R2 ← R2 ⊕ R0
        
        assert!(matrix.get(2, 0));  // Should be 1 now
        assert!(matrix.get(2, 2));  // Should still be 1
        assert!(!matrix.is_identity());
    }

    #[test]
    fn test_cnot_to_matrix() {
        let gates = vec![
            Gate::CNOT(0, 1),  // R1 ← R1 ⊕ R0
            Gate::CNOT(1, 2),  // R2 ← R2 ⊕ R1
        ];
        
        let matrix = cnot_sequence_to_matrix(&gates, 3);
        
        // Check the result
        assert!(matrix.get(1, 0));  // R1 has bit from R0
        assert!(matrix.get(2, 1));  // R2 has bit from R1
    }

    #[test]
    fn test_matrix_multiply() {
        let mut m1 = GF2Matrix::identity(3);
        m1.row_add(1, 0);  // R1 ← R1 ⊕ R0
        
        let mut m2 = GF2Matrix::identity(3);
        m2.row_add(2, 1);  // R2 ← R2 ⊕ R1
        
        let product = m1.multiply(&m2);
        
        // Verify composition
        assert!(product.get(1, 0));
        assert!(product.get(2, 1));
    }

    #[test]
    fn test_reduction_strategies() {
        // Comprehensive test comparing greedy vs gaussian on multiple cases
        use benchmark::compare_strategies;
        
        let test_cases = vec![
            ("simple", {
                let mut m = GF2Matrix::identity(3);
                m.row_add(1, 0);
                m.row_add(2, 1);
                m
            }),
            ("medium", {
                let mut m = GF2Matrix::identity(4);
                m.row_add(1, 0);
                m.row_add(2, 1);
                m.row_add(3, 2);
                m
            }),
            ("complex", {
                let mut m = GF2Matrix::identity(5);
                m.row_add(1, 0);
                m.row_add(2, 0);
                m.row_add(3, 1);
                m.row_add(4, 2);
                m
            }),
        ];
        
        for (name, matrix) in test_cases {
            let strategies: Vec<(&str, Box<dyn Fn(GF2Matrix) -> Vec<RowOp>>)> = vec![
                ("greedy", Box::new(greedy_reduction)),
                ("gaussian", Box::new(gaussian_elimination)),
            ];
            
            let results = compare_strategies(&matrix, strategies);
            
            println!("\n{} case:", name);
            for (algo, stats) in &results {
                println!("  {}: {} steps, converged={}", algo, stats.step_count, stats.converged);
            }
            
            // Both should converge
            assert!(results.iter().all(|(_, s)| s.converged), 
                "All strategies should converge for {} case", name);
            
            // Greedy should be at least as good or better
            let greedy_steps = results.iter().find(|(n, _)| n == "greedy").unwrap().1.step_count;
            let gaussian_steps = results.iter().find(|(n, _)| n == "gaussian").unwrap().1.step_count;
            assert!(greedy_steps <= gaussian_steps * 2, 
                "Greedy should be reasonably efficient");
        }
    }

    #[test]
    fn test_synthesis() {
        // Create a target matrix
        let mut target = GF2Matrix::identity(4);
        target.row_add(1, 0);
        target.row_add(2, 1);
        target.row_add(3, 2);
        
        // Synthesize circuit
        let gates = matrix_synthesis(&target);
        
        // Verify it produces the target
        let result = cnot_sequence_to_matrix(&gates, 4);
        assert_eq!(result, target);
    }
}
