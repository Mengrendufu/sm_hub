use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::*;
use qmodel_core::layout::{Layout as QLayout, PartStyle, RowKind as QRowKind};
use qmodel_core::xml as qxml;
use umodel_core::layout::{InterfaceRole, Layout as ULayout, RelKind, RowKind as URowKind};

use crate::application::document_session::RenderSnapshot;
use crate::ui::element_menu::{self, ElementMenuKind};
use crate::ui::render_common::{
    self, FONT_SIZE, HISTORY_MARKER_RADIUS, INDENT, LANE_GAP, MARGIN, ROW, circle_paint,
    dependency_color, detail_color, dot_radius, focus_color, fold_color, fold_hit_overlay,
    fold_tri, guide_color, guide_width, history_radius, hollow_border_width, interface_color,
    line_stroke, link_metrics, measure_line, orphan_color, paint_arrow_head, paint_row_selection,
    poly_fill, polyline_stroke, rail_width, realize_color, rect_fill, rect_stroke, row_hit_overlay,
    selected_text_color, state_rail_color, text_color,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderEvent {
    Select { key: String },
}

pub struct RenderPane {
    snapshot: Option<RenderSnapshot>,
    selected_key: Option<String>,
    folded: std::collections::HashSet<String>,
}

impl EventEmitter<RenderEvent> for RenderPane {}

impl RenderPane {
    pub fn new() -> Self {
        Self {
            snapshot: None,
            selected_key: None,
            folded: std::collections::HashSet::new(),
        }
    }

    pub fn set_snapshot(&mut self, snapshot: Option<RenderSnapshot>, cx: &mut Context<Self>) {
        self.selected_key = snapshot_selected_key(snapshot.as_ref());
        self.snapshot = snapshot;
        cx.notify();
    }

    pub fn reset_selection(&mut self, cx: &mut Context<Self>) {
        let selected = snapshot_selected_key(self.snapshot.as_ref());
        if self.selected_key != selected {
            self.selected_key = selected;
            cx.notify();
        }
    }

    fn select_key(&mut self, key: String, cx: &mut Context<Self>) {
        if self.selected_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.selected_key = Some(key.clone());
        cx.emit(RenderEvent::Select { key });
        cx.notify();
    }

    fn toggle_fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.folded.remove(key) {
            self.folded.insert(key.to_string());
        }
        cx.notify();
    }
}

fn snapshot_selected_key(snapshot: Option<&RenderSnapshot>) -> Option<String> {
    match snapshot {
        Some(RenderSnapshot::Statechart { selected_key, .. })
        | Some(RenderSnapshot::UModelLayout { selected_key, .. }) => Some(selected_key.clone()),
        _ => None,
    }
}

fn part_font(style: PartStyle) -> (bool, bool) {
    match style {
        PartStyle::MatterName | PartStyle::StateName | PartStyle::Trig => (true, false),
        PartStyle::TrigCatchAll | PartStyle::TrigBrief => (true, true),
        PartStyle::BriefCode => (false, true),
        _ => (false, false),
    }
}

fn part_color(style: PartStyle, selected: bool, orphan: bool) -> Rgba {
    if selected
        && !matches!(
            style,
            PartStyle::MatterDetail | PartStyle::Code | PartStyle::BriefCode
        )
    {
        return selected_text_color();
    }
    match style {
        PartStyle::MatterName => text_color(),
        PartStyle::MatterDetail => detail_color(),
        PartStyle::StateName => {
            if orphan {
                orphan_color()
            } else {
                text_color()
            }
        }
        PartStyle::Trig | PartStyle::TrigCatchAll | PartStyle::TrigBrief => text_color(),
        PartStyle::BriefCode | PartStyle::Code => detail_color(),
        PartStyle::Label | PartStyle::None => text_color(),
    }
}

fn rel_color(kind: RelKind) -> Rgba {
    match kind {
        RelKind::Dependency => dependency_color(),
        RelKind::Realize => realize_color(),
    }
}
fn kind_color(kind: URowKind) -> Rgba {
    match kind {
        URowKind::Package => rgb(0xe0b878),
        URowKind::Subsystem => rgb(0xa8c4dc),
        URowKind::Component => rgb(0x9ab8cc),
        URowKind::Interface => interface_color(),
        URowKind::Dependency | URowKind::Realize => interface_color(),
        URowKind::Attribute => interface_color(),
        URowKind::Operation => realize_color(),
    }
}

