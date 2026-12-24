//! Shared visual vocabulary and drawing shell for HSM and UML diagram panes.
//! Layout and semantic glyphs remain in each model-specific renderer.

use gpui_kit::*;

pub const FONT_FAMILY: &str = ".SystemUIFont";
pub const FONT_SIZE: f32 = 14.0;
pub const ROW: f32 = 24.0;
pub const INDENT: f32 = 26.0;
pub const MARGIN: f32 = 16.0;
pub const LANE_GAP: f32 = 14.0;

/// Role-based dimming levels; transitions fade most, rails/guides less.
pub const DIM_TRANSITION: f32 = 0.15;
pub const DIM_ENTRY_EXIT: f32 = 0.25;
pub const DIM_STRUCTURE: f32 = 0.35;

pub fn focus_color() -> Rgba {
    rgb(0xffb020)
}
pub fn selected_text_color() -> Rgba {
    rgb(0xffd27f)
}
pub fn text_color() -> Rgba {
    rgb(0xf0f0f0)
}
pub fn detail_color() -> Rgba {
    rgb(0xc0c0c0)
}
pub fn fold_color() -> Rgba {
    rgb(0xd0d0d0)
}
pub fn guide_color() -> Rgba {
    rgb(0x8fa8bd)
}
pub fn state_rail_color() -> Rgba {
    rgb(0xe89a9a)
}
pub fn dependency_color() -> Rgba {
    rgb(0xb8cce0)
}
pub fn realize_color() -> Rgba {
    rgb(0xc4b4dc)
}
pub fn interface_color() -> Rgba {
    rgb(0xa8d0c4)
}
pub fn orphan_color() -> Rgba {
    rgb(0xf0a0a0)
}

pub const HISTORY_MARKER_RADIUS: f32 = 6.5;

#[derive(Clone, Copy)]
pub struct LinkMetrics {
    pub line_width: f32,
    pub arrow_half_width: f32,
    pub arrow_length: f32,
    pub halo_width: f32,
    pub hollow_border_width: f32,
}

pub fn link_metrics(selected: bool) -> LinkMetrics {
    LinkMetrics {
        line_width: if selected { 3.2 } else { 1.2 },
        arrow_half_width: if selected { 5.5 } else { 4.0 },
        arrow_length: if selected { 9.0 } else { 7.0 },
        halo_width: if selected { 11.0 } else { 7.0 },
        hollow_border_width: if selected { 2.4 } else { 1.2 },
    }
}

pub fn rail_width(selected: bool) -> f32 {
    if selected { 5.0 } else { 3.5 }
}
pub fn guide_width(selected: bool) -> f32 {
    if selected { 3.6 } else { 1.6 }
}
pub fn history_radius(selected: bool) -> f32 {
    if selected { 8.0 } else { 6.5 }
}
pub fn dot_radius(selected: bool) -> f32 {
    if selected { 3.6 } else { 3.0 }
}
pub fn hollow_border_width(selected: bool) -> f32 {
    link_metrics(selected).hollow_border_width
}

pub fn measure_line(window: &Window, text: &str, bold: bool, italic: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut f = font(FONT_FAMILY);
    if bold {
        f = f.bold();
    }
    if italic {
        f = f.italic();
    }
    let run = TextRun {
        len: text.len(),
        font: f,
        color: hsla(0.0, 0.0, 0.0, 1.0),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        px(FONT_SIZE),
        &[run],
        None,
    );
    f32::from(line.width())
}

