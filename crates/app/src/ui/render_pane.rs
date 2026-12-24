use std::collections::HashSet;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::*;
use qmodel_core::xml as qxml;

use crate::ui::app_state::AppState;
use crate::application::contracts::{
    Command, NodeId, RenderProjection, SelectionOrigin, WindowId,
};
use crate::application::model_core::{DiagnosticSeverity, ModelDiagnostic};
use crate::application::model_layout::{
    InterfaceRole, PartStyle, QModelLayout as QLayout, QModelPart, QModelRowKind as QRowKind,
    RelKind, UModelLayout as ULayout, UModelRowKind as URowKind,
};
use crate::ui::element_menu::{self, ElementMenuAction, ElementMenuKind};
use crate::ui::render_common::{
    self, DIM_ENTRY_EXIT, DIM_STRUCTURE, DIM_TRANSITION, FONT_SIZE, HISTORY_MARKER_RADIUS, INDENT,
    LANE_GAP, MARGIN, ROW, circle_paint, dependency_color, detail_color, dot_radius, focus_color,
    fold_color, fold_hit_overlay, fold_tri, guide_color, guide_width, history_radius,
    hollow_border_width, interface_color, line_stroke, link_metrics, measure_line, orphan_color,
    paint_arrow_head, paint_row_selection, poly_fill, polyline_stroke, rail_width, realize_color,
    rect_fill, rounded_polyline_stroke, row_hit_overlay, selected_text_color, state_rail_color,
    text_color,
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

fn q_label_dimmed(kind: QRowKind, dimmed: bool) -> bool {
    dimmed && !matches!(kind, QRowKind::State | QRowKind::Statechart)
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

fn u_label_dimmed(kind: URowKind, dimmed: bool) -> bool {
    dimmed
        && !matches!(
            kind,
            URowKind::Package | URowKind::Subsystem | URowKind::Component | URowKind::Interface
        )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderPaneEvent {
    FocusInspectorField { node: NodeId, field: String },
}

pub struct RenderPane {
    app: Entity<AppState>,
    window_id: WindowId,
    focus: RenderFocus,
    folded: HashSet<NodeId>,
    _observe_app: Subscription,
}

impl EventEmitter<RenderPaneEvent> for RenderPane {}

impl RenderPane {
    pub fn new(app: Entity<AppState>, window_id: WindowId, cx: &mut Context<Self>) -> Self {
        let observe_app = cx.observe(&app, |this, _app, cx| {
            this.focus.clear_hover();
            cx.notify();
        });
        Self {
            app,
            window_id,
            focus: RenderFocus::new(),
            folded: HashSet::new(),
            _observe_app: observe_app,
        }
    }

    fn enter_hovered(&mut self, token: usize, node: NodeId, cx: &mut Context<Self>) {
        if self.focus.enter_hovered(token, node) {
            cx.notify();
        }
    }

    fn leave_hovered(&mut self, token: usize, cx: &mut Context<Self>) {
        if self.focus.leave_hovered(token) {
            cx.notify();
        }
    }

    fn select_node(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.focus.clear_hover();
        let _ = self.app.update(cx, |app, cx| {
            app.dispatch(
                Command::SelectNode {
                    node,
                    origin: SelectionOrigin::Render,
                },
                cx,
            )
        });
        cx.notify();
    }

    fn focus_inspector_field(
        &mut self,
        node: NodeId,
        field: &'static str,
        cx: &mut Context<Self>,
    ) {
        cx.emit(RenderPaneEvent::FocusInspectorField {
            node,
            field: field.to_string(),
        });
    }

    fn toggle_fold(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if !self.folded.remove(&node) {
            self.folded.insert(node);
        }
        cx.notify();
    }
}

fn dispatch_menu_action(
    app: &Entity<AppState>,
    node: NodeId,
    action: ElementMenuAction,
    cx: &mut App,
) {
    let command = match action {
        ElementMenuAction::Execute(action) => Command::ApplyElementAction { node, action },
        ElementMenuAction::AddChoiceBranchIfElse => Command::AddChoiceBranch {
            node,
            else_branch: false,
        },
        ElementMenuAction::AddChoiceBranchElse => Command::AddChoiceBranch {
            node,
            else_branch: true,
        },
        ElementMenuAction::RenamePath => return,
    };
    let _ = app.update(cx, |app, cx| app.dispatch(command, cx));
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
    id: NodeId,
    select_id: NodeId,
    focus_field: Option<&'static str>,
    y: f32,
    x: f32,
    text_x: f32,
    label_end: f32,
    kind: QRowKind,
    can_fold: bool,
    folded: bool,
    has_choice: bool,
    parent_row: Option<usize>,
    tparent_row: Option<usize>,
    internal: bool,
    choice_internal: bool,
    else_available: bool,
    unresolved: bool,
    selected: bool,
    dimmed: bool,
    orphan: bool,
    error: bool,
    history_label: Option<String>,
    parts: Vec<QModelPart>,
}

#[derive(Clone)]
struct QLinkVis {
    row: usize,
    x: f32,
    row_y: f32,
    target_y: f32,
    via_history: bool,
    hist_type: Option<String>,
    focused: bool,
    dimmed: bool,
    error: bool,
}

#[derive(Clone)]
struct DotVis {
    link: usize,
    x: f32,
    y: f32,
    selected: bool,
    dimmed: bool,
}

fn dashed_line_stroke(
    window: &mut Window,
    o: Point<Pixels>,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    w: f32,
    color: Rgba,
) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 {
        return;
    }
    let dash = 5.0;
    let gap = 4.0;
    let mut pos = 0.0;
    while pos < len {
        let end = (pos + dash).min(len);
        let t0 = pos / len;
        let t1 = end / len;
        line_stroke(
            window,
            o,
            x1 + dx * t0,
            y1 + dy * t0,
            x1 + dx * t1,
            y1 + dy * t1,
            w,
            color,
        );
        pos += dash + gap;
    }
}

fn is_q_transition_row(kind: QRowKind) -> bool {
    matches!(
        kind,
        QRowKind::Initial | QRowKind::History | QRowKind::Tran | QRowKind::Branch
    )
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
    error_color: Rgba,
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
        let tc = if r.error {
            error_color
        } else {
            dim_color_at(if r.selected { focus } else { blue }, r.dimmed, row_dim)
        };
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
                if !r.error && (r.internal || r.unresolved) {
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

    for (ri, r) in rows.iter().enumerate() {
        if !r.error
            || !is_q_transition_row(r.kind)
            || links.iter().any(|link| link.row == ri)
        {
            continue;
        }
        let start = if matches!(r.kind, QRowKind::Initial | QRowKind::History) {
            r.text_x
        } else {
            r.label_end + 6.0
        };
        dashed_line_stroke(
            window,
            o,
            start,
            r.y,
            start + 44.0,
            r.y,
            link_metrics(r.selected).line_width,
            error_color,
        );
    }

    // A background-colored halo under each lane leaves clean gaps at crossings.
    for l in links {
        if l.error {
            continue;
        }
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
            if l.focused != focused_pass || l.error {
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
            if l.via_history {
                let radius = history_radius(l.focused);
                let tip = l.target_y - dir * radius;
                let base = tip - dir * alen;
                rounded_polyline_stroke(
                    window,
                    o,
                    &[(start_x, l.row_y), (l.x, l.row_y), (l.x, base)],
                    w,
                    color,
                );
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
                rounded_polyline_stroke(
                    window,
                    o,
                    &[(start_x, l.row_y), (l.x, l.row_y), (l.x, base)],
                    w,
                    color,
                );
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

    for l in links.iter().filter(|link| link.error) {
        let r = &rows[l.row];
        let metrics = link_metrics(r.selected || l.focused);
        let w = metrics.line_width;
        dashed_line_stroke(
            window,
            o,
            r.label_end + 6.0,
            l.row_y,
            l.x,
            l.row_y,
            w,
            error_color,
        );
        dashed_line_stroke(
            window,
            o,
            l.x,
            l.row_y,
            l.x,
            l.target_y,
            w,
            error_color,
        );
    }

    for d in dots {
        let color = if links.get(d.link).map(|l| l.error).unwrap_or(false) {
            error_color
        } else {
            dim_color_at(
                if d.selected { focus } else { blue },
                d.dimmed,
                DIM_TRANSITION,
            )
        };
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
    id: NodeId,
    y: f32,
    x: f32,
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
) {
    match role {
        InterfaceRole::Provides => circle_paint(window, o, x, y, r, color, 0.0, color),
        InterfaceRole::Requires => {
            let bw = hollow_border_width(selected);
            let cx = x + r * 0.5;
            let k = r * 0.552_284_8;
            let mut path = PathBuilder::stroke(px(bw));
            path.move_to(point(o.x + px(cx), o.y + px(y - r)));
            path.cubic_bezier_to(
                point(o.x + px(cx - r), o.y + px(y)),
                point(o.x + px(cx - k), o.y + px(y - r)),
                point(o.x + px(cx - r), o.y + px(y - k)),
            );
            path.cubic_bezier_to(
                point(o.x + px(cx), o.y + px(y + r)),
                point(o.x + px(cx - r), o.y + px(y + k)),
                point(o.x + px(cx - k), o.y + px(y + r)),
            );
            if let Ok(p) = path.build() {
                window.paint_path(p, color);
            }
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
            rounded_polyline_stroke(
                window,
                o,
                &[(l.start_x, l.source_y), (l.x, l.source_y), (l.x, base)],
                w,
                tc,
            );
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

fn q_error_lines(diagnostics: &[ModelDiagnostic]) -> HashSet<usize> {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map(|diagnostic| diagnostic.line)
        .collect()
}

fn q_layout_rows(
    doc: &qxml::Doc,
    layout: &QLayout,
    node_ids: &[NodeId],
    selected: Option<NodeId>,
    hover_focus: Option<NodeId>,
    diagnostics: &[ModelDiagnostic],
    window: &Window,
) -> (
    Vec<QRowVis>,
    Vec<QLinkVis>,
    Vec<DotVis>,
    f32,
    f32,
    Option<usize>,
) {
    let error_lines = q_error_lines(diagnostics);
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
        let id = node_ids[r.node];
        let (select_id, focus_field) = match r.kind {
            QRowKind::Entry => (
                doc.nodes[r.node]
                    .parent
                    .map(|parent| node_ids[parent])
                    .unwrap_or(id),
                Some("Entry"),
            ),
            QRowKind::Exit => (
                doc.nodes[r.node]
                    .parent
                    .map(|parent| node_ids[parent])
                    .unwrap_or(id),
                Some("Exit"),
            ),
            _ => (id, None),
        };
        let row_selected = selected == Some(id);
        if row_selected {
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
        let is_choice_row = matches!(r.kind, QRowKind::Tran | QRowKind::Branch);
        let choice_internal = is_choice_row && qxml::attr(doc, r.node, "target").is_none();
        let has_choice_child = doc.nodes[r.node]
            .children
            .iter()
            .any(|&child| doc.nodes[child].tag == "choice");
        let has_else_child = doc.nodes[r.node]
            .children
            .iter()
            .any(|&child| doc.nodes[child].tag == "else");
        rows.push(QRowVis {
            node: r.node,
            id,
            select_id,
            focus_field,
            y: MARGIN + 10.0 + i as f32 * ROW,
            x,
            text_x,
            label_end,
            kind: r.kind,
            can_fold: r.can_fold,
            folded: r.folded,
            has_choice: r.has_choice,
            parent_row: r.parent_row,
            tparent_row: r.tparent_row,
            internal: r.internal,
            choice_internal,
            else_available: choice_internal && has_choice_child && !has_else_child,
            unresolved: r.unresolved,
            selected: row_selected,
            dimmed: false,
            orphan: r.orphan,
            error: error_lines.contains(&doc.nodes[r.node].line),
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
    let mut layout_link_to_vis: Vec<Option<usize>> = vec![None; layout.links.len()];
    for (layout_link_idx, l) in layout.links.iter().enumerate() {
        if l.row >= rows.len() || l.target_row >= rows.len() {
            continue;
        }
        let vis_idx = links.len();
        layout_link_to_vis[layout_link_idx] = Some(vis_idx);
        links.push(QLinkVis {
            row: l.row,
            x: lane0 + l.lane as f32 * LANE_GAP,
            row_y: rows[l.row].y,
            target_y: rows[l.target_row].y,
            via_history: l.via_history,
            hist_type: l.hist_type.clone(),
            focused: false,
            dimmed: false,
            error: rows[l.row].error,
        });
    }
    let mut dots = Vec::new();
    for net in &layout.nets {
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
            let Some(link) = layout_link_to_vis.get(li).copied().flatten() else {
                continue;
            };
            let ry = rows[l.row].y;
            if ry > lo && ry < hi {
                dots.push(DotVis {
                    link,
                    x: lane0 + l.lane as f32 * LANE_GAP,
                    y: ry,
                    selected: false,
                    dimmed: false,
                });
            }
        }
    }
    let selected_focus_row =
        selected.and_then(|node| rows.iter().position(|row| row.id == node));
    let hover_focus_row =
        hover_focus.and_then(|node| rows.iter().position(|row| row.id == node));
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

fn q_link_in_focus_scope(
    rows: &[QRowVis],
    mut row: usize,
    focus_row: usize,
    level_one: &HashSet<usize>,
) -> bool {
    loop {
        if row == focus_row || level_one.contains(&row) {
            return true;
        }
        if rows[row].kind != QRowKind::Branch {
            return false;
        }
        let Some(parent) = rows[row].parent_row else {
            return false;
        };
        row = parent;
    }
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
    // Every non-root row uses the same hierarchy rule regardless of its
    // element kind: focus the row, its immediate child rows, and the
    // transition lines owned by those rows (including branch chains below
    // a focused/direct-child transition).
    scope.rows.insert(focus_row);
    let level_one: HashSet<usize> = (0..rows.len())
        .filter(|&i| i != focus_row && q_direct_parent(doc, rows, i) == Some(focus_row))
        .collect();
    scope.rows.extend(level_one.iter().copied());
    for (i, link) in links.iter().enumerate() {
        if q_link_in_focus_scope(rows, link.row, focus_row, &level_one) {
            scope.links.insert(i);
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

    for (i, link) in links.iter_mut().enumerate() {
        link.focused = focus_links.contains(&i);
        link.dimmed = !link.focused;
    }
    for (i, row) in rows.iter_mut().enumerate() {
        row.dimmed = !focus_rows.contains(&i);
    }
    for dot in dots {
        dot.selected = focus_links.contains(&dot.link);
        dot.dimmed = !dot.selected;
    }
}

fn q_row_menu_kind(row: &QRowVis) -> ElementMenuKind {
    match row.kind {
        QRowKind::Tran if row.choice_internal => ElementMenuKind::QModelTransition {
            else_enabled: row.else_available,
        },
        QRowKind::Tran => ElementMenuKind::QModelTransitionExternal,
        QRowKind::Branch if row.choice_internal => ElementMenuKind::QModelBranch {
            else_enabled: row.else_available,
        },
        QRowKind::Branch => ElementMenuKind::QModelBranchExternal,
        kind => ElementMenuKind::from_qrow(kind),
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
    app: Entity<AppState>,
    render_bg: Rgba,
    error_color: Rgba,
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
            error_color,
        );
    });
    let mut inner = render_common::diagram_base(content_w, content_h, canvas_el);
    for r in rows {
        if r.kind == QRowKind::Statechart {
            let icon_color = if r.error {
                error_color
            } else {
                dim_color_at(
                    if r.selected {
                        focus_color()
                    } else {
                        state_rail_color()
                    },
                    q_label_dimmed(r.kind, r.dimmed),
                    DIM_STRUCTURE,
                )
            };
            let icon_slot = 14.0;
            // The state hierarchy guide for top-level states is drawn at
            // x = row.x + 4. Center the statechart glyph on that guide.
            inner = inner.child(
                div()
                    .absolute()
                    .left(px(r.x + 4.0 - icon_slot / 2.0))
                    .top(px(r.y - ROW / 2.0))
                    .w(px(icon_slot))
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
            let label_dim = if q_label_dimmed(r.kind, r.dimmed) {
                q_row_dim_opacity(r.kind)
            } else {
                1.0
            };
            let mut sp = div()
                .text_size(px(FONT_SIZE))
                .text_color(if r.error {
                    error_color
                } else {
                    part_color(part.style, r.selected, r.orphan, label_dim)
                })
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
            let color = if r.error {
                error_color
            } else {
                dim_color_at(
                    if r.selected {
                        focus_color()
                    } else {
                        dependency_color()
                    },
                    r.dimmed,
                    DIM_TRANSITION,
                )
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
        let label = match l.hist_type.as_deref() {
            Some("deep") => "H*",
            Some(_) => "H",
            None => "?",
        };
        let color = if l.error {
            error_color
        } else {
            dim_color_at(
                if l.focused {
                    focus_color()
                } else {
                    dependency_color()
                },
                l.dimmed,
                DIM_TRANSITION,
            )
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
    for (row_index, r) in rows.iter().enumerate() {
        let node = r.id;
        let select_id = r.select_id;
        let focus_field = r.focus_field;
        let hover_node = r.id;
        let hover_token = row_index;
        let hoverable = q_row_hoverable(r.kind);
        let menu_kind = q_row_menu_kind(r);
        let hit_id = r.id.0.to_string();
        let mut hit = row_hit_overlay(
            &hit_id,
            r.y,
            content_w,
            r.selected,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select_node(select_id, cx);
                if let Some(field) = focus_field {
                    this.focus_inspector_field(select_id, field, cx);
                }
                cx.stop_propagation();
            }),
        );
        if hoverable {
            hit = hit.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_node, cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }));
        }
        if matches!(
            r.kind,
            QRowKind::Statechart | QRowKind::Entry | QRowKind::Exit
        ) {
            inner = inner.child(hit);
        } else {
            let menu_app = app.clone();
            inner = inner.child(hit.context_menu(move |menu, _, _| {
                let menu_app = menu_app.clone();
                element_menu::build_with(menu, menu_kind, move |action, _, cx| {
                    dispatch_menu_action(&menu_app, node, action, cx);
                })
            }));
        }
    }
    for (i, l) in links.iter().enumerate() {
        let node = rows[l.row].id;
        let hover_node = rows[l.row].id;
        let hover_token = rows.len() + i;
        let menu_kind = q_row_menu_kind(&rows[l.row]);
        let menu_app = app.clone();
        inner = inner.child(
            link_hit_box(
                format!("render-qlink-{i}"),
                l.x,
                l.row_y,
                l.target_y,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_node(node, cx);
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_node, cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
            .context_menu(move |menu, _, _| {
                let menu_app = menu_app.clone();
                element_menu::build_with(menu, menu_kind, move |action, _, cx| {
                    dispatch_menu_action(&menu_app, node, action, cx);
                })
            }),
        );
    }
    for r in rows.iter().filter(|r| r.can_fold) {
        let node = r.id;
        let fold_id = r.id.0.to_string();
        inner = inner.child(fold_hit_overlay(
            &fold_id,
            r.x,
            r.y,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_fold(node, cx);
                cx.stop_propagation();
            }),
        ));
    }
    inner
}

fn u_layout_rows(
    layout: &ULayout,
    node_ids: &[NodeId],
    selected: Option<NodeId>,
    hover_focus: Option<NodeId>,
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
        let id = node_ids[r.node];
        let row_selected = selected == Some(id);
        if row_selected {
            selected_row = Some(i);
        }
        rows.push(URowVis {
            id,
            y: MARGIN + 10.0 + i as f32 * ROW,
            x,
            text_x,
            label_end,
            kind: r.kind,
            role: r.role,
            parent_row: r.parent_row,
            can_fold: r.can_fold,
            folded: r.folded,
            selected: row_selected,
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
        selected.and_then(|node| rows.iter().position(|row| row.id == node));
    let hover_focus_row =
        hover_focus.and_then(|node| rows.iter().position(|row| row.id == node));
    apply_umodel_focus(&mut rows, &mut links, selected_focus_row, hover_focus_row);
    (rows, links, content_w, content_h, selected_row)
}

fn add_u_ancestor_chain(rows: &[URowVis], row: usize, scope: &mut HashSet<usize>) {
    let mut current = Some(row);
    while let Some(index) = current {
        scope.insert(index);
        current = rows[index].parent_row;
    }
}

fn u_focus_scope(rows: &[URowVis], links: &[ULinkVis], focus_row: usize) -> FocusScope {
    let mut scope = FocusScope::default();
    if rows[focus_row].parent_row.is_none() {
        scope.all = true;
        return scope;
    }
    // UML views keep the focused row and its ancestor chain, immediate child
    // rows, and relation lines owned by those rows; an owned relation also
    // brings its target endpoint and the target's ancestor chain into scope.
    add_u_ancestor_chain(rows, focus_row, &mut scope.rows);
    let level_one: HashSet<usize> = rows
        .iter()
        .enumerate()
        .filter(|&(i, row)| i != focus_row && row.parent_row == Some(focus_row))
        .map(|(i, _)| i)
        .collect();
    scope.rows.extend(level_one.iter().copied());
    for (i, link) in links.iter().enumerate() {
        if link.source_row == focus_row || level_one.contains(&link.source_row) {
            scope.links.insert(i);
            if link.target_row < rows.len() {
                add_u_ancestor_chain(rows, link.target_row, &mut scope.rows);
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
    app: Entity<AppState>,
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
        let dim_opacity = if u_label_dimmed(r.kind, r.dimmed) {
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
        let node = r.id;
        let hover_node = r.id;
        let hover_token = row_index;
        let menu_kind = ElementMenuKind::from_urow(r.kind);
        let hit_id = r.id.0.to_string();
        let menu_app = app.clone();
        inner = inner.child(
            row_hit_overlay(
                &hit_id,
                r.y,
                content_w,
                r.selected,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_node(node, cx);
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_node, cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
            .context_menu(move |menu, _, _| {
                let menu_app = menu_app.clone();
                element_menu::build_with(menu, menu_kind, move |action, _, cx| {
                    dispatch_menu_action(&menu_app, node, action, cx);
                })
            }),
        );
    }
    for (i, l) in links.iter().enumerate() {
        let node = rows[l.source_row].id;
        let hover_node = rows[l.source_row].id;
        let hover_token = rows.len() + i;
        let menu_kind = ElementMenuKind::from_urow(rows[l.source_row].kind);
        let menu_app = app.clone();
        inner = inner.child(
            link_hit_box(
                format!("render-ulink-{i}"),
                l.x,
                l.source_y,
                l.target_y,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_node(node, cx);
                    cx.stop_propagation();
                }),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter_hovered(hover_token, hover_node, cx);
                } else {
                    this.leave_hovered(hover_token, cx);
                }
            }))
            .context_menu(move |menu, _, _| {
                let menu_app = menu_app.clone();
                element_menu::build_with(menu, menu_kind, move |action, _, cx| {
                    dispatch_menu_action(&menu_app, node, action, cx);
                })
            }),
        );
    }
    for r in rows.iter().filter(|r| r.can_fold) {
        let node = r.id;
        let fold_id = r.id.0.to_string();
        inner = inner.child(fold_hit_overlay(
            &fold_id,
            r.x,
            r.y,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_fold(node, cx);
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
        let error_color: Rgba = theme.danger.into();
        let scroll = div()
            .id("render-pane-scroll")
            .size_full()
            .overflow_scroll()
            .bg(theme.background);

        let projection = self
            .app
            .read(cx)
            .render_projection(self.window_id, &self.folded);
        let hover = self.focus.hovered_node();

        match projection {
            RenderProjection::Text { text } => scroll.child(
                div()
                    .size_full()
                    .p_3()
                    .text_xs()
                    .text_color(theme.foreground)
                    .font_family(theme.mono_font_family.clone())
                    .child(text),
            ),
            RenderProjection::File { text, .. } => scroll.child(
                div()
                    .size_full()
                    .p_3()
                    .text_xs()
                    .text_color(theme.foreground)
                    .font_family(theme.mono_font_family.clone())
                    .child(text),
            ),
            RenderProjection::Statechart {
                doc,
                node_ids,
                selected,
                fallback,
                layout,
                diagnostics,
            } => {
                if layout.rows.is_empty() {
                    return scroll.child(
                        div()
                            .p_3()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(fallback),
                    );
                }
                let (rows, links, dots, content_w, content_h, selected_row) = q_layout_rows(
                    &doc,
                    &layout,
                    &node_ids,
                    selected,
                    hover,
                    &diagnostics,
                    window,
                );
                let inner = q_model_inner(
                    &rows,
                    &links,
                    &dots,
                    content_w,
                    content_h,
                    selected_row,
                    self.app.clone(),
                    render_bg,
                    error_color,
                    cx,
                );
                scroll.child(inner)
            }
            RenderProjection::UModelLayout {
                node_ids,
                selected,
                fallback,
                layout,
                ..
            } => {
                if layout.rows.is_empty() {
                    return scroll.child(
                        div()
                            .p_3()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(fallback),
                    );
                }
                let (rows, links, content_w, content_h, selected_row) = u_layout_rows(
                    &layout,
                    &node_ids,
                    selected,
                    hover,
                    window,
                );
                scroll.child(u_model_inner(
                    &rows,
                    &links,
                    content_w,
                    content_h,
                    selected_row,
                    self.app.clone(),
                    render_bg,
                    cx,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DotVis, QLinkVis, QRowVis, ULinkVis, URowVis, apply_qmodel_focus, apply_umodel_focus,
        q_error_lines, q_focus_scope, q_label_dimmed, q_row_menu_kind, u_focus_scope,
        u_label_dimmed,
    };
    use crate::application::contracts::NodeId;
    use crate::application::model_core::{DiagnosticSeverity, ModelDiagnostic};
    use crate::application::model_layout::{
        QModelRowKind as QRowKind, RelKind, UModelRowKind as URowKind,
    };
    use crate::ui::element_menu::ElementMenuKind;
    use qmodel_core::xml as qxml;

    fn q_row(node: usize, kind: QRowKind, tparent_row: Option<usize>) -> QRowVis {
        QRowVis {
            node,
            id: NodeId(node as u64),
            select_id: NodeId(node as u64),
            focus_field: None,
            y: 0.0,
            x: 0.0,
            text_x: 0.0,
            label_end: 0.0,
            kind,
            can_fold: false,
            folded: false,
            has_choice: false,
            parent_row: None,
            tparent_row,
            internal: false,
            choice_internal: false,
            else_available: false,
            unresolved: false,
            selected: false,
            dimmed: false,
            orphan: false,
            error: false,
            history_label: None,
            parts: Vec::new(),
        }
    }

    fn q_link(row: usize) -> QLinkVis {
        QLinkVis {
            row,
            x: 0.0,
            row_y: 0.0,
            target_y: 0.0,
            via_history: false,
            hist_type: None,
            focused: false,
            dimmed: false,
            error: false,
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
    fn transition_and_branch_menu_requires_internal_target() {
        let mut tran = q_row(0, QRowKind::Tran, None);
        assert_eq!(
            q_row_menu_kind(&tran),
            ElementMenuKind::QModelTransitionExternal
        );
        tran.choice_internal = true;
        assert_eq!(
            q_row_menu_kind(&tran),
            ElementMenuKind::QModelTransition {
                else_enabled: false
            }
        );
        tran.else_available = true;
        assert_eq!(
            q_row_menu_kind(&tran),
            ElementMenuKind::QModelTransition { else_enabled: true }
        );

        let mut branch = q_row(1, QRowKind::Branch, None);
        assert_eq!(
            q_row_menu_kind(&branch),
            ElementMenuKind::QModelBranchExternal
        );
        branch.choice_internal = true;
        assert_eq!(
            q_row_menu_kind(&branch),
            ElementMenuKind::QModelBranch {
                else_enabled: false
            }
        );
        branch.else_available = true;
        assert_eq!(
            q_row_menu_kind(&branch),
            ElementMenuKind::QModelBranch { else_enabled: true }
        );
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
        let mut links = vec![q_link(1), q_link(3)];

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
    fn qmodel_focus_keeps_state_labels_bright_while_other_rows_dim() {
        assert!(!q_label_dimmed(QRowKind::State, true));
        assert!(!q_label_dimmed(QRowKind::Statechart, true));
        assert!(q_label_dimmed(QRowKind::Tran, true));
        assert!(!q_label_dimmed(QRowKind::Tran, false));

        let text = r#"<model format="qmodel-1" framework="qpc">
  <package name="P">
    <class name="C">
      <statechart evt="E">
        <state name="parent">
          <initial target="child"/>
        </state>
        <state name="child" super="parent">
          <initial target="idle"/>
        </state>
        <state name="idle"/>
        <tran trig="X" target="idle"/>
      </statechart>
    </class>
  </package>
</model>"#;
        let doc = qxml::parse(text).unwrap();
        let parent = named_node(&doc, "state", "parent");
        let child = named_node(&doc, "state", "child");
        let idle = named_node(&doc, "state", "idle");
        let parent_init = child_node(&doc, parent, "initial");
        let child_init = child_node(&doc, child, "initial");
        let tran = node_with_attr(&doc, "tran", "trig", "X");

        let mut rows = vec![
            q_row(parent, QRowKind::State, None),
            q_row(parent_init, QRowKind::Initial, None),
            q_row(child, QRowKind::State, Some(0)),
            q_row(child_init, QRowKind::Initial, None),
            q_row(idle, QRowKind::State, None),
            q_row(tran, QRowKind::Tran, None),
        ];
        let mut links = Vec::new();

        apply_qmodel_focus(&doc, &mut rows, &mut links, &mut [], Some(0), None);

        assert!(rows[4].dimmed);
        assert!(
            !q_label_dimmed(rows[4].kind, rows[4].dimmed),
            "unrelated state label must stay full brightness"
        );
        assert!(rows[5].dimmed);
        assert!(
            q_label_dimmed(rows[5].kind, rows[5].dimmed),
            "unrelated transition label must still dim"
        );
    }

    #[test]
    fn shared_net_focus_highlights_only_owning_link_dots() {
        let text = r#"<model format="qmodel-1" framework="qpc">
  <package name="P">
    <class name="C">
      <statechart evt="E">
        <state name="parent">
          <initial target="child"/>
        </state>
        <state name="child" super="parent">
          <initial target="idle"/>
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
        let mut links = vec![q_link(1), q_link(3)];
        let mut dots = vec![
            DotVis {
                link: 0,
                x: 0.0,
                y: 0.0,
                selected: false,
                dimmed: false,
            },
            DotVis {
                link: 1,
                x: 0.0,
                y: 0.0,
                selected: false,
                dimmed: false,
            },
        ];

        apply_qmodel_focus(&doc, &mut rows, &mut links, &mut dots, Some(0), None);

        assert!(dots[0].selected);
        assert!(!dots[0].dimmed);
        assert!(!dots[1].selected);
        assert!(dots[1].dimmed);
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
        let mut links = vec![q_link(1), q_link(3)];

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

    fn node_with_attr(doc: &qxml::Doc, tag: &str, key: &str, value: &str) -> usize {
        doc.nodes
            .iter()
            .position(|n| n.tag == tag && n.attrs.iter().any(|(k, v)| k == key && v == value))
            .unwrap()
    }

    #[test]
    fn transition_focus_highlights_its_direct_children_by_hierarchy() {
        let text = r#"<model format="qmodel-1" framework="qpc">
  <package name="P">
    <class name="C">
      <statechart evt="E">
        <state name="pedsFlash">
          <tran trig="TIMEOUT">
            <choice>
              <guard>me->flashCtr != 0U</guard>
              <choice>
                <guard>Pelican_isFlashOn(me)</guard>
                <else target="idle"/>
              </choice>
              <else><action>flash();</action></else>
            </choice>
            <else target="idle"/>
          </tran>
        </state>
        <state name="idle"/>
      </statechart>
    </class>
  </package>
</model>"#;
        let doc = qxml::parse(text).unwrap();
        let timeout = node_with_attr(&doc, "tran", "trig", "TIMEOUT");
        let choice = child_node(&doc, timeout, "choice");
        let nested_choice = child_node(&doc, choice, "choice");
        let outer_else = doc.nodes[timeout]
            .children
            .iter()
            .copied()
            .find(|&i| doc.nodes[i].tag == "else")
            .unwrap();
        let inner_else = doc.nodes[choice]
            .children
            .iter()
            .copied()
            .find(|&i| doc.nodes[i].tag == "else")
            .unwrap();
        let idle = named_node(&doc, "state", "idle");

        let mut rows = vec![
            q_row(timeout, QRowKind::Tran, None),
            q_row(choice, QRowKind::Branch, None),
            q_row(nested_choice, QRowKind::Branch, None),
            q_row(outer_else, QRowKind::Branch, None),
            q_row(inner_else, QRowKind::Branch, None),
            q_row(idle, QRowKind::State, None),
        ];
        rows[1].parent_row = Some(0);
        rows[2].parent_row = Some(1);
        rows[3].parent_row = Some(0);
        rows[4].parent_row = Some(1);

        let links = vec![q_link(3), q_link(4)];
        let scope = q_focus_scope(&doc, &rows, &links, 0);

        assert!(scope.rows.contains(&0));
        assert!(
            scope.rows.contains(&1),
            "direct choice row must be highlighted"
        );
        assert!(
            scope.rows.contains(&3),
            "direct else row must be highlighted"
        );
        assert!(
            !scope.rows.contains(&2),
            "nested choice stays one level down"
        );
        assert!(!scope.rows.contains(&4), "nested else stays one level down");
        assert!(
            scope.links.contains(&0),
            "outer branch line is owned by a direct child"
        );
        assert!(
            scope.links.contains(&1),
            "inner branch line enters the direct-child branch chain"
        );
    }

    fn u_row(parent_row: Option<usize>, kind: URowKind) -> URowVis {
        URowVis {
            id: NodeId(0),
            y: 0.0,
            x: 0.0,
            text_x: 0.0,
            label_end: 0.0,
            kind,
            role: None,
            parent_row,
            can_fold: false,
            folded: false,
            selected: false,
            dimmed: false,
            label: String::new(),
            meta: String::new(),
        }
    }

    fn u_link(source_row: usize, target_row: usize) -> ULinkVis {
        ULinkVis {
            source_row,
            target_row,
            x: 0.0,
            start_x: 0.0,
            source_y: 0.0,
            target_y: 0.0,
            kind: RelKind::Dependency,
            focused: false,
            dimmed: false,
        }
    }

    #[test]
    fn umodel_focus_uses_hierarchy_for_elements_and_relations() {
        let rows = vec![
            u_row(None, URowKind::Package),
            u_row(Some(0), URowKind::Subsystem),
            u_row(Some(1), URowKind::Dependency),
            u_row(Some(1), URowKind::Component),
            u_row(Some(3), URowKind::Dependency),
            u_row(Some(0), URowKind::Subsystem),
            u_row(Some(5), URowKind::Component),
        ];
        let links = vec![u_link(2, 3), u_link(4, 6)];

        let root_scope = u_focus_scope(&rows, &links, 0);
        assert!(root_scope.all);

        let subsystem_scope = u_focus_scope(&rows, &links, 1);
        assert!(subsystem_scope.rows.contains(&0));
        assert!(subsystem_scope.rows.contains(&1));
        assert!(subsystem_scope.rows.contains(&2));
        assert!(subsystem_scope.rows.contains(&3));
        assert!(!subsystem_scope.rows.contains(&4));
        assert!(!subsystem_scope.rows.contains(&5));
        assert!(!subsystem_scope.rows.contains(&6));
        assert!(subsystem_scope.links.contains(&0));
        assert!(!subsystem_scope.links.contains(&1));

        let relation_scope = u_focus_scope(&rows, &links, 2);
        assert!(relation_scope.rows.contains(&0));
        assert!(relation_scope.rows.contains(&1));
        assert!(relation_scope.rows.contains(&2));
        assert!(relation_scope.rows.contains(&3));
        assert!(!relation_scope.rows.contains(&4));
        assert!(!relation_scope.rows.contains(&5));
        assert!(!relation_scope.rows.contains(&6));
        assert!(relation_scope.links.contains(&0));
        assert!(!relation_scope.links.contains(&1));

        let nested_relation_scope = u_focus_scope(&rows, &links, 4);
        assert!(nested_relation_scope.rows.contains(&0));
        assert!(nested_relation_scope.rows.contains(&1));
        assert!(!nested_relation_scope.rows.contains(&2));
        assert!(nested_relation_scope.rows.contains(&3));
        assert!(nested_relation_scope.rows.contains(&4));
        assert!(nested_relation_scope.rows.contains(&5));
        assert!(nested_relation_scope.rows.contains(&6));
        assert!(!nested_relation_scope.links.contains(&0));
        assert!(nested_relation_scope.links.contains(&1));
    }

    #[test]
    fn umodel_relation_focus_includes_target_path_and_dims_only_non_structural_labels() {
        for kind in [
            URowKind::Package,
            URowKind::Subsystem,
            URowKind::Component,
            URowKind::Interface,
        ] {
            assert!(!u_label_dimmed(kind, true));
            assert!(!u_label_dimmed(kind, false));
        }
        for kind in [
            URowKind::Attribute,
            URowKind::Operation,
            URowKind::Dependency,
            URowKind::Realize,
        ] {
            assert!(u_label_dimmed(kind, true));
            assert!(!u_label_dimmed(kind, false));
        }

        let mut rows = vec![
            u_row(None, URowKind::Package),
            u_row(Some(0), URowKind::Subsystem),
            u_row(Some(1), URowKind::Component),
            u_row(Some(2), URowKind::Attribute),
            u_row(Some(2), URowKind::Dependency),
            u_row(Some(0), URowKind::Subsystem),
            u_row(Some(5), URowKind::Interface),
            u_row(Some(6), URowKind::Attribute),
            u_row(Some(5), URowKind::Component),
            u_row(Some(8), URowKind::Realize),
            u_row(Some(8), URowKind::Operation),
        ];
        let mut links = vec![u_link(4, 6), u_link(9, 2)];

        apply_umodel_focus(&mut rows, &mut links, Some(4), None);

        assert!(!rows[0].dimmed);
        assert!(!rows[1].dimmed);
        assert!(!rows[2].dimmed);
        assert!(!rows[4].dimmed);
        assert!(!rows[5].dimmed);
        assert!(!rows[6].dimmed);
        assert!(rows[3].dimmed);
        assert!(rows[7].dimmed);
        assert!(rows[8].dimmed);
        assert!(rows[9].dimmed);
        assert!(rows[10].dimmed);
        assert!(links[0].focused);
        assert!(!links[0].dimmed);
        assert!(!links[1].focused);
        assert!(links[1].dimmed);

        assert!(
            !u_label_dimmed(rows[8].kind, rows[8].dimmed),
            "unrelated structural entity label stays full brightness"
        );
        assert!(
            u_label_dimmed(rows[3].kind, rows[3].dimmed),
            "unrelated member label dims"
        );
        assert!(
            u_label_dimmed(rows[10].kind, rows[10].dimmed),
            "unrelated member under unrelated structural row dims"
        );
        assert!(
            u_label_dimmed(rows[9].kind, rows[9].dimmed),
            "unrelated relation label dims"
        );
    }

    #[test]
    fn q_error_lines_marks_only_error_severity_diagnostics() {
        let diagnostics = vec![
            ModelDiagnostic {
                severity: DiagnosticSeverity::Error,
                line: 11,
                message: "unknown target".into(),
            },
            ModelDiagnostic {
                severity: DiagnosticSeverity::Warning,
                line: 20,
                message: "not in canonical form".into(),
            },
            ModelDiagnostic {
                severity: DiagnosticSeverity::Error,
                line: 37,
                message: "duplicate trigger".into(),
            },
        ];
        let lines = q_error_lines(&diagnostics);
        assert!(lines.contains(&11));
        assert!(lines.contains(&37));
        assert!(!lines.contains(&20));
    }
}