#[derive(Clone)]
struct QRowVis {
    y: f32,
    x: f32,
    key: String,
    text_x: f32,
    label_end: f32,
    kind: QRowKind,
    can_fold: bool,
    folded: bool,
    has_choice: bool,
    parent_row: Option<usize>,
    tparent_row: Option<usize>,
    internal: bool,
    unresolved: bool,
    selected: bool,
    orphan: bool,
    history_label: Option<String>,
    parts: Vec<qmodel_core::layout::Part>,
}

#[derive(Clone)]
struct QLinkVis {
    row: usize,
    x: f32,
    row_y: f32,
    target_y: f32,
    via_history: bool,
    hist_type: Option<String>,
}

#[derive(Clone)]
struct DotVis {
    x: f32,
    y: f32,
    selected: bool,
}

fn paint_qmodel(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    rows: &[QRowVis],
    links: &[QLinkVis],
    dots: &[DotVis],
    width: f32,
    selected_row: Option<usize>,
    background: Rgba,
) {
    let o = bounds.origin;
    let right = width;
    let red = state_rail_color();
    let blue = dependency_color();
    let focus = focus_color();
    let fold = fold_color();

    // State nesting guides: selected states carry the same emphasis as their rail.
    for r in rows {
        if r.kind != QRowKind::State {
            continue;
        }
        let Some(pr) = r.tparent_row else { continue };
        let x = r.x - INDENT + 4.0;
        let y0 = rows[pr].y + 7.0;
        let color = if r.selected { focus } else { red };
        let w = guide_width(r.selected);
        polyline_stroke(window, o, &[(x, y0), (x, r.y), (r.x - 3.0, r.y)], w, color);
    }

    for r in rows {
        let tc = if r.selected { focus } else { blue };
        match r.kind {
            QRowKind::State => {
                if r.can_fold {
                    poly_fill(window, o, &fold_tri(r.folded, r.x, r.y), fold);
                }
                let rail = if r.selected { focus } else { red };
                let w = rail_width(r.selected);
                line_stroke(window, o, r.label_end + 8.0, r.y, right - 8.0, r.y, w, rail);
            }
            QRowKind::Initial => {
                circle_paint(window, o, r.x + 4.0, r.y, 4.0, tc, 0.0, tc);
            }
            QRowKind::History => {
                let bw = hollow_border_width(r.selected);
                circle_paint(
                    window,
                    o,
                    r.x + 6.0,
                    r.y,
                    HISTORY_MARKER_RADIUS,
                    background,
                    bw,
                    tc,
                );
            }
            QRowKind::Tran => {
                if r.has_choice {
                    poly_fill(window, o, &fold_tri(r.folded, r.x, r.y), fold);
                }
                if r.internal || r.unresolved {
                    line_stroke(
                        window,
                        o,
                        r.label_end + 6.0,
                        r.y,
                        r.label_end + 30.0,
                        r.y,
                        link_metrics(false).line_width,
                        tc,
                    );
                    if r.internal {
                        rect_fill(window, o, r.label_end + 30.0, r.y - 4.0, 8.0, 8.0, 0.0, tc);
                    }
                }
            }
            QRowKind::Branch => {
                if let Some(p) = r.parent_row {
                    let cx = r.x + 4.0;
                    let sx = rows[p].x + 4.0;
                    let py = rows[p].y;
                    let bw = hollow_border_width(r.selected);
                    polyline_stroke(
                        window,
                        o,
                        &[(sx, py + 7.0), (sx, r.y), (cx - 5.0, r.y)],
                        bw,
                        tc,
                    );
                    let dpts = [
                        (cx - 5.0, r.y),
                        (cx, r.y - 5.0),
                        (cx + 5.0, r.y),
                        (cx, r.y + 5.0),
                    ];
                    poly_fill(window, o, &dpts, background);
                    let mut closed = dpts.to_vec();
                    closed.push(dpts[0]);
                    polyline_stroke(window, o, &closed, bw, tc);
                }
            }
            _ => {}
        }
    }

    // A background-colored halo under each lane leaves clean gaps at crossings.
    for l in links {
        let r = &rows[l.row];
        let dir = if l.target_y > l.row_y { 1.0 } else { -1.0 };
        let metrics = link_metrics(r.selected);
        let halo = metrics.halo_width;
        let alen = metrics.arrow_length;
        let (start, end) = if l.via_history {
            let radius = history_radius(r.selected);
            let tip = l.target_y - dir * radius;
            let base = tip - dir * alen;
            (l.row_y + dir * 6.0, base)
        } else {
            (l.row_y + dir * 6.0, l.target_y - dir * (alen + 2.0))
        };
        line_stroke(window, o, l.x, start, l.x, end, halo, background);
    }

    // Draw selected links on top of unselected ones so focus stays visible.
    for selected_pass in [false, true] {
        for l in links {
            let r = &rows[l.row];
            if r.selected != selected_pass {
                continue;
            }
            let dir = if l.target_y > l.row_y { 1.0 } else { -1.0 };
            let start_x = r.label_end + 6.0;
            let color = if r.selected { focus } else { blue };
            let metrics = link_metrics(r.selected);
            let w = metrics.line_width;
            let ah = metrics.arrow_half_width;
            let alen = metrics.arrow_length;
            line_stroke(window, o, start_x, l.row_y, l.x, l.row_y, w, color);
            if l.via_history {
                let radius = history_radius(r.selected);
                let tip = l.target_y - dir * radius;
                let base = tip - dir * alen;
                line_stroke(window, o, l.x, l.row_y, l.x, base, w, color);
                paint_arrow_head(window, o, l.x, base, tip, ah, color, background, false, 0.0);
                circle_paint(
                    window,
                    o,
                    l.x,
                    l.target_y,
                    radius,
                    background,
                    metrics.hollow_border_width,
                    color,
                );
            } else {
                let base = l.target_y - dir * (alen + 1.0);
                line_stroke(window, o, l.x, l.row_y, l.x, base, w, color);
                paint_arrow_head(
                    window,
                    o,
                    l.x,
                    base,
                    l.target_y - dir,
                    ah,
                    color,
                    background,
                    false,
                    0.0,
                );
            }
        }
    }

    for d in dots {
        let color = if d.selected { focus } else { blue };
        circle_paint(
            window,
            o,
            d.x,
            d.y,
            dot_radius(d.selected),
            color,
            0.0,
            color,
        );
    }

    if let Some(sr) = selected_row {
        if let Some(r) = rows.get(sr) {
            paint_row_selection(window, o, right, r.y);
        }
    }
}

