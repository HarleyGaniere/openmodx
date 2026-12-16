//! Keyboard focus for the editor's window on X11 (OpenMODX patch).
//!
//! baseview never asks the X server for keyboard focus, so in hosts like
//! REAPER the keys typed into a text field go to the host's window. While
//! egui wants the keyboard (a text field is being edited), the editor's
//! window takes the focus; when it stops, the focus goes back to the
//! host's top-level window, so the host's own shortcuts work again.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, InputFocus};
use x11rb::rust_connection::RustConnection;
use x11rb::CURRENT_TIME;

/// The editor's window, once it's open (0 until then), and the host's.
pub(crate) struct Focus {
    pub(crate) window: Arc<AtomicU32>,
    parent: u32,
    conn: Option<RustConnection>,
    /// Whether the editor's window has asked for the focus.
    held: bool,
}

impl Focus {
    pub(crate) fn new(parent: u32) -> Self {
        Focus {
            window: Arc::new(AtomicU32::new(0)),
            parent,
            conn: None,
            held: false,
        }
    }

    /// Called every frame with whether egui wants the keyboard.
    pub(crate) fn update(&mut self, wants_keyboard: bool) {
        if wants_keyboard == self.held {
            return;
        }
        let window = self.window.load(Ordering::Acquire);
        if window == 0 {
            return;
        }
        if self.conn.is_none() {
            self.conn = RustConnection::connect(None).ok().map(|(c, _)| c);
        }
        let Some(conn) = &self.conn else { return };
        let target = if wants_keyboard {
            window
        } else {
            top_level(conn, self.parent).unwrap_or(self.parent)
        };
        if target == 0 {
            return;
        }
        let _ = conn.set_input_focus(InputFocus::PARENT, target, CURRENT_TIME);
        let _ = conn.flush();
        self.held = wants_keyboard;
    }
}

/// The top-level window `window` is in: the ancestor just below the root.
fn top_level(conn: &RustConnection, mut window: u32) -> Option<u32> {
    for _ in 0..32 {
        let tree = conn.query_tree(window).ok()?.reply().ok()?;
        if tree.parent == tree.root || tree.parent == 0 {
            return Some(window);
        }
        window = tree.parent;
    }
    None
}
