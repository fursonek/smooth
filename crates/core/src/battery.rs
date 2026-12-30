//! When to say that headphones are running out.
use std::collections::HashMap;

/// Said once at each of these, in percent. Many headphones know only tens.
const LOW: [u8; 2] = [20, 10];
/// From here on it has been charged, and will be said again.
const FULL_AGAIN: u8 = 30;

#[derive(Debug, Default)]
pub struct Watch {
    /// The lowest mark that was said, by device.
    said: HashMap<String, u8>,
}
impl Watch {
    /// Is this worth saying now?
    pub fn low(&mut self, id: &str, percent: u8) -> bool {
        if percent >= FULL_AGAIN {
            self.said.remove(id);
        }
        let Some(mark) = LOW.into_iter().filter(|m| percent <= *m).min() else { return false };
        if self.said.get(id).is_some_and(|s| *s <= mark) {
            return false;
        }
        self.said.insert(id.into(), mark);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_at_each_mark() {
        let mut w = Watch::default();
        let said: Vec<u8> = [80, 30, 21, 20, 19, 20, 12, 10, 9, 5, 15, 25, 20, 40, 18].into_iter().filter(|p| w.low("a", *p)).collect();
        assert_eq!(said, [20, 10, 18]);
        assert!(w.low("b", 8) && !w.low("b", 7));
    }
}
