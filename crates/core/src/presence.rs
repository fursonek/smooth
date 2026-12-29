//! On which screen somebody is: where a window has come to the front, or where the pointer has gone since.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presence {
    /// The window in front and its screen.
    front: Option<(isize, isize)>,
    pointer: Option<isize>,
    on: Option<isize>,
}
impl Presence {
    pub fn on(&self) -> Option<isize> {
        self.on
    }
    /// Whether the pointer is not where it was seen last.
    pub fn strayed(&self, pointer: isize) -> bool {
        self.pointer != Some(pointer)
    }
    /// Take in how it is now. Whether that is another screen than before.
    pub fn look(&mut self, front: Option<(isize, isize)>, pointer: isize) -> bool {
        let before = self.on;
        let came = front.filter(|_| self.front != front).map(|f| f.1);
        let went = (self.pointer != Some(pointer)).then_some(pointer);
        self.on = came.or(went).or(before);
        (self.front, self.pointer) = (front, Some(pointer));
        self.on != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whichever_moved_last_says_where_somebody_is() {
        let mut a = Presence::default();
        assert_eq!(a.on(), None);
        assert!(a.look(Some((10, 1)), 2) && a.on() == Some(1), "a window tells more than a pointer lying about");
        assert!(!a.look(Some((10, 1)), 2), "nothing has happened");
        assert!(!a.look(Some((10, 1)), 1), "the pointer comes to where the window is");
        assert!(a.strayed(2) && !a.strayed(1));
        assert!(a.look(Some((10, 1)), 2) && a.on() == Some(2), "it goes to the other screen, without a click");
        assert!(a.look(Some((11, 1)), 2) && a.on() == Some(1), "another window by the keyboard, though on the same screen as the last one");
        assert!(a.look(Some((11, 2)), 2) && a.on() == Some(2), "the window is moved to the other screen");
        assert!(!a.look(None, 2) && a.on() == Some(2), "the desktop is no other screen");
        assert!(a.look(None, 1) && a.on() == Some(1));
    }
}
