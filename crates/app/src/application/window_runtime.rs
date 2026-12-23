//! Pure floating-window state owner: z-order, focus, bounds, cascade,
//! render subject, title, and display mode. No GPUI types or document data.

use crate::application::contracts::{
    FloatingBounds, RenderMode, RenderSubjectId, WindowId, WindowKind, WindowView,
};
use crate::application::private_hsms::{WindowPhase, WindowSessionEvt, WindowSessionHsm};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct WindowEntry {
    pub id: WindowId,
    pub title: String,
    pub bounds: FloatingBounds,
    pub subject: RenderSubjectId,
    pub mode: RenderMode,
    pub kind: WindowKind,
}

pub struct WindowRuntime {
    windows: Vec<WindowEntry>,
    sessions: HashMap<WindowId, WindowSessionHsm>,
    focused: Option<WindowId>,
    next_id: WindowId,
    cascade: usize,
    revision: u64,
}

impl Default for WindowRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowRuntime {
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            sessions: HashMap::new(),
            focused: None,
            next_id: 1,
            cascade: 0,
            revision: 0,
        }
    }

    /// Open a floating render window or retarget the document's single render
    /// window. Retargeting updates title/subject/mode and brings it forward.
    pub fn open_or_retarget(
        &mut self,
        subject: RenderSubjectId,
        title: String,
        size_hint: (f32, f32),
    ) -> WindowId {
        if let Some(id) = self.windows.first().map(|window| window.id) {
            if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
                window.title = title;
                window.subject = subject;
                window.mode = RenderMode::Diagram;
                window.kind = WindowKind::Render;
            }
            if !self.focus_window_inner(id) {
                self.focused = Some(id);
            }
            if let Some(session) = self.sessions.get_mut(&id) {
                if session.phase() == WindowPhase::Source {
                    let _ = session.dispatch(&WindowSessionEvt::TOGGLE_SIG);
                }
            } else {
                self.sessions.insert(id, WindowSessionHsm::new());
            }
            self.revision = self.revision.wrapping_add(1);
            return id;
        }

        self.open_new(subject, WindowKind::Render, title, size_hint)
    }

    /// Open a floating window for `subject` with the requested `kind`, or
    /// bring the existing matching window forward without changing its mode.
    pub fn open_for_subject(
        &mut self,
        subject: RenderSubjectId,
        kind: WindowKind,
        title: String,
        size_hint: (f32, f32),
    ) -> WindowId {
        if let Some(id) = self
            .windows
            .iter()
            .find(|window| window.subject == subject && window.kind == kind)
            .map(|window| window.id)
        {
            let mut title_changed = false;
            if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
                if window.title != title {
                    window.title = title;
                    title_changed = true;
                }
            }
            if !self.focus_window_inner(id) && title_changed {
                self.revision = self.revision.wrapping_add(1);
            }
            return id;
        }

        self.open_new(subject, kind, title, size_hint)
    }

    fn open_new(
        &mut self,
        subject: RenderSubjectId,
        kind: WindowKind,
        title: String,
        size_hint: (f32, f32),
    ) -> WindowId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let step = (self.cascade % 6) as f32;
        self.cascade += 1;
        let bounds = FloatingBounds {
            x: 48.0 + step * 26.0,
            y: 48.0 + step * 22.0,
            width: size_hint.0,
            height: size_hint.1,
        };
        self.windows.push(WindowEntry {
            id,
            title,
            bounds,
            subject,
            mode: RenderMode::Diagram,
            kind,
        });
        self.sessions.insert(id, WindowSessionHsm::new());
        self.focused = Some(id);
        self.revision = self.revision.wrapping_add(1);
        id
    }

    pub fn toggle_mode(&mut self, id: WindowId) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        if window.kind == WindowKind::File {
            return false;
        }
        let session = self
            .sessions
            .entry(id)
            .or_insert_with(WindowSessionHsm::new);
        let _ = session.dispatch(&WindowSessionEvt::TOGGLE_SIG);
        window.mode = match session.phase() {
            WindowPhase::Source => RenderMode::Source,
            _ => RenderMode::Diagram,
        };
        if !self.focus_window_inner(id) {
            self.focused = Some(id);
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn focus(&mut self, id: WindowId) -> bool {
        self.focus_window_inner(id)
    }

    fn focus_window_inner(&mut self, id: WindowId) -> bool {
        let Some(position) = self.windows.iter().position(|window| window.id == id) else {
            return false;
        };
        let already_top = position + 1 == self.windows.len() && self.focused == Some(id);
        if already_top {
            return false;
        }
        let window = self.windows.remove(position);
        self.windows.push(window);
        self.focused = Some(id);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn close(&mut self, id: WindowId) -> bool {
        let Some(position) = self.windows.iter().position(|window| window.id == id) else {
            return false;
        };
        if let Some(session) = self.sessions.get_mut(&id) {
            let effects = session.dispatch(&WindowSessionEvt::CLOSE_SIG);
            debug_assert!(effects.contains(&crate::application::private_hsms::WindowEffect::Close));
            let _ = session.dispatch(&WindowSessionEvt::FINALIZE_SIG);
        }
        self.sessions.remove(&id);
        self.windows.remove(position);
        if self.focused == Some(id) {
            self.focused = self.windows.last().map(|window| window.id);
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn set_bounds(&mut self, id: WindowId, bounds: FloatingBounds) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        if window.bounds == bounds {
            return false;
        }
        window.bounds = bounds;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn set_title(&mut self, id: WindowId, title: String) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        if window.title == title {
            return false;
        }
        window.title = title;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn clear(&mut self) -> bool {
        if self.windows.is_empty() && self.focused.is_none() {
            return false;
        }
        self.windows.clear();
        self.sessions.clear();
        self.focused = None;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn windows(&self) -> &[WindowEntry] {
        &self.windows
    }

    pub fn window_views(&self) -> Vec<WindowView> {
        self.windows
            .iter()
            .map(|window| WindowView {
                id: window.id,
                title: window.title.clone(),
                bounds: window.bounds,
                subject: window.subject,
                mode: window.mode,
                kind: window.kind,
            })
            .collect()
    }

    pub fn window(&self, id: WindowId) -> Option<&WindowEntry> {
        self.windows.iter().find(|window| window.id == id)
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}