#[derive(Clone)]
struct URowVis {
    y: f32,
    x: f32,
    key: String,
    text_x: f32,
    label_end: f32,
    kind: URowKind,
    role: Option<InterfaceRole>,
    parent_row: Option<usize>,
    can_fold: bool,
    folded: bool,
    selected: bool,
    label: String,
    meta: String,
}

#[derive(Clone)]
struct ULinkVis {
    x: f32,
    start_x: f32,
    source_y: f32,
    target_y: f32,
    kind: RelKind,
    selected: bool,
}

fn paint_interface_icon(
    window: &mut Window,
    o: Point<Pixels>,
    role: InterfaceRole,
    x: f32,
    y: f32,
    r: f32,
    selected: bool,
    color: Rgba,
    background: Rgba,
) {
    match role {
        InterfaceRole::Provides => circle_paint(window, o, x, y, r, color, 0.0, color),
        InterfaceRole::Requires => {
            rect_fill(
                window,
                o,
                x - r,
                y - r * 0.65,
                r * 2.0,
                r * 1.3,
                0.0,
                background,
            );
            let bw = hollow_border_width(selected);
            rect_stroke(window, o, x - r, y - r * 0.65, r * 2.0, r * 1.3, bw, color);
        }
    }
}

fn paint_umodel(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    rows: &[URowVis],
    links: &[ULinkVis],
    width: f32,
    selected_row: Option<usize>,
    background: Rgba,
) {
    let o = bounds.origin;
    let right = width;
    let focus = focus_color();
    let guide = guide_color();
    let fold = fold_color();

    // Hierarchy guides mirror the HSM state nesting guides.
    for r in rows {
        if r.kind.is_relation() || r.kind.is_member() {
            continue;
        }
        let Some(pr) = r.parent_row else { continue };
        let x = r.x - INDENT + 4.0;
        let y0 = rows[pr].y + 7.0;
        let color = if r.selected { focus } else { guide };
        let w = guide_width(r.selected);
        polyline_stroke(window, o, &[(x, y0), (x, r.y), (r.x - 3.0, r.y)], w, color);
    }

    for r in rows {
        if let Some(rk) = r.kind.rel_kind() {
            // Transition-like relation row: carries the semantic arrowhead,
            // and intentionally has no rail (like HSM transition rows).
            let color = if r.selected { focus } else { rel_color(rk) };
            let ix = r.x + 16.0;
            let dpts = [(ix, r.y - 5.0), (ix, r.y + 5.0), (ix + 10.0, r.y)];
            match rk {
                RelKind::Dependency => poly_fill(window, o, &dpts, color),
                RelKind::Realize => {
                    poly_fill(window, o, &dpts, background);
                    let mut closed = dpts.to_vec();
                    closed.push(dpts[0]);
                    let bw = hollow_border_width(r.selected);
                    polyline_stroke(window, o, &closed, bw, color);
                }
            }
            continue;
        }
        if r.kind.is_member() {
            // Interface member row: kind glyph, no rail.
            let color = if r.selected {
                focus
            } else {
                kind_color(r.kind)
            };
            let ix = r.x + 16.0;
            match r.kind {
                URowKind::Attribute => {
                    rect_fill(window, o, ix + 1.0, r.y - 4.0, 8.0, 8.0, 2.0, color);
                }
                URowKind::Operation => {
                    line_stroke(window, o, ix + 1.0, r.y, ix + 9.0, r.y, 2.0, color);
                    line_stroke(
                        window,
                        o,
                        ix + 5.0,
                        r.y - 4.0,
                        ix + 5.0,
                        r.y + 4.0,
                        2.0,
                        color,
                    );
                }
                _ => {}
            }
            continue;
        }

        if r.can_fold {
            poly_fill(window, o, &fold_tri(r.folded, r.x, r.y), fold);
        }
        let kc = if r.selected {
            focus
        } else if r.kind == URowKind::Interface {
            interface_color()
        } else {
            kind_color(r.kind)
        };
        let ix = r.x + 16.0;
        match r.kind {
            URowKind::Package | URowKind::Subsystem => {
                rect_fill(window, o, ix, r.y - 5.0, 10.0, 10.0, 2.0, kc);
            }
            URowKind::Component => {
                circle_paint(window, o, ix + 5.0, r.y, 5.0, kc, 0.0, kc);
            }
            URowKind::Interface => {
                paint_interface_icon(
                    window,
                    o,
                    r.role.unwrap_or(InterfaceRole::Provides),
                    ix + 5.0,
                    r.y,
                    5.0,
                    r.selected,
                    kc,
                    background,
                );
            }
            _ => {}
        }
        let rail_w = rail_width(r.selected);
        line_stroke(
            window,
            o,
            r.label_end + 8.0,
            r.y,
            right - 8.0,
            r.y,
            rail_w,
            kc,
        );
    }

    // Background halos keep lanes visually separate when they cross rails.
    for l in links {
        let dir = if l.target_y > l.source_y { 1.0 } else { -1.0 };
        let metrics = link_metrics(l.selected);
        let halo = metrics.halo_width;
        let alen = metrics.arrow_length;
        line_stroke(
            window,
            o,
            l.x,
            l.source_y + dir * 6.0,
            l.x,
            l.target_y - dir * (alen + 2.0),
            halo,
            background,
        );
    }

    // Selected links draw last and carry the same emphasis as HSM links.
    for selected_pass in [false, true] {
        for l in links {
            if l.selected != selected_pass {
                continue;
            }
            let tc = if l.selected { focus } else { rel_color(l.kind) };
            let dir = if l.target_y > l.source_y { 1.0 } else { -1.0 };
            let metrics = link_metrics(l.selected);
            let w = metrics.line_width;
            let ah = metrics.arrow_half_width;
            let alen = metrics.arrow_length;
            let base = l.target_y - dir * (alen + 1.0);
            line_stroke(window, o, l.start_x, l.source_y, l.x, l.source_y, w, tc);
            line_stroke(window, o, l.x, l.source_y, l.x, base, w, tc);
            let tip = l.target_y - dir;
            let hollow = l.kind == RelKind::Realize;
            paint_arrow_head(
                window,
                o,
                l.x,
                base,
                tip,
                ah,
                tc,
                background,
                hollow,
                metrics.hollow_border_width,
            );
        }
    }

    if let Some(sr) = selected_row {
        if let Some(r) = rows.get(sr) {
            paint_row_selection(window, o, right, r.y);
        }
    }
}

