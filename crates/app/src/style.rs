//! Global visual style: compact, minimal, square-cornered, dark foggy-gray
//! palette with #595959 ground and stronger-contrast light gray foreground.

use gpui_kit::component::Theme;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::*;

pub fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.radius = px(0.0);
        theme.radius_lg = px(0.0);
        theme.window_radius = px(0.0);
        theme.shadow = false;
        theme.focus_ring = false;
        theme.font_size = px(17.0);
        theme.mono_font_size = px(14.0);
        theme.highlight_theme = HighlightTheme::default_dark();

        let h = |hex: u32| -> Hsla { rgb(hex).into() };
        let c = &mut theme.colors;
        c.background = h(0x595959);
        c.foreground = h(0xf0f0f0);
        c.border = h(0x9a9a9a);
        c.muted = h(0x484848);
        c.muted_foreground = h(0xc4c4c4);
        c.accent = h(0x7c7c7c);
        c.accent_foreground = h(0xffffff);
        c.primary = h(0xa6a6a6);
        c.primary_hover = h(0xb8b8b8);
        c.primary_active = h(0xcacaca);
        c.primary_foreground = h(0x2b2b2b);
        c.danger = h(0xf0a0a0);
        c.danger_hover = h(0xf6b0b0);
        c.danger_active = h(0xf8c0c0);
        c.danger_foreground = h(0x2b2b2b);
        c.caret = h(0xffffff);
        c.link = h(0xffd27f);
        c.link_hover = h(0xffe3a8);
        c.link_active = h(0xfff0c8);
        c.input = h(0x9a9a9a);
        c.button = h(0x707070);
        c.button_hover = h(0x808080);
        c.button_active = h(0x909090);
        c.button_foreground = h(0xf5f5f5);
        c.button_primary = h(0xa6a6a6);
        c.button_primary_hover = h(0xb8b8b8);
        c.button_primary_active = h(0xcacaca);
        c.button_primary_foreground = h(0x2b2b2b);
        c.button_danger = h(0xcf8080);
        c.button_danger_hover = h(0xda8e8e);
        c.button_danger_active = h(0xe49c9c);
        c.button_danger_foreground = h(0x2b2b2b);
        c.list = h(0x595959);
        c.list_hover = h(0x6a6a6a);
        c.list_active = h(0x7c7c7c);
        c.list_active_border = h(0xffffff);
        c.list_even = h(0x5e5e5e);
        c.list_head = h(0x636363);
        c.sidebar = h(0x595959);
        c.sidebar_border = h(0x9a9a9a);
        c.sidebar_foreground = h(0xf0f0f0);
        c.sidebar_accent = h(0x7c7c7c);
        c.sidebar_accent_foreground = h(0xffffff);
        c.selection = h(0x7c7c7c);
        c.scrollbar = h(0x484848);
        c.scrollbar_thumb = h(0xa8a8a8);
        c.scrollbar_thumb_hover = h(0xc8c8c8);
        c.popover = h(0x666666);
        c.popover_foreground = h(0xf5f5f5);
        c.title_bar = h(0x4b4b4b);
        c.title_bar_border = h(0x8f8f8f);
        c.ring = h(0xf0f0f0);
        c.drag_border = h(0xf0f0f0);
        c.drop_target = h(0x7c7c7c);
    });
}
