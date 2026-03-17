//! Greedy reduction heuristic for GF(2) matrices
//!
//! Implements a greedy heuristic that prioritizes row operations reducing the matrix
//! by ≥2 ones (strong moves), but accepts ≥1 reductions (weak moves) when no strong
//! moves are available. Only stops when no reduction is possible.

use super::{GF2Matrix, RowOp};

/// Greedy heuristic for reducing a matrix to identity
/// Returns the sequence of row operations
pub fn greedy_reduction(mut matrix: GF2Matrix) -> Vec<RowOp> {
    let mut operations = Vec::new();
    
    // Keep reducing until we reach identity or get stuck
    while !matrix.is_identity() {
        // Find the row operation that reduces the most 1s
        let best_op = find_best_row_op(&matrix);
        
        if let Some(op) = best_op {
            op.apply(&mut matrix);
            operations.push(op);
        } else {
            // No more reductions possible with this heuristic
            break;
        }
    }
    
    operations
}

/// Find the row operation that reduces the most 1s in the matrix
/// Prioritizes reductions of ≥2 ones, but accepts any reduction if no better option exists
fn find_best_row_op(matrix: &GF2Matrix) -> Option<RowOp> {
    let current_ones = matrix.count_ones();
    let mut best_op_strong = None;  // For ≥2 reductions
    let mut best_reduction_strong = 0;
    let mut best_op_weak = None;    // For ≥1 reductions
    let mut best_reduction_weak = 0;
    
    // Try all possible row operations
    for dst in 0..matrix.rows {
        for src in 0..matrix.rows {
            if dst == src {
                continue;
            }
            
            // Simulate the operation
            let mut test_matrix = matrix.clone();
            test_matrix.row_add(dst, src);
            
            let new_ones = test_matrix.count_ones();
            let reduction = current_ones.saturating_sub(new_ones);
            
            if reduction >= 2 {
                // Strong reduction (preferred)
                if reduction > best_reduction_strong {
                    best_reduction_strong = reduction;
                    best_op_strong = Some(RowOp::new(dst, src));
                }
            } else if reduction >= 1 {
                // Weak reduction (fallback)
                if reduction > best_reduction_weak {
                    best_reduction_weak = reduction;
                    best_op_weak = Some(RowOp::new(dst, src));
                }
            }
        }
    }
    
    // Prefer strong reductions, fall back to weak if none available
    best_op_strong.or(best_op_weak)
}