fn q_layout_rows(
    doc: &qxml::Doc,
    layout: &QLayout,
    selected_key: &str,
    window: &Window,
) -> (
    Vec<QRowVis>,
    Vec<QLinkVis>,
    Vec<DotVis>,
    f32,
    f32,
    Option<usize>,
) {
    let mut rows = Vec::new();
    let mut label_ends = Vec::new();
    let mut selected_row = None;
    for (i, r) in layout.rows.iter().enumerate() {
        let x = MARGIN + r.depth as f32 * INDENT;
        let text_x = x + r.lead;
        let mut w = 0.0;
        for p in &r.parts {
            let (bold, italic) = part_font(p.style);
            w += measure_line(window, &p.text, bold, italic);
        }
        let label_end = text_x + w;
        label_ends.push(label_end);
        let selected = r.key == selected_key;
        if selected {
            selected_row = Some(i);
        }
        let history_label = if r.kind == QRowKind::History {
            Some(if qxml::attr(doc, r.node, "type") == Some("deep") {
                "H*".to_string()
            } else {
                "H".to_string()
            })
        } else {
            None
        };
        rows.push(QRowVis {
            y: MARGIN + 10.0 + i as f32 * ROW,
            x,
            key: r.key.clone(),
            text_x,
            label_end,
            kind: r.kind,
            can_fold: r.can_fold,
            folded: r.folded,
            has_choice: r.has_choice,
            parent_row: r.parent_row,
            tparent_row: r.tparent_row,
            internal: r.internal,
            unresolved: r.unresolved,
            selected,
            orphan: r.orphan,
            history_label,
            parts: r.parts.clone(),
        });
    }
    let label_max = label_ends.iter().copied().fold(200.0f32, f32::max);
    let lane0 = label_max + 24.0;
    let content_w =
        (lane0 + layout.lane_count.max(1) as f32 * LANE_GAP + 16.0).max(label_max + 24.0);
    let content_h = MARGIN * 2.0 + rows.len() as f32 * ROW + 10.0;
    let mut links = Vec::new();
    for l in &layout.links {
        if l.row >= rows.len() || l.target_row >= rows.len() {
            continue;
        }
        links.push(QLinkVis {
            row: l.row,
            x: lane0 + l.lane as f32 * LANE_GAP,
            row_y: rows[l.row].y,
            target_y: rows[l.target_row].y,
            via_history: l.via_history,
            hist_type: l.hist_type.clone(),
        });
    }
    let mut dots = Vec::new();
    for net in &layout.nets {
        if net.members.len() < 2 {
            continue;
        }
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        let mut net_selected = false;
        for &li in &net.members {
            let Some(l) = layout.links.get(li) else {
                continue;
            };
            if l.row >= rows.len() || l.target_row >= rows.len() {
                continue;
            }
            let ry = rows[l.row].y;
            let ty = rows[l.target_row].y;
            lo = lo.min(ry.min(ty));
            hi = hi.max(ry.max(ty));
            net_selected |= rows[l.row].selected;
        }
        for &li in &net.members {
            let Some(l) = layout.links.get(li) else {
                continue;
            };
            if l.row >= rows.len() || l.target_row >= rows.len() {
                continue;
            }
            let ry = rows[l.row].y;
            if ry > lo && ry < hi {
                dots.push(DotVis {
                    x: lane0 + l.lane as f32 * LANE_GAP,
                    y: ry,
                    selected: net_selected,
                });
            }
        }
    }
    (rows, links, dots, content_w, content_h, selected_row)
}

