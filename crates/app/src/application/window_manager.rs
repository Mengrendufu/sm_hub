use gpui_kit::*;

pub type WindowId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Diagram,
    Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowContent {
    Render { key: String, mode: RenderMode },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FloatingWindow {
    pub id: WindowId,
    pub title: SharedString,
    pub bounds: FloatingBounds,
    pub content: WindowContent,
}

/// WindowManager: owns floating-window collection, z-order, focus, and bounds.
/// Window content and drag/resize pointer state stay outside this manager.
pub struct WindowManager {
    windows: Vec<FloatingWindow>,
    focused: Option<WindowId>,
    next_id: WindowId,
    cascade: usize,
}

impl WindowManager {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let manager = Self::empty();
        cx.notify();
        manager
    }

    fn empty() -> Self {
        Self {
            windows: Vec::new(),
            focused: None,
            next_id: 1,
            cascade: 0,
        }
    }

    fn open_window_inner(
        &mut self,
        title: SharedString,
        content: WindowContent,
        size_hint: (f32, f32),
    ) -> WindowId {
        let id = self.next_id;
        self.next_id += 1;
        let step = (self.cascade % 6) as f32;
        self.cascade += 1;
        let bounds = FloatingBounds {
            x: 48.0 + step * 26.0,
            y: 48.0 + step * 22.0,
            width: size_hint.0,
            height: size_hint.1,
        };
        self.windows.push(FloatingWindow {
            id,
            title,
            bounds,
            content,
        });
        self.focused = Some(id);
        id
    }

    pub fn open_render(
        &mut self,
        key: String,
        title: String,
        size_hint: (f32, f32),
        cx: &mut Context<Self>,
    ) -> WindowId {
        let id = self.open_render_inner(key, title, size_hint);
        cx.notify();
        id
    }

    fn open_render_inner(&mut self, key: String, title: String, size_hint: (f32, f32)) -> WindowId {
        // A document owns at most one render window. Outline selection only
        // retargets that window and brings it to the front.
        if let Some(id) = self.windows.iter().find_map(|window| {
            matches!(window.content, WindowContent::Render { .. }).then_some(window.id)
        }) {
            if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
                window.title = title.into();
                window.content = WindowContent::Render {
                    key,
                    mode: RenderMode::Diagram,
                };
            }
            if !self.focus_window_inner(id) {
                self.focused = Some(id);
            }
            return id;
        }
        self.open_window_inner(
            title.into(),
            WindowContent::Render {
                key,
                mode: RenderMode::Diagram,
            },
            size_hint,
        )
    }

    pub fn toggle_render_source(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self.toggle_render_source_inner(id) {
            cx.notify();
        }
    }

    fn toggle_render_source_inner(&mut self, id: WindowId) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        let WindowContent::Render { mode, .. } = &mut window.content;
        *mode = match *mode {
            RenderMode::Diagram => RenderMode::Source,
            RenderMode::Source => RenderMode::Diagram,
        };
        if !self.focus_window_inner(id) {
            self.focused = Some(id);
        }
        true
    }

    pub fn retarget_render_key(
        &mut self,
        id: WindowId,
        key: String,
        title: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.retarget_render_key_inner(id, key, title) {
            cx.notify();
        }
    }

    fn retarget_render_key_inner(
        &mut self,
        id: WindowId,
        key: String,
        title: Option<String>,
    ) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        let WindowContent::Render {
            key: window_key, ..
        } = &mut window.content;
        let mut changed = false;
        if *window_key != key {
            *window_key = key;
            changed = true;
        }
        if let Some(title) = title {
            if window.title != title.as_str() {
                window.title = title.into();
                changed = true;
            }
        }
        changed
    }

    pub fn clear_windows(&mut self, cx: &mut Context<Self>) {
        if self.windows.is_empty() {
            return;
        }
        self.windows.clear();
        self.focused = None;
        cx.notify();
    }

    pub fn close_window(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.close_window_inner(id);
        cx.notify();
    }

    fn close_window_inner(&mut self, id: WindowId) -> bool {
        let Some(pos) = self.windows.iter().position(|window| window.id == id) else {
            return false;
        };
        self.windows.remove(pos);
        if self.focused == Some(id) {
            self.focused = self.windows.last().map(|window| window.id);
        }
        true
    }

    pub fn focus_window(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if !self.focus_window_inner(id) {
            return;
        }
        cx.notify();
    }

    fn focus_window_inner(&mut self, id: WindowId) -> bool {
        let Some(pos) = self.windows.iter().position(|window| window.id == id) else {
            return false;
        };
        let already_top = pos + 1 == self.windows.len() && self.focused == Some(id);
        if already_top {
            return false;
        }
        let window = self.windows.remove(pos);
        self.windows.push(window);
        self.focused = Some(id);
        true
    }

    pub fn set_window_bounds(
        &mut self,
        id: WindowId,
        bounds: FloatingBounds,
        cx: &mut Context<Self>,
    ) {
        if self.set_window_bounds_inner(id, bounds) {
            cx.notify();
        }
    }

    fn set_window_bounds_inner(&mut self, id: WindowId, bounds: FloatingBounds) -> bool {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return false;
        };
        if window.bounds == bounds {
            return false;
        }
        window.bounds = bounds;
        true
    }

    pub fn windows(&self) -> &[FloatingWindow] {
        &self.windows
    }

    pub fn focused_id(&self) -> Option<WindowId> {
        self.focused
    }
}

