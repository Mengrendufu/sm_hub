use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::*;
use qmodel_core::layout::{INDENT, LANE_GAP, Layout, MARGIN, ROW, RowKind, layout_statechart};
use qmodel_core::layout::{Part, PartStyle};
use qmodel_core::xml::{self, Doc};
use std::collections::HashSet;
use std::rc::Rc;

const FONT_FAMILY: &str = ".SystemUIFont";
const FONT_SIZE: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HsmEvent {
    Select(String),
    ToggleFold(String),
    Delete(String),
    AddTopState(String),
    SetTopInitial { key: String, target: String },
}

pub struct HsmDiagramPane {
    doc: Option<Doc>,
    class_node: Option<usize>,
    statechart_node: Option<usize>,
    folded: HashSet<String>,
    selected: Option<String>,
    show_actions: bool,
}

impl EventEmitter<HsmEvent> for HsmDiagramPane {}

impl HsmDiagramPane {
    pub fn new() -> Self {
        Self {
            doc: None,
            class_node: None,
            statechart_node: None,
            folded: HashSet::new(),
            selected: None,
            show_actions: false,
        }
    }

    pub fn set_view(
        &mut self,
        doc: Option<Doc>,
        class_node: Option<usize>,
        statechart_node: Option<usize>,
        folded: HashSet<String>,
        selected: Option<String>,
    ) {
        self.doc = doc;
        self.class_node = class_node;
        self.statechart_node = statechart_node;
        self.folded = folded;
        self.selected = selected;
    }

    fn scoped_layout(&self) -> Option<Layout> {
        let doc = self.doc.as_ref()?;
        let (Some(class_node), Some(statechart_node)) = (self.class_node, self.statechart_node)
        else {
            return None;
        };
        Some(layout_statechart(
            doc,
            class_node,
            statechart_node,
            &self.folded,
            self.show_actions,
            false,
        ))
    }
}

fn part_font(style: PartStyle) -> (bool, bool) {
    // (bold, italic)
    match style {
        PartStyle::MatterName | PartStyle::StateName | PartStyle::Trig => (true, false),
        PartStyle::TrigCatchAll | PartStyle::TrigBrief => (true, true),
        PartStyle::BriefCode => (false, true),
        _ => (false, false),
    }
}

fn part_color(style: PartStyle, selected: bool, orphan: bool) -> Rgba {
    let sel = selected
        && !matches!(
            style,
            PartStyle::MatterDetail | PartStyle::Code | PartStyle::BriefCode
        );
    if sel {
        return rgb(0xffd27f);
    }
    match style {
        PartStyle::MatterName => rgb(0xf0f0f0),
        PartStyle::MatterDetail => rgb(0xc0c0c0),
        PartStyle::StateName => {
            if orphan {
                rgb(0xf0a0a0)
            } else {
                rgb(0xf0f0f0)
            }
        }
        PartStyle::Trig | PartStyle::TrigCatchAll | PartStyle::TrigBrief => rgb(0xf0f0f0),
        PartStyle::BriefCode | PartStyle::Code => rgb(0xc0c0c0),
        PartStyle::Label | PartStyle::None => rgb(0xf0f0f0),
    }
}

fn measure_line(window: &Window, text: &str, style: PartStyle) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let (bold, italic) = part_font(style);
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

#[derive(Clone)]
struct RowCalc {
    y: f32,
    x: f32,
    text_x: f32,
    label_end: f32,
    kind: RowKind,
    can_fold: bool,
    folded: bool,
    has_choice: bool,
    parent_row: Option<usize>,
    tparent_row: Option<usize>,
    internal: bool,
    unresolved: bool,
    key: String,
    parts: Vec<Part>,
    selected: bool,
    orphan: bool,
    history_label: Option<String>,
    unresolved_target: Option<String>,
    is_top_initial: bool,
}

fn emit_event(
    weak: WeakEntity<HsmDiagramPane>,
    event: HsmEvent,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        let event = event.clone();
        let _ = weak.update(cx, |_, cx| cx.emit(event));
    }
}