fn q_model_inner(
    rows: &[QRowVis],
    links: &[QLinkVis],
    dots: &[DotVis],
    content_w: f32,
    content_h: f32,
    selected_row: Option<usize>,
    render_bg: Rgba,
    cx: &mut Context<RenderPane>,
) -> impl IntoElement {
    let rows_v = rows.to_vec();
    let links_v = links.to_vec();
    let dots_v = dots.to_vec();
    let canvas_el = render_common::diagram_canvas(move |window, bounds| {
        paint_qmodel(
            window,
            bounds,
            &rows_v,
            &links_v,
            &dots_v,
            content_w,
            selected_row,
            render_bg,
        );
    });
    let mut inner = render_common::diagram_base(content_w, content_h, canvas_el);
    for r in rows {
        let mut lab = div()
            .absolute()
            .left(px(r.text_x))
            .top(px(r.y - ROW / 2.0))
            .h(px(ROW))
            .flex()
            .items_center();
        for part in &r.parts {
            if part.text.is_empty() {
                continue;
            }
            let (bold, italic) = part_font(part.style);
            let mut sp = div()
                .text_size(px(FONT_SIZE))
                .text_color(part_color(part.style, r.selected, r.orphan))
                .child(part.text.clone());
            if bold {
                sp = sp.font_weight(FontWeight::BOLD);
            }
            if italic {
                sp = sp.italic();
            }
            lab = lab.child(sp);
        }
        inner = inner.child(lab);
        if let Some(history) = &r.history_label {
            let color = if r.selected {
                focus_color()
            } else {
                dependency_color()
            };
            inner = inner.child(
                div()
                    .absolute()
                    .left(px(r.x))
                    .top(px(r.y - 6.0))
                    .w(px(12.0))
                    .h(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(8.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(history.clone()),
            );
        }
    }
    let mut seen_markers = std::collections::HashSet::new();
    for l in links {
        if !l.via_history {
            continue;
        }
        let key = (l.x.round() as i32, l.target_y.round() as i32);
        if !seen_markers.insert(key) {
            continue;
        }
        let selected = rows.get(l.row).map(|r| r.selected).unwrap_or(false);
        let label = match l.hist_type.as_deref() {
            Some("deep") => "H*",
            Some(_) => "H",
            None => "?",
        };
        let color = if selected {
            focus_color()
        } else {
            dependency_color()
        };
        inner = inner.child(
            div()
                .absolute()
                .left(px(l.x - 10.0))
                .top(px(l.target_y - 6.0))
                .w(px(20.0))
                .h(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(8.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(label),
        );
    }
    for r in rows {
        let key = r.key.clone();
        let menu_kind = ElementMenuKind::from_qrow(r.kind);
        inner = inner.child(
            row_hit_overlay(
                &r.key,
                r.y,
                content_w,
                r.selected,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_key(key.clone(), cx);
                    cx.stop_propagation();
                }),
            )
            .context_menu(move |menu, _, _| element_menu::build(menu, menu_kind)),
        );
    }
    for r in rows.iter().filter(|r| r.can_fold) {
        let key = r.key.clone();
        inner = inner.child(fold_hit_overlay(
            &r.key,
            r.x,
            r.y,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_fold(&key, cx);
                cx.stop_propagation();
            }),
        ));
    }
    inner
}

