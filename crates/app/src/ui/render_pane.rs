use std::collections::HashSet;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::*;
use qmodel_core::layout::{Layout as QLayout, PartStyle, RowKind as QRowKind};
use qmodel_core::xml as qxml;
use umodel_core::layout::{InterfaceRole, Layout as ULayout, RelKind, RowKind as URowKind};

use crate::application::document_session::RenderSnapshot;
use crate::ui::element_menu::{self, ElementMenuKind};
use crate::ui::render_common::{
    self, DIM_ENTRY_EXIT, DIM_STRUCTURE, DIM_TRANSITION, FONT_SIZE, HISTORY_MARKER_RADIUS, INDENT,
    LANE_GAP, MARGIN, ROW, circle_paint, dependency_color, detail_color, dot_radius, focus_color,
    fold_color, fold_hit_overlay, fold_tri, guide_color, guide_width, history_radius,
    hollow_border_width, interface_color, line_stroke, link_metrics, measure_line, orphan_color,
    paint_arrow_head, paint_row_selection, poly_fill, polyline_stroke, rail_width, realize_color,
    rect_fill, rect_stroke, row_hit_overlay, selected_text_color, state_rail_color, text_color,
};
use crate::ui::render_focus::RenderFocus;

fn dim_color_at(color: Rgba, dimmed: bool, opacity: f32) -> Rgba {
    if dimmed {
        color.opacity(opacity)
    } else {
        color
    }
}

fn q_row_dim_opacity(kind: QRowKind) -> f32 {
    match kind {
        QRowKind::Tran | QRowKind::Initial | QRowKind::History | QRowKind::Branch => DIM_TRANSITION,
        QRowKind::Entry | QRowKind::Exit => DIM_ENTRY_EXIT,
        _ => DIM_STRUCTURE,
    }
}

fn q_row_hoverable(kind: QRowKind) -> bool {
    matches!(
        kind,
        QRowKind::State
            | QRowKind::Entry
            | QRowKind::Exit
            | QRowKind::Initial
            | QRowKind::History
            | QRowKind::Tran
            | QRowKind::Branch
    )
}