fn delete_menu(
    menu: PopupMenu,
    weak: &WeakEntity<HsmDiagramPane>,
    key: &str,
    label: &str,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(label)
            .danger()
            .on_click(emit_event(weak.clone(), HsmEvent::Delete(key.to_string()))),
    )
}

fn sm_menu(
    menu: PopupMenu,
    weak: &WeakEntity<HsmDiagramPane>,
    key: &str,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new("Add Top State…").on_click(emit_event(
            weak.clone(),
            HsmEvent::AddTopState(key.to_string()),
        )),
    )
}

fn top_initial_menu(
    menu: PopupMenu,
    weak: &WeakEntity<HsmDiagramPane>,
    key: &str,
    states: &[String],
    current: Option<&str>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let weak_sub = weak.clone();
    let key_sub = key.to_string();
    let states_sub = states.to_vec();
    let current_sub = current.map(String::from);
    menu.submenu("Set Top Initial", window, cx, move |mut menu, _, _| {
        if states_sub.is_empty() {
            return menu.item(PopupMenuItem::new("(no states)").disabled(true));
        }
        for name in &states_sub {
            let checked = current_sub.as_deref() == Some(name.as_str());
            menu = menu.item(
                PopupMenuItem::new(name.clone())
                    .checked(checked)
                    .on_click(emit_event(
                        weak_sub.clone(),
                        HsmEvent::SetTopInitial {
                            key: key_sub.clone(),
                            target: name.clone(),
                        },
                    )),
            );
        }
        menu
    })
}

fn attach_sm_menu(
    el: Stateful<Div>,
    weak: WeakEntity<HsmDiagramPane>,
    key: Option<String>,
) -> AnyElement {
    if let Some(key) = key {
        el.context_menu(move |menu, _, _| sm_menu(menu, &weak, &key))
            .into_any_element()
    } else {
        el.into_any_element()
    }
}

struct RowVis {
    y: f32,
    x: f32,
    label_end: f32,
    kind: RowKind,
    can_fold: bool,
    folded: bool,
    has_choice: bool,
    parent_row: Option<usize>,
    tparent_row: Option<usize>,
    internal: bool,
    unresolved: bool,
    selected: bool,
}

struct LinkVis {
    row: usize,
    x: f32,
    row_y: f32,
    target_y: f32,
    via_history: bool,
    hist_type: Option<String>,
    selected: bool,
}

struct DotVis {
    x: f32,
    y: f32,
    selected: bool,
}

struct Visual {
    rows: Vec<RowVis>,
    links: Vec<LinkVis>,
    dots: Vec<DotVis>,
    width: f32,
    selected_row: Option<usize>,
}