fn u_layout_rows(
    layout: &ULayout,
    selected_key: &str,
    window: &Window,
) -> (Vec<URowVis>, Vec<ULinkVis>, f32, f32, Option<usize>) {
    let mut rows = Vec::new();
    let mut selected_row = None;
    for (i, r) in layout.rows.iter().enumerate() {
        let x = MARGIN + r.depth as f32 * INDENT;
        let text_x = x + 32.0;
        let label_w = measure_line(
            window,
            &r.label,
            matches!(r.kind, URowKind::Package | URowKind::Subsystem),
            false,
        );
        let meta_w = measure_line(window, &r.meta, false, false);
        let label_end = text_x + label_w + 4.0 + meta_w;
        let selected = r.key == selected_key;
        if selected {
            selected_row = Some(i);
        }
        rows.push(URowVis {
            y: MARGIN + 10.0 + i as f32 * ROW,
            x,
            key: r.key.clone(),
            text_x,
            label_end,
            kind: r.kind,
            role: r.role,
            parent_row: r.parent_row,
            can_fold: r.can_fold,
            folded: r.folded,
            selected,
            label: r.label.clone(),
            meta: r.meta.clone(),
        });
    }
    let label_max = rows.iter().map(|r| r.label_end).fold(200.0f32, f32::max);
    let lane0 = label_max + 24.0;
    let content_w =
        (lane0 + layout.lane_count.max(1) as f32 * LANE_GAP + 16.0).max(label_max + 40.0);
    let content_h = MARGIN * 2.0 + rows.len() as f32 * ROW + 24.0;
    let mut links = Vec::new();
    for l in &layout.links {
        if l.source_row >= rows.len() || l.target_row >= rows.len() {
            continue;
        }
        links.push(ULinkVis {
            x: lane0 + l.lane as f32 * LANE_GAP,
            start_x: rows[l.source_row].label_end + 6.0,
            source_y: rows[l.source_row].y,
            target_y: rows[l.target_row].y,
            kind: l.kind,
            selected: rows[l.source_row].selected,
        });
    }
    (rows, links, content_w, content_h, selected_row)
}

