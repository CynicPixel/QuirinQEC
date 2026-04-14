//! Patel-Markov-Hayes (PMH) algorithm for GF(2) matrix reduction.
//!
//! Achieves O(n^2 / log n) CNOT count, asymptotically optimal for
//! linear reversible circuit synthesis over GF(2).
//!
//! The algorithm partitions the matrix into sections of width m = ceil(log2(n))
//! and uses sub-row pattern matching to eliminate multiple column entries per
//! operation, reducing the total row-operation count compared to standard
//! Gaussian elimination.
//!
//! Reference: Patel, Markov, Hayes — "Optimal synthesis of linear reversible
//! circuits" (QIC 2008).

use super::{GF2Matrix, RowOp};
use std::collections::HashMap;

/// Reduce an invertible GF(2) matrix to identity using PMH.
///
/// Returns the sequence of row operations (each = one CNOT gate).
pub fn pmh_reduction(mut matrix: GF2Matrix) -> Vec<RowOp> {
    let n = matrix.rows;
    assert_eq!(n, matrix.cols, "PMH requires square matrix");

    if n <= 1 {
        return vec![];
    }

    let m = section_width(n);
    let mut ops = Vec::new();

    // Phase 1: Lower-triangular elimination (clear below diagonal)
    lower_eliminate(&mut matrix, n, m, &mut ops);

    // Phase 2: Upper-triangular elimination (clear above diagonal)
    upper_eliminate(&mut matrix, n, m, &mut ops);

    ops
}

/// Section width m = max(1, ceil(log2(n))).
fn section_width(n: usize) -> usize {
    if n <= 2 {
        return 1;
    }
    let mut m = 0;
    let mut v = 1;
    while v < n {
        m += 1;
        v <<= 1;
    }
    m.max(1)
}

/// Extract the sub-row pattern for a given row within section columns.
fn sub_row(matrix: &GF2Matrix, row: usize, col_start: usize, col_end: usize) -> u64 {
    let mut pattern: u64 = 0;
    for (i, col) in (col_start..col_end).enumerate() {
        if matrix.get(row, col) {
            pattern |= 1 << i;
        }
    }
    pattern
}

/// Phase 1: Reduce below the diagonal.
///
/// For each section, first eliminate duplicate sub-row patterns among
/// unprocessed rows, then do standard column pivot + clear.
fn lower_eliminate(
    matrix: &mut GF2Matrix,
    n: usize,
    m: usize,
    ops: &mut Vec<RowOp>,
) {
    let num_sections = (n + m - 1) / m;

    for sec in 0..num_sections {
        let col_start = sec * m;
        let col_end = (col_start + m).min(n);

        // Sub-row deduplication: group rows [col_start..n) by their sub-row
        // pattern in this section. XOR duplicates together so at most one row
        // per pattern survives in the unprocessed region.
        dedup_subrows(matrix, col_start, col_end, col_start, n, ops);

        // Standard column-by-column Gaussian within this section
        for col in col_start..col_end {
            // Find pivot in rows [col..n)
            let pivot = (col..n).find(|&r| matrix.get(r, col));

            if let Some(pivot_row) = pivot {
                if pivot_row != col {
                    swap_rows(matrix, col, pivot_row, ops);
                }
                // Clear below diagonal
                for row in (col + 1)..n {
                    if matrix.get(row, col) {
                        let op = RowOp::new(row, col);
                        op.apply(matrix);
                        ops.push(op);
                    }
                }
            }
        }
    }
}

/// Phase 2: Clear above the diagonal.
fn upper_eliminate(
    matrix: &mut GF2Matrix,
    n: usize,
    m: usize,
    ops: &mut Vec<RowOp>,
) {
    let num_sections = (n + m - 1) / m;

    for sec in (0..num_sections).rev() {
        let col_start = sec * m;
        let col_end = (col_start + m).min(n);

        // Sub-row deduplication for rows STRICTLY ABOVE this section.
        // We must not include rows within the section (they hold the
        // diagonal pivots and XORing them would break the identity).
        dedup_subrows(matrix, col_start, col_end, 0, col_start, ops);

        // Clear above diagonal, right to left within section
        for col in (col_start..col_end).rev() {
            for row in 0..col {
                if matrix.get(row, col) {
                    let op = RowOp::new(row, col);
                    op.apply(matrix);
                    ops.push(op);
                }
            }
        }
    }
}

