//! Benchmarking utilities for comparing reduction heuristics
//!
//! Provides tools to measure and compare the performance of different
//! matrix reduction algorithms.

use super::{GF2Matrix, RowOp};

/// Statistics about a reduction attempt
#[derive(Debug, Clone)]
pub struct ReductionStats {
    /// Number of row operations performed
    pub step_count: usize,
    /// Whether the matrix was fully reduced to identity
    pub converged: bool,
    /// Final number of ones remaining
    pub final_ones: usize,
}

/// Benchmark a reduction function
///
/// # Arguments
/// * `matrix` - The matrix to reduce
/// * `reduction_fn` - The reduction function to test
///
/// # Returns
/// Statistics about the reduction attempt
pub fn benchmark_reduction<F>(matrix: GF2Matrix, reduction_fn: F) -> ReductionStats
where
    F: Fn(GF2Matrix) -> Vec<RowOp>,
{
    let ops = reduction_fn(matrix.clone());
    let mut test_matrix = matrix;
    
    for op in &ops {
        op.apply(&mut test_matrix);
    }
    
    ReductionStats {
        step_count: ops.len(),
        converged: test_matrix.is_identity(),
        final_ones: test_matrix.count_ones(),
    }
}

/// Compare multiple reduction strategies on the same matrix
///
/// # Arguments
/// * `matrix` - The matrix to test on
/// * `strategies` - Named reduction functions to compare
///
/// # Returns
/// Vector of (name, stats) pairs for each strategy
pub fn compare_strategies(
    matrix: &GF2Matrix,
    strategies: Vec<(&str, Box<dyn Fn(GF2Matrix) -> Vec<RowOp>>)>,
) -> Vec<(String, ReductionStats)> {
    strategies
        .into_iter()
        .map(|(name, strategy)| {
            let stats = benchmark_reduction(matrix.clone(), strategy);
            (name.to_string(), stats)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::{greedy_reduction, gaussian_elimination};

    #[test]
    fn test_benchmark_basic() {
        let mut matrix = GF2Matrix::identity(3);
        matrix.row_add(1, 0);
        matrix.row_add(2, 1);
        
        let stats = benchmark_reduction(matrix, greedy_reduction);
        
        assert!(stats.converged);
        assert_eq!(stats.final_ones, 3); // Identity has n ones on diagonal
    }

    #[test]
    fn test_compare_strategies() {
        let mut matrix = GF2Matrix::identity(4);
        matrix.row_add(1, 0);
        matrix.row_add(2, 1);
        matrix.row_add(3, 2);
        
        let strategies: Vec<(&str, Box<dyn Fn(GF2Matrix) -> Vec<RowOp>>)> = vec![
            ("greedy", Box::new(greedy_reduction)),
            ("gaussian", Box::new(gaussian_elimination)),
        ];
        
        let results = compare_strategies(&matrix, strategies);
        
        println!("\nStrategy Comparison:");
        for (name, stats) in &results {
            println!("  {}: {} steps, converged={}, final_ones={}", 
                name, stats.step_count, stats.converged, stats.final_ones);
        }
        
        // Both should converge
        assert!(results.iter().all(|(_, stats)| stats.converged));
    }
}
