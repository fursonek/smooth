//! Calls that come in. Programs like Telegram have no notification for them, only a window with two buttons, which they also
//! describe to screen readers. So we can read what is on the buttons and press them the same way.
use crate::util::hwnd;
use crate::Post;
use smooth_core::calls::{answers, declines};
use std::time::Duration;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

/// The window of a chat has thousands of elements, that of a call a few dozen. Walking stops here, so as not to keep the program busy.
const MOST: usize = 120;

/// The buttons to answer and to decline, if both are there.
fn buttons(h: isize) -> Result<Option<(IUIAutomationElement, IUIAutomationElement)>> {
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let walker = ui.ControlViewWalker()?;
        let (mut yes, mut no) = (None, None);
        let mut next = vec![ui.ElementFromHandle(hwnd(h))?];
        let mut seen = 0;
        while let Some(e) = next.pop() {
            seen += 1;
            if seen > MOST {
                return Ok(None);
            }
            if e.CurrentControlType().is_ok_and(|t| t == UIA_ButtonControlTypeId) && !e.CurrentIsOffscreen().is_ok_and(|o| o.as_bool()) {
                let name = e.CurrentName().map(|n| n.to_string()).unwrap_or_default();
                if answers(&name) {
                    yes = Some(e.clone());
                } else if declines(&name) {
                    no = Some(e.clone());
                }
            }
            let mut child = walker.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                next.push(c);
                if next.len() + seen > MOST {
                    return Ok(None);
                }
            }
        }
        Ok(yes.zip(no))
    }
}

/// Looks at a window that has just come up, and says when it rings and when that is over. Ends by itself.
pub fn watch(h: isize, post: Post<(isize, bool)>) {
    crate::util::thread("ring", move || {
        let mut rang = false;
        // The buttons may come a moment after the window.
        let mut tries = 4;
        while tries > 0 && crate::wins::exists(h) {
            let rings = buttons(h).ok().flatten().is_some();
            if rings != rang {
                post((h, rings));
            }
            if rang && !rings {
                return;
            }
            rang = rings;
            if !rings {
                tries -= 1;
            }
            std::thread::sleep(Duration::from_millis(if rings { 700 } else { 350 }));
        }
        if rang {
            post((h, false));
        }
    });
}
/// Presses one of the two.
pub fn press(h: isize, answer: bool) {
    crate::util::thread("answer", move || {
        let Ok(Some((yes, no))) = buttons(h) else { return };
        let b = if answer { yes } else { no };
        let _ = unsafe { b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()) };
    });
}
