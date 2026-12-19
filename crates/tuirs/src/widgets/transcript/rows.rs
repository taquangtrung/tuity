//! [`RowIndex`]: the row count of every block in a Fenwick tree, so the
//! block at a row, the rows above a block, and a block's new count are
//! each found in O(log n), and a frame never walks every block.

// ========================================================================
// Data Structures
// ========================================================================

/// Row counts of a sequence of blocks with fast prefix sums.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct RowIndex {
    /// The Fenwick tree, 1-based: `tree[i]` sums a range ending at `i - 1`.
    tree: Vec<usize>,
    /// Each block's rows.
    values: Vec<usize>,
}

// ========================================================================
// RowIndex Implementations
// ========================================================================

impl RowIndex {
    /// An index of `values`, built in O(n).
    pub(crate) fn from_values(values: Vec<usize>) -> Self {
        let mut tree = vec![0; values.len() + 1];
        for (index, value) in values.iter().enumerate() {
            let node = index + 1;
            tree[node] += value;
            let parent = node + lowest_bit(node);
            if parent < tree.len() {
                tree[parent] += tree[node];
            }
        }
        Self { tree, values }
    }

    /// The number of blocks.
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    /// The rows of block `index`.
    pub(crate) fn get(&self, index: usize) -> usize {
        self.values.get(index).copied().unwrap_or(0)
    }

    /// Adds a block of `rows` at the end.
    pub(crate) fn push(&mut self, rows: usize) {
        let node = self.values.len() + 1;
        let covered_start = node - lowest_bit(node);
        let below = self.prefix(node - 1) - self.prefix(covered_start);
        self.values.push(rows);
        self.tree.push(below + rows);
    }

    /// Sets block `index` to `rows`; an index past the end changes nothing.
    pub(crate) fn set(&mut self, index: usize, rows: usize) {
        let Some(old) = self.values.get(index).copied() else {
            return;
        };
        self.values[index] = rows;
        let mut node = index + 1;
        while node < self.tree.len() {
            self.tree[node] = self.tree[node] - old + rows;
            node += lowest_bit(node);
        }
    }

    /// The rows of the blocks before `index`.
    pub(crate) fn prefix(&self, index: usize) -> usize {
        let mut node = index.min(self.values.len());
        let mut sum = 0;
        while node > 0 {
            sum += self.tree[node];
            node -= lowest_bit(node);
        }
        sum
    }

    /// The rows of every block.
    pub(crate) fn total(&self) -> usize {
        self.prefix(self.values.len())
    }

    /// The block row `row` falls in, and the row within it; `None` past
    /// the last row.
    pub(crate) fn find(&self, row: usize) -> Option<(usize, usize)> {
        if row >= self.total() {
            return None;
        }
        let mut node = 0;
        let mut rest = row;
        let mut step = highest_bit(self.values.len());
        while step > 0 {
            let next = node + step;
            if next < self.tree.len() && self.tree[next] <= rest {
                node = next;
                rest -= self.tree[next];
            }
            step >>= 1;
        }
        Some((node, rest))
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The lowest set bit of `n`.
fn lowest_bit(n: usize) -> usize {
    n & n.wrapping_neg()
}

/// The highest power of two at most `n`, or 0.
fn highest_bit(n: usize) -> usize {
    match n {
        0 => 0,
        n => 1 << (usize::BITS - 1 - n.leading_zeros()),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn naive_find(values: &[usize], row: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for (index, value) in values.iter().enumerate() {
            if row < start + value {
                return Some((index, row - start));
            }
            start += value;
        }
        None
    }

    #[test]
    fn test_prefix_and_find_agree_with_a_linear_scan_after_pushes_and_sets() {
        let mut values: Vec<usize> = (0..37).map(|n| (n * 7) % 5).collect();
        let mut index = RowIndex::from_values(values[..20].to_vec());
        for value in &values[20..] {
            index.push(*value);
        }
        for (position, rows) in [(3, 9), (19, 0), (36, 4), (0, 2)] {
            index.set(position, rows);
            values[position] = rows;
        }
        for position in 0..=values.len() {
            assert_eq!(
                index.prefix(position),
                values[..position].iter().sum::<usize>()
            );
        }
        let total: usize = values.iter().sum();
        assert_eq!(index.total(), total);
        for row in 0..=total {
            assert_eq!(index.find(row), naive_find(&values, row), "row {row}");
        }
    }
}