fn line_stroke(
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

fn polyline_stroke(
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

fn poly_fill(window: &mut Window, o: Point<Pixels>, pts: &[(f32, f32)], color: Rgba) {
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

fn rect_fill(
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

fn rect_stroke(
    window: &mut Window,
    o: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    border_w: f32,
    color: Rgba,
) {
    let bounds = Bounds::new(
        point(o.x + px(x), o.y + px(y)),
        size(px(w), px(h)),
    );
    window.paint_quad(quad(
        bounds,
        px(0.0),
        transparent_black(),
        px(border_w),
        color,
        Default::default(),
    ));
}

fn circle_paint(
    window: &mut Window,
    o: Point<Pixels>,
    cx: f32,
    cy: f32,
    r: f32,
    fill: Rgba,
    border_w: f32,
    border_color: Rgba,
) {
    let bounds = Bounds::new(point(o.x + px(cx - r), o.y + px(cy - r)), size(px(2.0 * r), px(2.0 * r)));
    window.paint_quad(quad(bounds, px(r), fill, px(border_w), border_color, Default::default()));
}

fn fold_tri(folded: bool, x: f32, y: f32) -> [(f32, f32); 3] {
    if folded {
        [(x, y - 5.0), (x + 8.0, y), (x, y + 5.0)]
    } else {
        [(x - 1.0, y - 3.0), (x + 9.0, y - 3.0), (x + 4.0, y + 3.0)]
    }
}

fn paint_diagram(window: &mut Window, bounds: Bounds<Pixels>, v: &Visual) {
    let o = bounds.origin;
    let right = v.width;
    let red = rgb(0xe89a9a);
    let blue = rgb(0xb8cce0);
    let focus = rgb(0xffb020);
    let fold_color = rgb(0xd0d0d0);
    let white = rgb(0x595959);

    // state nesting guides
    for r in v.rows.iter() {
        if r.kind != RowKind::State {
            continue;
        }
        let Some(pr) = r.tparent_row else { continue };
        let x = r.x - INDENT + 4.0;
        let y0 = v.rows[pr].y + 7.0;
        let color = if r.selected { focus } else { red };
        let w = if r.selected { 3.6 } else { 1.6 };
        polyline_stroke(window, o, &[(x, y0), (x, r.y), (r.x - 3.0, r.y)], w, color);
    }

    // per-row decorations
    for r in &v.rows {
        let tc = if r.selected { focus } else { blue };
        match r.kind {
            RowKind::Model
            | RowKind::Folder
            | RowKind::Package
            | RowKind::Class
            | RowKind::Statechart
            | RowKind::Attribute
            | RowKind::Operation
            | RowKind::File => {
                let ix = if matches!(
                    r.kind,
                    RowKind::Model
                        | RowKind::Folder
                        | RowKind::Package
                        | RowKind::Class
                        | RowKind::Statechart
                ) {
                    r.x + 14.0
                } else {
                    r.x
                };
                let icolor = match r.kind {
                    RowKind::Model => rgb(0x455a64),
                    RowKind::Folder => rgb(0xd99a2b),
                    RowKind::Package => rgb(0xc9a227),
                    RowKind::Class => rgb(0x2e7d32),
                    RowKind::Statechart => rgb(0xd9b37c),
                    RowKind::Attribute => rgb(0x1565c0),
                    RowKind::Operation => rgb(0x6a1b9a),
                    _ => rgb(0x9e9e9e),
                };
                if matches!(r.kind, RowKind::Attribute | RowKind::Operation) {
                    circle_paint(window, o, ix + 5.0, r.y, 5.0, icolor, 0.0, icolor);
                } else {
                    rect_fill(window, o, ix, r.y - 5.0, 10.0, 10.0, 2.0, icolor);
                }
                if r.can_fold {
                    let pts = fold_tri(r.folded, r.x, r.y);
                    poly_fill(window, o, &pts, fold_color);
                }
            }
            RowKind::State => {
                if r.can_fold {
                    let pts = fold_tri(r.folded, r.x, r.y);
                    poly_fill(window, o, &pts, fold_color);
                }
                let rail_color = if r.selected { focus } else { red };
                let x1 = r.label_end + 8.0;
                line_stroke(window, o, x1, r.y, right - 8.0, r.y, if r.selected { 5.0 } else { 3.5 }, rail_color);
            }
            RowKind::Initial => {
                circle_paint(window, o, r.x + 4.0, r.y, 4.0, tc, 0.0, tc);
            }
            RowKind::History => {
                circle_paint(window, o, r.x + 6.0, r.y, 6.5, white, 1.2, tc);
            }
            RowKind::Tran => {
                if r.has_choice {
                    let pts = fold_tri(r.folded, r.x, r.y);
                    poly_fill(window, o, &pts, fold_color);
                }
                if r.internal {
                    let start_x = r.label_end + 6.0;
                    line_stroke(window, o, start_x, r.y, start_x + 24.0, r.y, 1.2, tc);
                    rect_fill(window, o, start_x + 24.0, r.y - 4.0, 8.0, 8.0, 0.0, tc);
                } else if r.unresolved {
                    let start_x = r.label_end + 6.0;
                    line_stroke(window, o, start_x, r.y, start_x + 24.0, r.y, 1.2, tc);
                }
            }
            RowKind::Branch => {
                if let Some(p) = r.parent_row {
                    let cx = r.x + 4.0;
                    let sx = v.rows[p].x + 4.0;
                    let py = v.rows[p].y;
                    let bw = if r.selected { 2.4 } else { 1.2 };
                    polyline_stroke(window, o, &[(sx, py + 7.0), (sx, r.y), (cx - 5.0, r.y)], bw, tc);
                    let dpts = [
                        (cx - 5.0, r.y),
                        (cx, r.y - 5.0),
                        (cx + 5.0, r.y),
                        (cx, r.y + 5.0),
                    ];
                    poly_fill(
                        window,
                        o,
                        &dpts,
                        if r.selected { rgba(0xffb0203a) } else { white },
                    );
                    let mut b = PathBuilder::stroke(px(bw));
                    b.move_to(point(o.x + px(dpts[0].0), o.y + px(dpts[0].1)));
                    b.line_to(point(o.x + px(dpts[1].0), o.y + px(dpts[1].1)));
                    b.line_to(point(o.x + px(dpts[2].0), o.y + px(dpts[2].1)));
                    b.line_to(point(o.x + px(dpts[3].0), o.y + px(dpts[3].1)));
                    b.close();
                    if let Ok(p) = b.build() {
                        window.paint_path(p, tc);
                    }
                }
                if r.internal {
                    let start_x = r.label_end + 6.0;
                    line_stroke(window, o, start_x, r.y, start_x + 24.0, r.y, 1.2, tc);
                    rect_fill(window, o, start_x + 24.0, r.y - 4.0, 8.0, 8.0, 0.0, tc);
                } else if r.unresolved {
                    let start_x = r.label_end + 6.0;
                    line_stroke(window, o, start_x, r.y, start_x + 24.0, r.y, 1.2, tc);
                }
            }
            _ => {}
        }
    }

    // links: non-selected first, selected last so highlight is never covered
    for pass_selected in [false, true] {
        for l in &v.links {
            if l.selected != pass_selected {
                continue;
            }
            let r = &v.rows[l.row];
            let tc = if l.selected { focus } else { blue };
            let dir = if l.target_y > l.row_y { 1.0 } else { -1.0 };
            let start_x = r.label_end + 6.0;
            let w = if l.selected { 3.2 } else { 1.2 };
            let halo = if l.selected { 11.0 } else { 7.0 };
            let ah = if l.selected { 5.5 } else { 4.0 };
            let alen = if l.selected { 9.0 } else { 7.0 };
            line_stroke(window, o, start_x, l.row_y, l.x, l.row_y, w, tc);
            line_stroke(
                window,
                o,
                l.x,
                l.row_y + dir * 6.0,
                l.x,
                l.target_y - dir * (alen + 2.0),
                halo,
                white,
            );
            if l.via_history {
                let radius = if l.selected { 8.0 } else { 6.5 };
                let tip = l.target_y - dir * radius;
                let base = tip - dir * alen;
                line_stroke(window, o, l.x, l.row_y, l.x, base, w, tc);
                poly_fill(window, o, &[(l.x - ah, base), (l.x + ah, base), (l.x, tip)], tc);
                circle_paint(
                    window,
                    o,
                    l.x,
                    l.target_y,
                    radius,
                    white,
                    if l.selected { 2.4 } else { 1.2 },
                    tc,
                );
            } else {
                line_stroke(
                    window,
                    o,
                    l.x,
                    l.row_y,
                    l.x,
                    l.target_y - dir * (alen + 1.0),
                    w,
                    tc,
                );
                poly_fill(
                    window,
                    o,
                    &[
                        (l.x - ah, l.target_y - dir * (alen + 1.0)),
                        (l.x + ah, l.target_y - dir * (alen + 1.0)),
                        (l.x, l.target_y - dir * 1.0),
                    ],
                    tc,
                );
            }
        }
    }

    // junction dots on shared lanes
    for d in &v.dots {
        let color = if d.selected { focus } else { blue };
        circle_paint(
            window,
            o,
            d.x,
            d.y,
            if d.selected { 3.6 } else { 3.0 },
            color,
            0.0,
            color,
        );
    }

    // selected row highlight on top of links/dots so other colors cannot cover it
    if let Some(sr) = v.selected_row {
        if let Some(r) = v.rows.get(sr) {
            let top = r.y - ROW / 2.0;
            rect_fill(window, o, 0.0, top, right, ROW, 0.0, rgba(0xffb0203a));
            rect_fill(window, o, 0.0, top, 4.0, ROW, 0.0, focus);
            rect_stroke(window, o, 0.75, top + 0.75, right - 1.5, ROW - 1.5, 1.5, focus);
            if r.kind == RowKind::State {
                let x1 = r.label_end + 8.0;
                line_stroke(window, o, x1, r.y, right - 8.0, r.y, 5.0, focus);
            }
        }
    }
}

impl Render for HsmDiagramPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row_calcs: Vec<RowCalc> = Vec::new();
        let mut link_calcs: Vec<LinkVis> = Vec::new();
        let mut dots: Vec<DotVis> = Vec::new();
        let mut content_w = 900.0f32;
        let mut content_h = 400.0f32;
        let mut selected_row: Option<usize> = None;
        let sm_key = self
            .doc
            .as_ref()
            .zip(self.statechart_node)
            .map(|(doc, sc)| qmodel_core::layout::node_key(doc, sc));
        let sm_states: Vec<String> = self
            .doc
            .as_ref()
            .zip(self.statechart_node)
            .map(|(doc, sc)| {
                xml::kids(doc, sc, "state")
                    .into_iter()
                    .filter_map(|s| xml::attr(doc, s, "name").map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let sm_initial: Option<String> = self
            .doc
            .as_ref()
            .zip(self.statechart_node)
            .and_then(|(doc, sc)| {
                xml::kids(doc, sc, "initial")
                    .into_iter()
                    .next()
                    .and_then(|i| xml::attr(doc, i, "target").map(String::from))
            });

        let lay = self.scoped_layout();

        if let (Some(lay), Some(doc)) = (lay.as_ref(), self.doc.as_ref()) {
            let mut label_ends: Vec<f32> = vec![0.0; lay.rows.len()];
            for (i, r) in lay.rows.iter().enumerate() {
                let x = MARGIN + r.depth as f32 * INDENT;
                let text_x = x + r.lead;
                let mut w = 0.0f32;
                for p in &r.parts {
                    if !p.text.is_empty() {
                        w += measure_line(window, &p.text, p.style);
                    }
                }
                label_ends[i] = text_x + w;
                let y = MARGIN + 10.0 + i as f32 * ROW;
                let hist_label = if r.kind == RowKind::History {
                    Some(if xml::attr(doc, r.node, "type") == Some("deep") {
                        "H*".to_string()
                    } else {
                        "H".to_string()
                    })
                } else {
                    None
                };
                let unresolved_target = if r.unresolved {
                    Some(xml::attr(doc, r.node, "target").unwrap_or("?").to_string())
                } else {
                    None
                };
                let selected = self.selected.as_deref() == Some(r.key.as_str());
                if selected {
                    selected_row = Some(i);
                }
                let parent_tag = doc.nodes[r.node]
                    .parent
                    .map(|p| doc.nodes[p].tag.as_str())
                    .unwrap_or("");
                let is_top_initial =
                    r.kind == RowKind::Initial && parent_tag == "statechart";
                row_calcs.push(RowCalc {
                    y,
                    x,
                    text_x,
                    label_end: label_ends[i],
                    kind: r.kind,
                    can_fold: r.can_fold,
                    folded: r.folded,
                    has_choice: r.has_choice,
                    parent_row: r.parent_row,
                    tparent_row: r.tparent_row,
                    internal: r.internal,
                    unresolved: r.unresolved,
                    key: r.key.clone(),
                    parts: r.parts.clone(),
                    selected,
                    orphan: r.orphan,
                    history_label: hist_label,
                    unresolved_target,
                    is_top_initial,
                });
            }

            let label_max = row_calcs
                .iter()
                .zip(lay.rows.iter())
                .filter(|(_, r)| r.class.is_some())
                .map(|(rc, _)| rc.label_end + if rc.internal || rc.unresolved { 40.0 } else { 0.0 })
                .fold(200.0f32, f32::max);
            let lane0 = label_max + 24.0;
            let max_row_label = row_calcs
                .iter()
                .map(|r| r.label_end + 24.0)
                .fold(0.0f32, f32::max);
            content_w = (lane0 + (lay.lane_count as f32).max(1.0) * LANE_GAP + 16.0).max(max_row_label);
            content_h = MARGIN * 2.0 + row_calcs.len() as f32 * ROW + 10.0;

            for l in &lay.links {
                let rc = &row_calcs[l.row];
                let target = &row_calcs[l.target_row];
                let x = lane0 + l.lane as f32 * LANE_GAP;
                link_calcs.push(LinkVis {
                    row: l.row,
                    x,
                    row_y: rc.y,
                    target_y: target.y,
                    via_history: l.via_history,
                    hist_type: l.hist_type.clone(),
                    selected: rc.selected,
                });
            }
            for net in &lay.nets {
                if net.members.len() < 2 {
                    continue;
                }
                let mut lo = f32::MAX;
                let mut hi = f32::MIN;
                for &li in &net.members {
                    let lk = &lay.links[li];
                    let ry = row_calcs[lk.row].y;
                    let ty = row_calcs[lk.target_row].y;
                    lo = lo.min(ry.min(ty));
                    hi = hi.max(ry.max(ty));
                }
                let net_selected = net
                    .members
                    .iter()
                    .any(|&li| row_calcs[lay.links[li].row].selected);
                for &li in &net.members {
                    let lk = &lay.links[li];
                    let ry = row_calcs[lk.row].y;
                    if ry > lo && ry < hi {
                        let x = lane0 + lk.lane as f32 * LANE_GAP;
                        dots.push(DotVis {
                            x,
                            y: ry,
                            selected: net_selected,
                        });
                    }
                }
            }
        }

        let scroll = div()
            .id("hsm-diagram-scroll")
            .size_full()
            .overflow_scroll()
            .bg(rgb(0x595959));
        let weak_menu = cx.entity().downgrade();
        if row_calcs.is_empty() {
            let empty = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(0xf0a0a0))
                .text_size(px(15.0))
                .child(if self.doc.is_none() {
                    "No model open — use New… or Open…"
                } else if self.class_node.is_none() || self.statechart_node.is_none() {
                    "No state machine selected."
                } else {
                    "Empty state machine."
                });
            return attach_sm_menu(scroll.child(empty), weak_menu, sm_key);
        }

        let rows_vis: Vec<RowVis> = row_calcs
            .iter()
            .map(|r| RowVis {
                y: r.y,
                x: r.x,
                label_end: r.label_end,
                kind: r.kind,
                can_fold: r.can_fold,
                folded: r.folded,
                has_choice: r.has_choice,
                parent_row: r.parent_row,
                tparent_row: r.tparent_row,
                internal: r.internal,
                unresolved: r.unresolved,
                selected: r.selected,
            })
            .collect();
        let visual = Rc::new(Visual {
            rows: rows_vis,
            links: link_calcs,
            dots,
            width: content_w,
            selected_row,
        });
        let vp = visual.clone();
        let canvas_el = canvas(
            move |_, _, _| {},
            move |bounds, _, window, _cx| {
                paint_diagram(window, bounds, &vp);
            },
        );

        let mut inner = div()
            .relative()
            .w(px(content_w))
            .h(px(content_h))
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(content_w))
                    .h(px(content_h))
                    .child(canvas_el.size_full()),
            );

        // labels
        for rc in &row_calcs {
            let mut lab = div()
                .absolute()
                .left(px(rc.text_x))
                .top(px(rc.y - ROW / 2.0))
                .h(px(ROW))
                .flex()
                .items_center();
            for part in &rc.parts {
                if part.text.is_empty() {
                    continue;
                }
                let (bold, italic) = part_font(part.style);
                let mut sp = div()
                    .text_size(px(FONT_SIZE))
                    .text_color(part_color(part.style, rc.selected, rc.orphan))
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
        }

        // history markers text (history rows)
        for rc in &row_calcs {
            if let Some(h) = &rc.history_label {
                let color = if rc.selected {
                    rgb(0xffd27f)
                } else {
                    rgb(0xb8cce0)
                };
                inner = inner.child(
                    div()
                        .absolute()
                        .left(px(rc.x + 6.0 - 8.0))
                        .top(px(rc.y - 6.0))
                        .w(px(16.0))
                        .h(px(12.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(8.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(h.clone()),
                );
            }
        }

        // unresolved targets
        for rc in &row_calcs {
            if let Some(t) = &rc.unresolved_target {
                inner = inner.child(
                    div()
                        .absolute()
                        .left(px(rc.label_end + 33.0))
                        .top(px(rc.y - ROW / 2.0))
                        .h(px(ROW))
                        .flex()
                        .items_center()
                        .text_size(px(FONT_SIZE))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xf0a0a0))
                        .child(format!("? {}", t)),
                );
            }
        }

        // history markers on target rails (via="history" links)
        for l in &visual.links {
            if !l.via_history {
                continue;
            }
            let t = l
                .hist_type
                .as_deref()
                .map(|t| if t == "deep" { "H*" } else { "H" })
                .unwrap_or("?");
            inner = inner.child(
                div()
                    .absolute()
                    .left(px(l.x - 8.0))
                    .top(px(l.target_y - 6.0))
                    .w(px(16.0))
                    .h(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(8.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xb8cce0))
                    .child(t.to_string()),
            );
        }

        // row hit areas
        let weak = cx.entity().downgrade();
        for (ri, rc) in row_calcs.iter().enumerate() {
            let key = rc.key.clone();
            let hit = div()
                .id(ElementId::Name(format!("hsm-row-{}", ri).into()))
                .absolute()
                .left(px(0.0))
                .top(px(rc.y - ROW / 2.0))
                .w(px(content_w))
                .h(px(ROW))
                .hover(|s| s.bg(rgba(0xffffff24)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev, _, cx| {
                        cx.emit(HsmEvent::Select(key.clone()));
                        cx.stop_propagation();
                    }),
                );
            let hit: AnyElement = match rc.kind {
                RowKind::Statechart => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| sm_menu(menu, &weak, &key))
                        .into_any_element()
                }
                RowKind::State => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete State")
                    })
                    .into_any_element()
                }
                RowKind::Initial => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    if rc.is_top_initial {
                        let states = sm_states.clone();
                        let current = sm_initial.clone();
                        hit.context_menu(move |menu, window, cx| {
                            top_initial_menu(
                                menu,
                                &weak,
                                &key,
                                &states,
                                current.as_deref(),
                                window,
                                cx,
                            )
                        })
                        .into_any_element()
                    } else {
                        hit.context_menu(move |menu, _, _| {
                            delete_menu(menu, &weak, &key, "Delete Initial")
                        })
                        .into_any_element()
                    }
                }
                RowKind::History => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete History")
                    })
                    .into_any_element()
                }
                RowKind::Tran => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete Transition")
                    })
                    .into_any_element()
                }
                RowKind::Branch => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete Segment")
                    })
                    .into_any_element()
                }
                RowKind::Entry => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete Entry")
                    })
                    .into_any_element()
                }
                RowKind::Exit => {
                    let weak = weak.clone();
                    let key = rc.key.clone();
                    hit.context_menu(move |menu, _, _| {
                        delete_menu(menu, &weak, &key, "Delete Exit")
                    })
                    .into_any_element()
                }
                _ => hit.into_any_element(),
            };
            inner = inner.child(hit);
        }

        // fold hit areas on top
        for rc in &row_calcs {
            if !rc.can_fold {
                continue;
            }
            let key = rc.key.clone();
            let fold_hit = div()
                .absolute()
                .left(px(rc.x - 4.0))
                .top(px(rc.y - ROW / 2.0))
                .w(px(20.0))
                .h(px(ROW))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev, _, cx| {
                        cx.emit(HsmEvent::ToggleFold(key.clone()));
                        cx.stop_propagation();
                    }),
                );
            inner = inner.child(fold_hit);
        }

        attach_sm_menu(scroll.child(inner), weak_menu, sm_key)
    }
}
