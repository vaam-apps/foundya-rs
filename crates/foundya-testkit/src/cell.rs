//! A log the stubs record into from code with no `await` (a plain getter) and from async handlers, with no lock of
//! `std`'s (ADR 0003): a `tokio::sync::watch` channel with no receiver, changed in place and read by copy.

use tokio::sync::watch;

/// A `Vec` behind a `tokio::sync::watch` channel.
pub struct Log<T>(watch::Sender<Vec<T>>);

impl<T> Log<T> {
    pub fn new() -> Self {
        Self(watch::Sender::new(Vec::new()))
    }

    /// Appends `item`.
    pub fn push(&self, item: T) {
        self.0.send_modify(|items| items.push(item));
    }
}

impl<T: Clone> Log<T> {
    /// A copy of everything recorded, oldest first.
    pub fn all(&self) -> Vec<T> {
        self.0.borrow().clone()
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::Log;

    #[test]
    fn records_in_order_and_hands_out_copies() {
        let log = Log::new();
        log.push(1);
        log.push(2);
        let mut copy = log.all();
        copy.push(3);
        assert_eq!(log.all(), vec![1, 2]);
    }
}