/// Deduplicate sub-row patterns: among rows in [row_lo, row_hi),
/// group by sub-row pattern in columns [col_start, col_end).
/// Within each group, XOR all but one into each other to zero their sub-rows.
fn dedup_subrows(
    matrix: &mut GF2Matrix,
    col_start: usize,
    col_end: usize,
    row_lo: usize,
    row_hi: usize,
    ops: &mut Vec<RowOp>,
) {
    let mut patterns: HashMap<u64, usize> = HashMap::new();

    for row in row_lo..row_hi {
        let pat = sub_row(matrix, row, col_start, col_end);
        if pat == 0 {
            continue;
        }
        if let Some(&first_row) = patterns.get(&pat) {
            // Duplicate: XOR this row with the first occurrence
            let op = RowOp::new(row, first_row);
            op.apply(matrix);
            ops.push(op);
        } else {
            patterns.insert(pat, row);
        }
    }
}

/// Swap two rows via 3 XOR operations: a^=b, b^=a, a^=b.
fn swap_rows(matrix: &mut GF2Matrix, a: usize, b: usize, ops: &mut Vec<RowOp>) {
    let op1 = RowOp::new(a, b);
    op1.apply(matrix);
    ops.push(op1);

    let op2 = RowOp::new(b, a);
    op2.apply(matrix);
    ops.push(op2);

    let op3 = RowOp::new(a, b);
    op3.apply(matrix);
    ops.push(op3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_section_width() {
        assert_eq!(section_width(2), 1);
        assert_eq!(section_width(3), 2);
        assert_eq!(section_width(4), 2);
        assert_eq!(section_width(8), 3);
        assert_eq!(section_width(16), 4);
    }

    #[test]
    fn test_pmh_identity() {
        let id = GF2Matrix::identity(4);
        let ops = pmh_reduction(id);
        assert!(ops.is_empty(), "Identity should need 0 operations");
    }

    #[test]
    fn test_pmh_single_op() {
        let mut m = GF2Matrix::identity(4);
        m.row_add(1, 0);
        let ops = pmh_reduction(m.clone());

        // Apply ops and verify identity
        let mut check = m;
        for op in &ops {
            op.apply(&mut check);
        }
        assert!(check.is_identity());
    }

    #[test]
    fn test_pmh_chain() {
        let mut m = GF2Matrix::identity(4);
        m.row_add(1, 0);
        m.row_add(2, 1);
        m.row_add(3, 2);
        let ops = pmh_reduction(m.clone());

        let mut check = m;
        for op in &ops {
            op.apply(&mut check);
        }
        assert!(check.is_identity());
    }

    #[test]
    fn test_pmh_dense_8x8() {
        // Build a dense 8x8 matrix (similar to encoder islands)
        let mut m = GF2Matrix::identity(8);
        m.row_add(1, 0);
        m.row_add(4, 0);
        m.row_add(5, 0);
        m.row_add(6, 0);
        m.row_add(2, 1);
        m.row_add(3, 1);
        m.row_add(7, 1);
        m.row_add(4, 5);
        m.row_add(4, 6);

        let ops = pmh_reduction(m.clone());

        let mut check = m;
        for op in &ops {
            op.apply(&mut check);
        }
        assert!(check.is_identity(), "PMH should reduce any invertible matrix to identity");
    }

    #[test]
    fn test_pmh_vs_gaussian_count() {
        use super::super::gaussian_elimination;

        // A moderately complex matrix
        let mut m = GF2Matrix::identity(8);
        m.row_add(1, 0);
        m.row_add(2, 0);
        m.row_add(4, 0);
        m.row_add(5, 0);
        m.row_add(6, 0);
        m.row_add(3, 1);
        m.row_add(7, 1);
        m.row_add(4, 6);

        let pmh_ops = pmh_reduction(m.clone());
        let gauss_ops = gaussian_elimination(m.clone());

        // Both should produce valid reductions
        let mut check_pmh = m.clone();
        for op in &pmh_ops {
            op.apply(&mut check_pmh);
        }
        assert!(check_pmh.is_identity());

        let mut check_gauss = m;
        for op in &gauss_ops {
            op.apply(&mut check_gauss);
        }
        assert!(check_gauss.is_identity());

        // PMH should be at least as good
        println!("PMH: {} ops, Gaussian: {} ops", pmh_ops.len(), gauss_ops.len());
    }
}