pub fn line_stroke(
    window: &mut Window,
    o: Point<Pixels>,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    w: f32,
    color: Rgba,
) {
    let mut b = PathBuilder::stroke(px(w));
    b.move_to(point(o.x + px(x1), o.y + px(y1)));
    b.line_to(point(o.x + px(x2), o.y + px(y2)));
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

pub fn polyline_stroke(
    window: &mut Window,
    o: Point<Pixels>,
    pts: &[(f32, f32)],
    w: f32,
    color: Rgba,
) {
    if pts.len() < 2 {
        return;
    }
    let mut b = PathBuilder::stroke(px(w));
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = point(o.x + px(*x), o.y + px(*y));
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

/// A connected polyline whose elbow corners are rounded and joined in one
/// path, avoiding butt-cap seams between separate horizontal/vertical strokes.
pub fn rounded_polyline_stroke(
    window: &mut Window,
    o: Point<Pixels>,
    pts: &[(f32, f32)],
    w: f32,
    color: Rgba,
) {
    if pts.len() < 2 {
        return;
    }
    let style = PathStyle::Stroke(StrokeOptions {
        line_width: w,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Round,
        miter_limit: 4.0,
    });
    let mut b = PathBuilder::stroke(px(w)).with_style(style);
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = point(o.x + px(*x), o.y + px(*y));
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

pub fn poly_fill(window: &mut Window, o: Point<Pixels>, pts: &[(f32, f32)], color: Rgba) {
    if pts.len() < 3 {
        return;
    }
    let mut b = PathBuilder::fill();
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = point(o.x + px(*x), o.y + px(*y));
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
}

pub fn rect_fill(
    window: &mut Window,
    o: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: Rgba,
) {
    let bounds = Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(w), px(h)));
    window.paint_quad(quad(
        bounds,
        px(radius),
        color,
        px(0.),
        transparent_black(),
        Default::default(),
    ));
}

pub fn circle_paint(
    window: &mut Window,
    o: Point<Pixels>,
    cx: f32,
    cy: f32,
    r: f32,
    fill: Rgba,
    border_w: f32,
    border_color: Rgba,
) {
    let bounds = Bounds::new(
        point(o.x + px(cx - r), o.y + px(cy - r)),
        size(px(2.0 * r), px(2.0 * r)),
    );
    window.paint_quad(quad(
        bounds,
        px(r),
        fill,
        px(border_w),
        border_color,
        Default::default(),
    ));
}

pub fn fold_tri(folded: bool, x: f32, y: f32) -> [(f32, f32); 3] {
    if folded {
        [(x, y - 5.0), (x + 8.0, y), (x, y + 5.0)]
    } else {
        [(x - 1.0, y - 3.0), (x + 9.0, y - 3.0), (x + 4.0, y + 3.0)]
    }
}

/// Shared selected-row treatment: a restrained focus tint and slim left
/// accent, without boxing the entire row in a bright outline.
pub fn paint_row_selection(window: &mut Window, o: Point<Pixels>, right: f32, row_y: f32) {
    let focus = focus_color();
    let top = row_y - ROW / 2.0;
    let width = (right - 4.0).max(0.0);
    rect_fill(
        window,
        o,
        2.0,
        top + 3.0,
        width,
        ROW - 6.0,
        4.0,
        rgba(0xffb02022),
    );
    rect_fill(window, o, 2.0, top + 4.0, 3.0, ROW - 8.0, 1.5, focus);
}

/// Shared arrowhead: filled or background-filled outlined tip.
pub fn paint_arrow_head(
    window: &mut Window,
    o: Point<Pixels>,
    x: f32,
    base_y: f32,
    tip_y: f32,
    half_width: f32,
    color: Rgba,
    background: Rgba,
    hollow: bool,
    border_w: f32,
) {
    let tri = [
        (x - half_width, base_y),
        (x + half_width, base_y),
        (x, tip_y),
    ];
    if hollow {
        poly_fill(window, o, &tri, background);
        let closed = [tri[0], tri[1], tri[2], tri[0]];
        polyline_stroke(window, o, &closed, border_w, color);
    } else {
        poly_fill(window, o, &tri, color);
    }
}

pub fn diagram_canvas<P>(paint: P) -> impl IntoElement
where
    P: Fn(&mut Window, Bounds<Pixels>) + 'static,
{
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, _cx| paint(window, bounds),
    )
    .size_full()
}

pub fn diagram_base(content_w: f32, content_h: f32, canvas_el: impl IntoElement) -> Div {
    div().relative().w(px(content_w)).h(px(content_h)).child(
        div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w(px(content_w))
            .h(px(content_h))
            .child(canvas_el),
    )
}

pub fn row_hit_overlay(
    key: &str,
    y: f32,
    content_w: f32,
    selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let mut row = div()
        .id(ElementId::Name(format!("render-row-{}", key).into()))
        .absolute()
        .left(px(0.0))
        .top(px(y - ROW / 2.0))
        .w(px(content_w))
        .h(px(ROW))
        .cursor_pointer();
    if !selected {
        row = row.hover(|style| style.bg(rgba(0xffffff14)));
    }
    row.on_click(on_click)
}

pub fn fold_hit_overlay(
    key: &str,
    x: f32,
    y: f32,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(ElementId::Name(format!("render-fold-{}", key).into()))
        .absolute()
        .left(px(x - 4.0))
        .top(px(y - ROW / 2.0))
        .w(px(20.0))
        .h(px(ROW))
        .cursor_pointer()
        .on_click(on_click)
}