fn u_model_inner(
    rows: &[URowVis],
    links: &[ULinkVis],
    content_w: f32,
    content_h: f32,
    selected_row: Option<usize>,
    render_bg: Rgba,
    cx: &mut Context<RenderPane>,
) -> impl IntoElement {
    let rows_v = rows.to_vec();
    let links_v = links.to_vec();
    let canvas_el = render_common::diagram_canvas(move |window, bounds| {
        paint_umodel(
            window,
            bounds,
            &rows_v,
            &links_v,
            content_w,
            selected_row,
            render_bg,
        );
    });
    let mut inner = render_common::diagram_base(content_w, content_h, canvas_el);
    for r in rows {
        let name_color = if r.selected {
            selected_text_color()
        } else {
            text_color()
        };
        let meta_color = detail_color();
        let name = div()
            .text_size(px(FONT_SIZE))
            .text_color(name_color)
            .font_weight(FontWeight::BOLD)
            .child(r.label.clone());
        inner = inner.child(
            h_flex()
                .absolute()
                .left(px(r.text_x))
                .top(px(r.y - ROW / 2.0))
                .h(px(ROW))
                .items_center()
                .gap_1()
                .child(name)
                .child(
                    div()
                        .text_size(px(FONT_SIZE))
                        .text_color(meta_color)
                        .child(r.meta.clone()),
                ),
        );
    }
    for r in rows {
        let key = r.key.clone();
        let menu_kind = ElementMenuKind::from_urow(r.kind);
        inner = inner.child(
            row_hit_overlay(
                &r.key,
                r.y,
                content_w,
                r.selected,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_key(key.clone(), cx);
                    cx.stop_propagation();
                }),
            )
            .context_menu(move |menu, _, _| element_menu::build(menu, menu_kind)),
        );
    }
    for r in rows.iter().filter(|r| r.can_fold) {
        let key = r.key.clone();
        inner = inner.child(fold_hit_overlay(
            &r.key,
            r.x,
            r.y,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_fold(&key, cx);
                cx.stop_propagation();
            }),
        ));
    }
    inner
}

impl Render for RenderPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let render_bg: Rgba = theme.background.into();
        let scroll = div()
            .id("render-pane-scroll")
            .size_full()
            .overflow_scroll()
            .bg(theme.background);

        let Some(snapshot) = self.snapshot.clone() else {
            return scroll.child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Nothing to render"),
            );
        };

        match snapshot {
            RenderSnapshot::Text { text } => scroll.child(
                div()
                    .size_full()
                    .p_3()
                    .text_xs()
                    .text_color(theme.foreground)
                    .font_family(theme.mono_font_family.clone())
                    .child(text),
            ),
            RenderSnapshot::Statechart {
                doc,
                selected_key,
                class_node,
                statechart_node,
                fallback,
            } => {
                let layout = qmodel_core::layout::layout_statechart(
                    &doc,
                    class_node,
                    statechart_node,
                    &self.folded,
                    false,
                    true,
                );
                if layout.rows.is_empty() {
                    return scroll.child(
                        div()
                            .p_3()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(fallback),
                    );
                }
                let effective_selected = self.selected_key.clone().unwrap_or(selected_key);
                let (rows, links, dots, content_w, content_h, selected_row) =
                    q_layout_rows(&doc, &layout, &effective_selected, window);
                let inner = q_model_inner(
                    &rows,
                    &links,
                    &dots,
                    content_w,
                    content_h,
                    selected_row,
                    render_bg,
                    cx,
                );
                scroll.child(inner)
            }
            RenderSnapshot::UModelLayout {
                doc,
                selected_key,
                fallback,
            } => {
                let layout = umodel_core::layout::layout(&doc, &self.folded);
                if layout.rows.is_empty() {
                    return scroll.child(
                        div()
                            .p_3()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(fallback),
                    );
                }
                let effective_selected = self.selected_key.clone().unwrap_or(selected_key);
                let (rows, links, content_w, content_h, selected_row) =
                    u_layout_rows(&layout, &effective_selected, window);
                scroll.child(u_model_inner(
                    &rows,
                    &links,
                    content_w,
                    content_h,
                    selected_row,
                    render_bg,
                    cx,
                ))
            }
        }
    }
}