#[cfg(test)]
mod tests {
    use super::{FloatingBounds, RenderMode, WindowContent, WindowManager};

    #[test]
    fn starts_empty_and_opens_focuses_and_closes_windows() {
        let mut manager = WindowManager::empty();
        assert!(manager.windows().is_empty());
        assert!(manager.focused_id().is_none());

        let first = manager.open_window_inner(
            "First".into(),
            WindowContent::Render {
                key: "qmodel/pkg:A".into(),
                mode: RenderMode::Diagram,
            },
            (440.0, 320.0),
        );
        let second = manager.open_window_inner(
            "Second".into(),
            WindowContent::Render {
                key: "qmodel/pkg:B".into(),
                mode: RenderMode::Source,
            },
            (440.0, 320.0),
        );

        assert_eq!(manager.windows().len(), 2);
        assert_eq!(manager.focused_id(), Some(second));
        assert_eq!(manager.windows().last().unwrap().title, "Second");

        assert!(manager.focus_window_inner(first));
        assert_eq!(manager.focused_id(), Some(first));
        assert_eq!(manager.windows().last().unwrap().id, first);

        let moved = FloatingBounds {
            x: 10.0,
            y: 20.0,
            width: 320.0,
            height: 200.0,
        };
        assert!(manager.set_window_bounds_inner(first, moved));
        assert_eq!(manager.windows().last().unwrap().bounds, moved);

        assert!(manager.close_window_inner(first));
        assert_eq!(manager.windows().len(), 1);
        assert_eq!(manager.focused_id(), Some(second));
    }

    #[test]
    fn outline_selection_retargets_single_render_window() {
        let mut manager = WindowManager::empty();
        let first =
            manager.open_render_inner("umodel/pkg:Demo".into(), "Demo".into(), (520.0, 420.0));

        let same =
            manager.open_render_inner("umodel/pkg:Core".into(), "Core".into(), (520.0, 420.0));
        assert_eq!(same, first);
        let retargeted = manager.open_render_inner(
            "umodel/pkg:Workspace".into(),
            "Workspace".into(),
            (520.0, 420.0),
        );
        assert_eq!(retargeted, first);
        assert_eq!(manager.windows().len(), 1);
        let render = manager.windows().iter().find(|w| w.id == first).unwrap();
        assert_eq!(render.title, "Workspace");
        assert_eq!(
            render.content,
            WindowContent::Render {
                key: "umodel/pkg:Workspace".into(),
                mode: RenderMode::Diagram
            }
        );
        assert_eq!(manager.focused_id(), Some(first));

        assert!(manager.toggle_render_source_inner(first));
        assert_eq!(
            manager
                .windows()
                .iter()
                .find(|w| w.id == first)
                .unwrap()
                .content,
            WindowContent::Render {
                key: "umodel/pkg:Workspace".into(),
                mode: RenderMode::Source
            }
        );
        assert!(manager.toggle_render_source_inner(first));
        assert_eq!(
            manager
                .windows()
                .iter()
                .find(|w| w.id == first)
                .unwrap()
                .content,
            WindowContent::Render {
                key: "umodel/pkg:Workspace".into(),
                mode: RenderMode::Diagram
            }
        );
    }

    #[test]
    fn retarget_render_key_updates_key_and_title() {
        let mut manager = WindowManager::empty();
        let id =
            manager.open_render_inner("qmodel/class:old".into(), "Old".into(), (440.0, 320.0));

        assert!(manager.retarget_render_key_inner(
            id,
            "qmodel/class:new".into(),
            Some("New".into())
        ));
        let render = manager.windows().iter().find(|w| w.id == id).unwrap();
        assert_eq!(render.title, "New");
        assert_eq!(
            render.content,
            WindowContent::Render {
                key: "qmodel/class:new".into(),
                mode: RenderMode::Diagram
            }
        );

        assert!(!manager.retarget_render_key_inner(
            id,
            "qmodel/class:new".into(),
            Some("New".into())
        ));
    }
}
