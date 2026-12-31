use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Open,
    Toggle,
}

impl Request {
    pub fn should_hide(self, visible: bool, focused: bool) -> bool {
        self == Self::Toggle && visible && focused
    }
}

// A queued close-on-blur belongs only to the focus loss that scheduled it.
// A subsequent open, focus change or toggle supersedes it.
#[derive(Default)]
pub struct FocusChanges(AtomicU64);

impl FocusChanges {
    pub fn advance(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }

    pub fn is_current(&self, change: u64) -> bool {
        self.0.load(Ordering::Relaxed) == change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shortcut_can_dismiss_an_active_launcher() {
        for visible in [false, true] {
            for focused in [false, true] {
                assert!(!Request::Open.should_hide(visible, focused));
                assert_eq!(
                    Request::Toggle.should_hide(visible, focused),
                    visible && focused
                );
            }
        }
    }

    #[test]
    fn reopening_before_focus_arrives_cancels_the_old_hide() {
        let changes = FocusChanges::default();
        let blur = changes.advance();
        changes.advance(); // explicit open, before the window manager responds
        assert!(!changes.is_current(blur));
    }

    #[test]
    fn two_focus_losses_have_independent_debounce_periods() {
        let changes = FocusChanges::default();
        let first = changes.advance();
        changes.advance(); // refocused
        let second = changes.advance();
        assert!(!changes.is_current(first));
        assert!(changes.is_current(second));
    }
}
