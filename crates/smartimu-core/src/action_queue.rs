//! Fixed-capacity action queue for no_std state machines.

/// Small fixed-capacity action queue.
#[derive(Debug, Clone)]
pub struct ActionQueue<T: Copy + Default, const N: usize> {
    items: [T; N],
    len: usize,
}

impl<T: Copy + Default, const N: usize> ActionQueue<T, N> {
    /// Create empty queue.
    pub fn new() -> Self {
        Self {
            items: [T::default(); N],
            len: 0,
        }
    }

    /// Push an item. Returns `false` if the queue is full.
    pub fn push(&mut self, item: T) -> bool {
        if self.len >= N {
            return false;
        }

        self.items[self.len] = item;
        self.len += 1;
        true
    }

    /// Extend with items from another queue.
    pub fn extend_from<const M: usize>(&mut self, other: &ActionQueue<T, M>) {
        for item in other.iter().copied() {
            let _ = self.push(item);
        }
    }

    /// Iterate over valid items.
    pub fn iter(&self) -> core::slice::Iter<'_, T> {
        self.items[..self.len].iter()
    }

    /// Number of stored items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<T: Copy + Default, const N: usize> Default for ActionQueue<T, N> {
    fn default() -> Self {
        Self::new()
    }
}
