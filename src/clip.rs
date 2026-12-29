use std::cell::RefCell;

thread_local!(static CLIP: RefCell<Option<arboard::Clipboard>> = RefCell::new(None));

/// Clipboard text, for the Paste entries in the right-click menus.
pub fn get() -> Option<String> {
    CLIP.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() { *c = arboard::Clipboard::new().ok(); }
        c.as_mut()?.get_text().ok()
    })
}
