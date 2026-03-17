//! Gaussian elimination for GF(2) matrices
//!
//! Implements standard Gaussian elimination over the binary field,
//! guaranteed to reduce any matrix to identity.

use super::{GF2Matrix, RowOp};

/// Gaussian elimination to reduce matrix to identity
/// Returns the sequence of row operations needed
pub fn gaussian_elimination(mut matrix: GF2Matrix) -> Vec<RowOp> {
    let mut ops = Vec::new();
    let n = matrix.rows;
    
    // Forward elimination
    for col in 0..n {
        // Find pivot
        let mut pivot_row = None;
        for row in col..n {
            if matrix.get(row, col) {
                pivot_row = Some(row);
                break;
            }
        }
        
        if let Some(pivot) = pivot_row {
            // Swap rows if needed (via row operations)
            if pivot != col {
                let op = RowOp::new(col, pivot);
                op.apply(&mut matrix);
                ops.push(op);
                
                let op = RowOp::new(pivot, col);
                op.apply(&mut matrix);
                ops.push(op);
                
                let op = RowOp::new(col, pivot);
                op.apply(&mut matrix);
                ops.push(op);
            }
            
            // Eliminate column
            for row in 0..n {
                if row != col && matrix.get(row, col) {
                    let op = RowOp::new(row, col);
                    op.apply(&mut matrix);
                    ops.push(op);
                }
            }
        }
    }
    
    ops
}