fn u_row_dim_opacity(kind: URowKind) -> f32 {
    if kind.is_relation() {
        DIM_TRANSITION
    } else if kind.is_member() {
        DIM_ENTRY_EXIT
    } else {
        DIM_STRUCTURE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderEvent {
    Select { key: String },
}

pub struct RenderPane {
    snapshot: Option<RenderSnapshot>,
    selected_key: Option<String>,
    focus_active: bool,
    focus: RenderFocus,
    folded: std::collections::HashSet<String>,
}

impl EventEmitter<RenderEvent> for RenderPane {}

impl RenderPane {
    pub fn new() -> Self {
        Self {
            snapshot: None,
            selected_key: None,
            focus_active: true,
            focus: RenderFocus::new(),
            folded: std::collections::HashSet::new(),
        }
    }

    pub fn set_snapshot(&mut self, snapshot: Option<RenderSnapshot>, cx: &mut Context<Self>) {
        let was_first = self.snapshot.is_none();
        self.selected_key = snapshot_selected_key(snapshot.as_ref());
        self.focus_active = if was_first {
            false
        } else {
            self.focus_active && self.selected_key.is_some()
        };
        self.focus.clear_hover();
        self.snapshot = snapshot;
        cx.notify();
    }

    pub fn reset_selection(&mut self, cx: &mut Context<Self>) {
        let selected = snapshot_selected_key(self.snapshot.as_ref());
        let changed = self.selected_key != selected || !self.focus_active;
        let hover_changed = self.focus.clear_hover();
        if changed {
            self.selected_key = selected;
            self.focus_active = true;
        }
        if changed || hover_changed {
            cx.notify();
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        let hover_changed = self.focus.clear_hover();
        if self.selected_key.is_none() && !self.focus_active && !hover_changed {
            return;
        }
        self.selected_key = None;
        self.focus_active = false;
        cx.notify();
    }

    fn enter_hovered(&mut self, token: usize, key: String, cx: &mut Context<Self>) {
        if self.focus.enter_hovered(token, key) {
            cx.notify();
        }
    }

    fn leave_hovered(&mut self, token: usize, cx: &mut Context<Self>) {
        if self.focus.leave_hovered(token) {
            cx.notify();
        }
    }

    fn select_key(&mut self, key: String, cx: &mut Context<Self>) {
        let hover_changed = self.focus.clear_hover();
        if self.selected_key.as_deref() == Some(key.as_str()) && self.focus_active {
            if hover_changed {
                cx.notify();
            }
            return;
        }
        self.selected_key = Some(key.clone());
        self.focus_active = true;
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

fn part_color(style: PartStyle, selected: bool, orphan: bool, dim_opacity: f32) -> Rgba {
    let color = if selected
        && !matches!(
            style,
            PartStyle::MatterDetail | PartStyle::Code | PartStyle::BriefCode
        ) {
        selected_text_color()
    } else {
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
    };
    color.opacity(dim_opacity)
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
    node: usize,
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
    dimmed: bool,
    orphan: bool,
    history_label: Option<String>,
    parts: Vec<qmodel_core::layout::Part>,
}

#[derive(Clone)]
struct QLinkVis {
    row: usize,
    row_key: String,
    source_row: Option<usize>,
    target_row: usize,
    net: usize,
    x: f32,
    row_y: f32,
    target_y: f32,
    via_history: bool,
    hist_type: Option<String>,
    focused: bool,
    dimmed: bool,
}

#[derive(Clone)]
struct DotVis {
    net: usize,
    x: f32,
    y: f32,
    selected: bool,
    dimmed: bool,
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
        let color = dim_color_at(
            if r.selected { focus } else { red },
            r.dimmed,
            DIM_STRUCTURE,
        );
        let w = guide_width(r.selected);
        polyline_stroke(window, o, &[(x, y0), (x, r.y), (r.x - 3.0, r.y)], w, color);
    }

    for r in rows {
        let row_dim = q_row_dim_opacity(r.kind);
        let tc = dim_color_at(if r.selected { focus } else { blue }, r.dimmed, row_dim);
        let fold = dim_color_at(fold, r.dimmed, row_dim);
        match r.kind {
            QRowKind::State => {
                if r.can_fold {
                    poly_fill(window, o, &fold_tri(r.folded, r.x, r.y), fold);
                }
                let rail = dim_color_at(
                    if r.selected { focus } else { red },
                    r.dimmed,
                    DIM_STRUCTURE,
                );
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
        let dir = if l.target_y > l.row_y { 1.0 } else { -1.0 };
        let metrics = link_metrics(l.focused);
        let halo = metrics.halo_width;
        let alen = metrics.arrow_length;
        let (start, end) = if l.via_history {
            let radius = history_radius(l.focused);
            let tip = l.target_y - dir * radius;
            let base = tip - dir * alen;
            (l.row_y + dir * 6.0, base)
        } else {
            (l.row_y + dir * 6.0, l.target_y - dir * (alen + 2.0))
        };
        line_stroke(window, o, l.x, start, l.x, end, halo, background);
    }

    // Draw focused links on top of dimmed/unrelated ones so focus stays visible.
    for focused_pass in [false, true] {
        for l in links {
            if l.focused != focused_pass {
                continue;
            }
            let r = &rows[l.row];
            let dir = if l.target_y > l.row_y { 1.0 } else { -1.0 };
            let start_x = r.label_end + 6.0;
            let color = dim_color_at(
                if l.focused { focus } else { blue },
                l.dimmed,
                DIM_TRANSITION,
            );
            let metrics = link_metrics(l.focused);
            let w = metrics.line_width;
            let ah = metrics.arrow_half_width;
            let alen = metrics.arrow_length;
            line_stroke(window, o, start_x, l.row_y, l.x, l.row_y, w, color);
            if l.via_history {
                let radius = history_radius(l.focused);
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
        let color = dim_color_at(
            if d.selected { focus } else { blue },
            d.dimmed,
            DIM_TRANSITION,
        );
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
    dimmed: bool,
    label: String,
    meta: String,
}

#[derive(Clone)]
struct ULinkVis {
    row_key: String,
    source_row: usize,
    target_row: usize,
    x: f32,
    start_x: f32,
    source_y: f32,
    target_y: f32,
    kind: RelKind,
    focused: bool,
    dimmed: bool,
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
        let color = dim_color_at(
            if r.selected { focus } else { guide },
            r.dimmed,
            DIM_STRUCTURE,
        );
        let w = guide_width(r.selected);
        polyline_stroke(window, o, &[(x, y0), (x, r.y), (r.x - 3.0, r.y)], w, color);
    }

    for r in rows {
        if let Some(rk) = r.kind.rel_kind() {
            let color = dim_color_at(
                if r.selected { focus } else { rel_color(rk) },
                r.dimmed,
                DIM_TRANSITION,
            );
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
            let color = dim_color_at(
                if r.selected {
                    focus
                } else {
                    kind_color(r.kind)
                },
                r.dimmed,
                DIM_ENTRY_EXIT,
            );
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
            poly_fill(
                window,
                o,
                &fold_tri(r.folded, r.x, r.y),
                dim_color_at(fold, r.dimmed, DIM_STRUCTURE),
            );
        }
        let kc = dim_color_at(
            if r.selected {
                focus
            } else if r.kind == URowKind::Interface {
                interface_color()
            } else {
                kind_color(r.kind)
            },
            r.dimmed,
            DIM_STRUCTURE,
        );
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
        let metrics = link_metrics(l.focused);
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

    // Focused links draw last and carry the same emphasis as HSM links.
    for focused_pass in [false, true] {
        for l in links {
            if l.focused != focused_pass {
                continue;
            }
            let tc = dim_color_at(
                if l.focused { focus } else { rel_color(l.kind) },
                l.dimmed,
                DIM_TRANSITION,
            );
            let dir = if l.target_y > l.source_y { 1.0 } else { -1.0 };
            let metrics = link_metrics(l.focused);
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
    selected_focus_key: Option<&str>,
    hover_focus_key: Option<&str>,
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
            node: r.node,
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
            dimmed: false,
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
        let source_depth = layout.rows[l.row].depth;
        let source_row = (0..l.row).rev().find(|&idx| {
            rows[idx].kind == QRowKind::State && layout.rows[idx].depth + 1 == source_depth
        });
        links.push(QLinkVis {
            row: l.row,
            row_key: rows[l.row].key.clone(),
            source_row,
            target_row: l.target_row,
            net: l.net,
            x: lane0 + l.lane as f32 * LANE_GAP,
            row_y: rows[l.row].y,
            target_y: rows[l.target_row].y,
            via_history: l.via_history,
            hist_type: l.hist_type.clone(),
            focused: false,
            dimmed: false,
        });
    }
    let mut dots = Vec::new();
    for (net_idx, net) in layout.nets.iter().enumerate() {
        if net.members.len() < 2 {
            continue;
        }
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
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
                    net: net_idx,
                    x: lane0 + l.lane as f32 * LANE_GAP,
                    y: ry,
                    selected: false,
                    dimmed: false,
                });
            }
        }
    }
    let selected_focus_row =
        selected_focus_key.and_then(|key| rows.iter().position(|row| row.key == key));
    let hover_focus_row =
        hover_focus_key.and_then(|key| rows.iter().position(|row| row.key == key));
    apply_qmodel_focus(
        doc,
        &mut rows,
        &mut links,
        &mut dots,
        selected_focus_row,
        hover_focus_row,
    );
    (rows, links, dots, content_w, content_h, selected_row)
}

fn q_direct_parent(doc: &qxml::Doc, rows: &[QRowVis], idx: usize) -> Option<usize> {
    let row = &rows[idx];
    if row.kind == QRowKind::State {
        return row.tparent_row;
    }
    let xml_parent = doc.nodes.get(row.node).and_then(|node| node.parent)?;
    rows.iter()
        .position(|candidate| candidate.node == xml_parent)
}

#[derive(Default)]
struct FocusScope {
    all: bool,
    rows: HashSet<usize>,
    links: HashSet<usize>,
}

fn q_focus_scope(
    doc: &qxml::Doc,
    rows: &[QRowVis],
    links: &[QLinkVis],
    focus_row: usize,
) -> FocusScope {
    let mut scope = FocusScope::default();
    if rows[focus_row].kind == QRowKind::Statechart {
        scope.all = true;
        return scope;
    }
    scope.rows.insert(focus_row);
    let selected_kind = rows[focus_row].kind;
    let focus_target = if matches!(selected_kind, QRowKind::Entry | QRowKind::Exit) {
        q_direct_parent(doc, rows, focus_row).unwrap_or(focus_row)
    } else {
        focus_row
    };
    if focus_target != focus_row {
        scope.rows.insert(focus_target);
    }
    let focus_kind = rows[focus_target].kind;
    if matches!(
        focus_kind,
        QRowKind::Tran | QRowKind::Initial | QRowKind::History | QRowKind::Branch
    ) {
        for (i, link) in links.iter().enumerate() {
            let incident = link.row == focus_target
                || link.target_row == focus_target
                || link.source_row == Some(focus_target);
            if incident {
                scope.links.insert(i);
                scope.rows.insert(link.row);
                scope.rows.insert(link.target_row);
                if let Some(source) = link.source_row {
                    scope.rows.insert(source);
                }
            }
        }
    } else {
        // Highlight the focused hierarchy node and all its immediate child
        // rows (without recursing), plus transition links owned by those
        // immediate children regardless of their element kind.
        let level_one: HashSet<usize> = (0..rows.len())
            .filter(|&i| i != focus_target && q_direct_parent(doc, rows, i) == Some(focus_target))
            .collect();
        scope.rows.extend(level_one.iter().copied());
        // Only lines owned by a direct child row are part of this level.
        // A child state's initial/transition rows are one level deeper and
        // must stay dimmed when its parent state is focused.
        for (i, link) in links.iter().enumerate() {
            if level_one.contains(&link.row) {
                scope.links.insert(i);
            }
        }
    }
    scope
}

fn apply_qmodel_focus(
    doc: &qxml::Doc,
    rows: &mut [QRowVis],
    links: &mut [QLinkVis],
    dots: &mut [DotVis],
    selected_focus_row: Option<usize>,
    hover_focus_row: Option<usize>,
) {
    let scopes: Vec<FocusScope> = [selected_focus_row, hover_focus_row]
        .into_iter()
        .flatten()
        .filter(|&row| row < rows.len())
        .map(|row| q_focus_scope(doc, rows, links, row))
        .collect();

    if scopes.is_empty() || scopes.iter().any(|scope| scope.all) {
        for row in rows {
            row.dimmed = false;
        }
        for link in links {
            link.focused = false;
            link.dimmed = false;
        }
        for dot in dots {
            dot.selected = false;
            dot.dimmed = false;
        }
        return;
    }

    let mut focus_rows = HashSet::new();
    let mut focus_links = HashSet::new();
    for scope in scopes {
        focus_rows.extend(scope.rows);
        focus_links.extend(scope.links);
    }

    let mut focus_nets = HashSet::new();
    for (i, link) in links.iter_mut().enumerate() {
        link.focused = focus_links.contains(&i);
        link.dimmed = !link.focused;
        if link.focused {
            focus_nets.insert(link.net);
        }
    }
    for (i, row) in rows.iter_mut().enumerate() {
        row.dimmed = !focus_rows.contains(&i);
    }
    for dot in dots {
        dot.selected = focus_nets.contains(&dot.net);
        dot.dimmed = !dot.selected;
    }
}

fn link_hit_box(
    id: String,
    x: f32,
    y1: f32,
    y2: f32,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let top = y1.min(y2) - 4.0;
    let height = (y1 - y2).abs() + 8.0;
    div()
        .id(ElementId::Name(id.into()))
        .absolute()
        .left(px(x - 6.0))
        .top(px(top))
        .w(px(12.0))
        .h(px(height.max(12.0)))
        .cursor_pointer()
        .on_click(on_click)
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
        if r.kind == QRowKind::Statechart {
            let icon_color = dim_color_at(
                if r.selected {
                    focus_color()
                } else {
                    state_rail_color()
                },
                r.dimmed,
                DIM_STRUCTURE,
            );
            inner = inner.child(
                div()
                    .absolute()
                    .left(px(r.x + 4.0))
                    .top(px(r.y - ROW / 2.0))
                    .w(px(14.0))
                    .h(px(ROW))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(icon_color)
                    .child("◈"),
            );
        }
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
            let label_dim = if r.dimmed {
                q_row_dim_opacity(r.kind)
            } else {
                1.0
            };
            let mut sp = div()
                .text_size(px(FONT_SIZE))
                .text_color(part_color(part.style, r.selected, r.orphan, label_dim))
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
            let color = dim_color_at(
                if r.selected {
                    focus_color()
                } else {
                    dependency_color()
                },
                r.dimmed,
                DIM_TRANSITION,
            );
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
        let label = match l.hist_type.as_deref() {
            Some("deep") => "H*",
            Some(_) => "H",
            None => "?",
        };
        let color = dim_color_at(
            if l.focused {
                focus_color()
            } else {
                dependency_color()
            },
            l.dimmed,
            DIM_TRANSITION,
        );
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
    for (row_index, r) in rows.iter().enumerate() {
        let key = r.key.clone();
        let hover_key = r.key.clone();
        let hover_token = row_index;
        let hoverable = q_row_hoverable(r.kind);
        let menu_kind = ElementMenuKind::from_qrow(r.kind);
        let mut hit = row_hit_overlay(
            &r.key,
            r.y,
            content_w,
            r.selected,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select_key(key.clone(), cx);
                cx.stop_propagation();
            }),
        );
        if hoverable {
            hit = hit.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_key.clone(), cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }));
        }
        inner =
            inner.child(hit.context_menu(move |menu, _, _| element_menu::build(menu, menu_kind)));
    }
    for (i, l) in links.iter().enumerate() {
        let key = l.row_key.clone();
        let hover_key = l.row_key.clone();
        let hover_token = rows.len() + i;
        let menu_kind = ElementMenuKind::from_qrow(rows[l.row].kind);
        inner = inner.child(
            link_hit_box(
                format!("render-qlink-{i}"),
                l.x,
                l.row_y,
                l.target_y,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_key(key.clone(), cx);
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_key.clone(), cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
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
    selected_focus_key: Option<&str>,
    hover_focus_key: Option<&str>,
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
            dimmed: false,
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
            row_key: rows[l.source_row].key.clone(),
            source_row: l.source_row,
            target_row: l.target_row,
            x: lane0 + l.lane as f32 * LANE_GAP,
            start_x: rows[l.source_row].label_end + 6.0,
            source_y: rows[l.source_row].y,
            target_y: rows[l.target_row].y,
            kind: l.kind,
            focused: false,
            dimmed: false,
        });
    }
    let selected_focus_row =
        selected_focus_key.and_then(|key| rows.iter().position(|row| row.key == key));
    let hover_focus_row =
        hover_focus_key.and_then(|key| rows.iter().position(|row| row.key == key));
    apply_umodel_focus(&mut rows, &mut links, selected_focus_row, hover_focus_row);
    (rows, links, content_w, content_h, selected_row)
}

fn u_focus_scope(rows: &[URowVis], links: &[ULinkVis], focus_row: usize) -> FocusScope {
    let mut scope = FocusScope::default();
    let selected_kind = rows[focus_row].kind;
    if rows[focus_row].parent_row.is_none()
        && !selected_kind.is_relation()
        && !selected_kind.is_member()
    {
        scope.all = true;
        return scope;
    }
    scope.rows.insert(focus_row);
    if selected_kind.is_relation() {
        for (i, link) in links.iter().enumerate() {
            let source_element = rows[link.source_row].parent_row;
            let incident = link.source_row == focus_row
                || source_element == Some(focus_row)
                || link.target_row == focus_row;
            if incident {
                scope.links.insert(i);
                scope.rows.insert(link.source_row);
                scope.rows.insert(link.target_row);
                if let Some(source_element) = source_element {
                    scope.rows.insert(source_element);
                }
            }
        }
    } else {
        // Highlight the focused element and its immediate child rows. A
        // relation row is a child of its source element, so only direct child
        // relation rows are in this level; relations under child elements are
        // one level deeper and stay dimmed.
        let level_one: HashSet<usize> = rows
            .iter()
            .enumerate()
            .filter(|&(i, row)| i != focus_row && row.parent_row == Some(focus_row))
            .map(|(i, _)| i)
            .collect();
        scope.rows.extend(level_one.iter().copied());
        for (i, link) in links.iter().enumerate() {
            if level_one.contains(&link.source_row) {
                scope.links.insert(i);
            }
        }
    }
    scope
}

fn apply_umodel_focus(
    rows: &mut [URowVis],
    links: &mut [ULinkVis],
    selected_focus_row: Option<usize>,
    hover_focus_row: Option<usize>,
) {
    let scopes: Vec<FocusScope> = [selected_focus_row, hover_focus_row]
        .into_iter()
        .flatten()
        .filter(|&row| row < rows.len())
        .map(|row| u_focus_scope(rows, links, row))
        .collect();

    if scopes.is_empty() || scopes.iter().any(|scope| scope.all) {
        for row in rows {
            row.dimmed = false;
        }
        for link in links {
            link.focused = false;
            link.dimmed = false;
        }
        return;
    }

    let mut focus_rows = HashSet::new();
    let mut focus_links = HashSet::new();
    for scope in scopes {
        focus_rows.extend(scope.rows);
        focus_links.extend(scope.links);
    }

    for (i, link) in links.iter_mut().enumerate() {
        link.focused = focus_links.contains(&i);
        link.dimmed = !link.focused;
    }
    for (i, row) in rows.iter_mut().enumerate() {
        row.dimmed = !focus_rows.contains(&i);
    }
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
        let dim_opacity = if r.dimmed {
            u_row_dim_opacity(r.kind)
        } else {
            1.0
        };
        let name_color = if r.selected {
            selected_text_color()
        } else {
            text_color()
        }
        .opacity(dim_opacity);
        let meta_color = detail_color().opacity(dim_opacity);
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
    for (row_index, r) in rows.iter().enumerate() {
        let key = r.key.clone();
        let hover_key = r.key.clone();
        let hover_token = row_index;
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
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_key.clone(), cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
            .context_menu(move |menu, _, _| element_menu::build(menu, menu_kind)),
        );
    }
    for (i, l) in links.iter().enumerate() {
        let key = l.row_key.clone();
        let hover_key = l.row_key.clone();
        let hover_token = rows.len() + i;
        let menu_kind = ElementMenuKind::from_urow(rows[l.source_row].kind);
        inner = inner.child(
            link_hit_box(
                format!("render-ulink-{i}"),
                l.x,
                l.source_y,
                l.target_y,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_key(key.clone(), cx);
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_key.clone(), cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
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
                let selected_for_view =
                    self.selected_key.as_deref().or(Some(selected_key.as_str()));
                let selected_focus_key = self.focus_active.then_some(selected_for_view).flatten();
                let hover_focus_key = self.focus.hovered_key();
                let (rows, links, dots, content_w, content_h, selected_row) = q_layout_rows(
                    &doc,
                    &layout,
                    selected_for_view.unwrap_or(""),
                    selected_focus_key,
                    hover_focus_key,
                    window,
                );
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
                let selected_for_view =
                    self.selected_key.as_deref().or(Some(selected_key.as_str()));
                let selected_focus_key = self.focus_active.then_some(selected_for_view).flatten();
                let hover_focus_key = self.focus.hovered_key();
                let (rows, links, content_w, content_h, selected_row) = u_layout_rows(
                    &layout,
                    selected_for_view.unwrap_or(""),
                    selected_focus_key,
                    hover_focus_key,
                    window,
                );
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

#[cfg(test)]
mod tests {
    use super::{QLinkVis, QRowVis, apply_qmodel_focus};
    use qmodel_core::layout::RowKind as QRowKind;
    use qmodel_core::xml as qxml;

    fn q_row(node: usize, kind: QRowKind, tparent_row: Option<usize>) -> QRowVis {
        QRowVis {
            node,
            y: 0.0,
            x: 0.0,
            key: format!("n{node}"),
            text_x: 0.0,
            label_end: 0.0,
            kind,
            can_fold: false,
            folded: false,
            has_choice: false,
            parent_row: None,
            tparent_row,
            internal: false,
            unresolved: false,
            selected: false,
            dimmed: false,
            orphan: false,
            history_label: None,
            parts: Vec::new(),
        }
    }

    fn q_link(row: usize, source_row: Option<usize>, target_row: usize, net: usize) -> QLinkVis {
        QLinkVis {
            row,
            row_key: format!("n{row}"),
            source_row,
            target_row,
            net,
            x: 0.0,
            row_y: 0.0,
            target_y: 0.0,
            via_history: false,
            hist_type: None,
            focused: false,
            dimmed: false,
        }
    }

    fn child_node(doc: &qxml::Doc, parent: usize, tag: &str) -> usize {
        doc.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&i| doc.nodes[i].tag == tag)
            .unwrap()
    }

    fn named_node(doc: &qxml::Doc, tag: &str, name: &str) -> usize {
        doc.nodes
            .iter()
            .position(|n| n.tag == tag && n.attrs.iter().any(|(k, v)| k == "name" && v == name))
            .unwrap()
    }

    #[test]
    fn parent_state_focus_stays_on_direct_child_rows_and_lines() {
        let text = r#"<model format="qmodel-1" framework="qpc">
  <package name="P">
    <class name="C">
      <statechart evt="E">
        <state name="parent">
          <initial target="child"/>
          <tran trig="P" target="idle"/>
        </state>
        <state name="child" super="parent">
          <initial target="idle"/>
          <tran trig="C" target="idle"/>
        </state>
        <state name="idle"/>
      </statechart>
    </class>
  </package>
</model>"#;
        let doc = qxml::parse(text).unwrap();
        let parent = named_node(&doc, "state", "parent");
        let child = named_node(&doc, "state", "child");
        let parent_init = child_node(&doc, parent, "initial");
        let child_init = child_node(&doc, child, "initial");

        // Row 0 = parent state, 1 = parent initial, 2 = child state,
        // 3 = child initial. The child init row is one level below the
        // parent's direct children and must stay dimmed.
        let mut rows = vec![
            q_row(parent, QRowKind::State, None),
            q_row(parent_init, QRowKind::Initial, None),
            q_row(child, QRowKind::State, Some(0)),
            q_row(child_init, QRowKind::Initial, None),
        ];
        let mut links = vec![q_link(1, Some(0), 2, 0), q_link(3, Some(2), 0, 1)];

        apply_qmodel_focus(&doc, &mut rows, &mut links, &mut [], Some(0), None);

        assert!(!rows[0].dimmed);
        assert!(!rows[1].dimmed);
        assert!(!rows[2].dimmed);
        assert!(rows[3].dimmed);
        assert!(links[0].focused);
        assert!(!links[1].focused);
        assert!(links[1].dimmed);
    }

    #[test]
    fn selected_focus_and_hover_focus_union_without_cancelling_each_other() {
        let text = r#"<model format="qmodel-1" framework="qpc">
  <package name="P">
    <class name="C">
      <statechart evt="E">
        <state name="parent">
          <initial target="child"/>
          <tran trig="P" target="idle"/>
        </state>
        <state name="child" super="parent">
          <initial target="idle"/>
          <tran trig="C" target="idle"/>
        </state>
        <state name="idle"/>
      </statechart>
    </class>
  </package>
</model>"#;
        let doc = qxml::parse(text).unwrap();
        let parent = named_node(&doc, "state", "parent");
        let child = named_node(&doc, "state", "child");
        let parent_init = child_node(&doc, parent, "initial");
        let child_init = child_node(&doc, child, "initial");

        let mut rows = vec![
            q_row(parent, QRowKind::State, None),
            q_row(parent_init, QRowKind::Initial, None),
            q_row(child, QRowKind::State, Some(0)),
            q_row(child_init, QRowKind::Initial, None),
        ];
        let mut links = vec![q_link(1, Some(0), 2, 0), q_link(3, Some(2), 0, 1)];

        // Selected row 0 (persistent A) and hovered row 2 (transient B) both
        // contribute their one-level scopes; A is not cancelled by B.
        apply_qmodel_focus(&doc, &mut rows, &mut links, &mut [], Some(0), Some(2));

        assert!(!rows[0].dimmed);
        assert!(!rows[1].dimmed);
        assert!(!rows[2].dimmed);
        assert!(!rows[3].dimmed);
        assert!(links[0].focused);
        assert!(links[1].focused);
    }
}
