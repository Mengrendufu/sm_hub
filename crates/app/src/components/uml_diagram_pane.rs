use gpui_kit::component::h_flex;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::*;
use std::collections::HashSet;
use umodel_core::layout::{self, InterfaceRole, Layout, RelKind, RowKind};
use umodel_core::xml::Doc;

const FONT_FAMILY: &str = ".SystemUIFont";
const FONT_SIZE: f32 = 14.0;
const MARGIN: f32 = 16.0;
const ROW: f32 = 24.0;
const INDENT: f32 = 26.0;
const LANE_GAP: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UmlAction {
    MoveUp,
    MoveDown,
    Delete,
    AddElement(String),
    AddMember(String),
    AddDependency(String),
    AddRealize(String),
    ChangeRelationTarget(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UmlEvent {
    Select(String),
    ToggleFold(String),
    Action { key: String, action: UmlAction },
}

pub struct UmlDiagramPane {
    doc: Option<Doc>,
    folded: HashSet<String>,
    selected: Option<String>,
}

impl EventEmitter<UmlEvent> for UmlDiagramPane {}

impl UmlDiagramPane {
    pub fn new() -> Self {
        Self {
            doc: None,
            folded: HashSet::new(),
            selected: None,
        }
    }

    pub fn set_view(
        &mut self,
        doc: Option<Doc>,
        folded: HashSet<String>,
        selected: Option<String>,
    ) {
        self.doc = doc;
        self.folded = folded;
        self.selected = selected;
    }
}

fn measure_line(window: &Window, text: &str, style: u8) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut f = font(FONT_FAMILY);
    if style == 1 {
        f = f.bold();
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

fn interface_color() -> Rgba {
    rgb(0xa8d0c4)
}

fn dependency_color() -> Rgba {
    rgb(0xb8cce0)
}

fn realize_color() -> Rgba {
    rgb(0xc4b4dc)
}

fn rel_color(kind: RelKind) -> Rgba {
    match kind {
        RelKind::Dependency => dependency_color(),
        RelKind::Realize => realize_color(),
    }
}

fn kind_color(kind: RowKind) -> Rgba {
    match kind {
        RowKind::Package => rgb(0xe0b878),
        RowKind::Subsystem => rgb(0xa8c4dc),
        RowKind::Component => rgb(0x9ab8cc),
        RowKind::Interface | RowKind::Dependency => interface_color(),
        RowKind::Realize => realize_color(),
        RowKind::Attribute => rgb(0xa8d0c4),
        RowKind::Operation => rgb(0xc4b4dc),
    }
}

fn fold_tri(folded: bool, x: f32, y: f32) -> [(f32, f32); 3] {
    if folded {
        [(x, y - 5.0), (x + 8.0, y), (x, y + 5.0)]
    } else {
        [
            (x - 1.0, y - 3.0),
            (x + 9.0, y - 3.0),
            (x + 4.0, y + 3.0),
        ]
    }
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
        px(0.0),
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
    bw: f32,
    color: Rgba,
) {
    let bounds = Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(w), px(h)));
    window.paint_quad(quad(
        bounds,
        px(0.0),
        transparent_black(),
        px(bw),
        color,
        Default::default(),
    ));
}

fn circle_paint(window: &mut Window, o: Point<Pixels>, cx: f32, cy: f32, r: f32, fill: Rgba) {
    let bounds = Bounds::new(
        point(o.x + px(cx - r), o.y + px(cy - r)),
        size(px(2.0 * r), px(2.0 * r)),
    );
    window.paint_quad(quad(
        bounds,
        px(r),
        fill,
        px(0.0),
        transparent_black(),
        Default::default(),
    ));
}

fn paint_socket(
    window: &mut Window,
    o: Point<Pixels>,
    cx: f32,
    cy: f32,
    r: f32,
    sw: f32,
    color: Rgba,
) {
    // U-shaped socket open toward the top.
    let mut pts = Vec::new();
    for i in 0..=12 {
        let t = i as f32 / 12.0;
        let theta = std::f32::consts::PI * t;
        pts.push((cx + r * theta.cos(), cy + r * theta.sin()));
    }
    polyline_stroke(window, o, &pts, sw, color);
}

fn paint_interface_icon(
    window: &mut Window,
    o: Point<Pixels>,
    role: InterfaceRole,
    cx: f32,
    cy: f32,
    r: f32,
    color: Rgba,
) {
    match role {
        InterfaceRole::Provides => circle_paint(window, o, cx, cy, r, color),
        InterfaceRole::Requires => paint_socket(window, o, cx, cy, r, r * 0.40, color),
    }
}

fn emit_uml_event(
    weak: WeakEntity<UmlDiagramPane>,
    event: UmlEvent,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        let event = event.clone();
        let _ = weak.update(cx, |_, cx| cx.emit(event));
    }
}

fn emit_uml_action(
    weak: &WeakEntity<UmlDiagramPane>,
    key: &str,
    action: UmlAction,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    emit_uml_event(
        weak.clone(),
        UmlEvent::Action {
            key: key.to_string(),
            action,
        },
    )
}

fn action_item(
    menu: PopupMenu,
    weak: &WeakEntity<UmlDiagramPane>,
    key: &str,
    label: &str,
    action: UmlAction,
) -> PopupMenu {
    menu.item(PopupMenuItem::new(label.to_string()).on_click(emit_uml_action(weak, key, action)))
}

fn row_menu(
    menu: PopupMenu,
    weak: &WeakEntity<UmlDiagramPane>,
    key: &str,
    kind: RowKind,
    targets: &[(String, String)],
    current_target: &str,
    source_key: &str,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let mut menu = action_item(menu, weak, key, "Move Up", UmlAction::MoveUp);
    menu = action_item(menu, weak, key, "Move Down", UmlAction::MoveDown);

    match kind {
        RowKind::Package | RowKind::Subsystem | RowKind::Component | RowKind::Interface => {
            let children: &[(&str, &str)] = match kind {
                RowKind::Package => &[
                    ("package", "New Package"),
                    ("subsystem", "New Subsystem"),
                    ("component", "New Component"),
                    ("interface", "New Interface"),
                ],
                RowKind::Subsystem => &[
                    ("subsystem", "New Subsystem"),
                    ("component", "New Component"),
                    ("interface", "New Interface"),
                ],
                RowKind::Component => &[
                    ("component", "New Component"),
                    ("interface", "New Interface"),
                ],
                RowKind::Interface => &[
                    ("attribute", "New Attribute"),
                    ("operation", "New Operation"),
                ],
                _ => &[],
            };
            menu = menu.separator();
            for (tag, label) in children {
                let action = if *tag == "attribute" || *tag == "operation" {
                    UmlAction::AddMember(tag.to_string())
                } else {
                    UmlAction::AddElement(tag.to_string())
                };
                menu = action_item(menu, weak, key, label, action);
            }
            if matches!(kind, RowKind::Package | RowKind::Subsystem | RowKind::Component | RowKind::Interface) {
                let weak_sub = weak.clone();
                let key_sub = key.to_string();
                let targets_sub: Vec<(String, String)> = targets
                    .iter()
                    .filter(|(k, _)| k != key)
                    .cloned()
                    .collect();
                let weak_sub2 = weak.clone();
                let key_sub2 = key.to_string();
                let targets_sub2: Vec<(String, String)> = targets
                    .iter()
                    .filter(|(k, _)| k != key)
                    .cloned()
                    .collect();
                menu = menu
                    .submenu("Add Dependency", window, cx, move |mut menu, _, _| {
                        if targets_sub.is_empty() {
                            return menu.item(PopupMenuItem::new("(no targets)").disabled(true));
                        }
                        for (to_key, label) in &targets_sub {
                            menu = menu.item(
                                PopupMenuItem::new(label.clone()).on_click(emit_uml_action(
                                    &weak_sub,
                                    &key_sub,
                                    UmlAction::AddDependency(to_key.clone()),
                                )),
                            );
                        }
                        menu
                    })
                    .submenu("Add Realize", window, cx, move |mut menu, _, _| {
                        if targets_sub2.is_empty() {
                            return menu.item(PopupMenuItem::new("(no targets)").disabled(true));
                        }
                        for (to_key, label) in &targets_sub2 {
                            menu = menu.item(
                                PopupMenuItem::new(label.clone()).on_click(emit_uml_action(
                                    &weak_sub2,
                                    &key_sub2,
                                    UmlAction::AddRealize(to_key.clone()),
                                )),
                            );
                        }
                        menu
                    });
            }
        }
        RowKind::Dependency | RowKind::Realize => {
            let candidates: Vec<(String, String)> = targets
                .iter()
                .filter(|(k, _)| k != current_target && k != source_key)
                .cloned()
                .collect();
            let weak_sub = weak.clone();
            let key_sub = key.to_string();
            menu = menu
                .separator()
                .submenu("Change Target", window, cx, move |mut menu, _, _| {
                    if candidates.is_empty() {
                        return menu.item(PopupMenuItem::new("(no targets)").disabled(true));
                    }
                    for (to_key, label) in &candidates {
                        menu = menu.item(
                            PopupMenuItem::new(label.clone()).on_click(emit_uml_action(
                                &weak_sub,
                                &key_sub,
                                UmlAction::ChangeRelationTarget(to_key.clone()),
                            )),
                        );
                    }
                    menu
                });
        }
        RowKind::Attribute | RowKind::Operation => {}
    }
    menu.separator().item(
        PopupMenuItem::new("Delete")
            .danger()
            .on_click(emit_uml_action(weak, key, UmlAction::Delete)),
    )
}

fn root_menu(menu: PopupMenu, weak: &WeakEntity<UmlDiagramPane>, key: &str) -> PopupMenu {
    let mut menu = menu;
    for (tag, label) in [
        ("package", "New Package"),
        ("subsystem", "New Subsystem"),
        ("component", "New Component"),
        ("interface", "New Interface"),
    ] {
        menu = action_item(
            menu,
            weak,
            key,
            label,
            UmlAction::AddElement(tag.to_string()),
        );
    }
    menu
}

#[derive(Clone)]
struct RowCalc {
    y: f32,
    x: f32,
    text_x: f32,
    label_end: f32,
    key: String,
    kind: RowKind,
    role: Option<InterfaceRole>,
    label: String,
    meta: String,
    target: String,
    can_fold: bool,
    folded: bool,
    parent_row: Option<usize>,
    selected: bool,
}

#[derive(Clone)]
struct LinkCalc {
    source_row: usize,
    start_x: f32,
    x: f32,
    source_y: f32,
    target_y: f32,
    kind: RelKind,
    selected: bool,
}

fn paint_uml(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    v_rows: &[RowCalc],
    v_links: &[LinkCalc],
    selected_row: Option<usize>,
    content_w: f32,
) {
    let o = bounds.origin;
    let right = content_w;
    let focus = rgb(0xffb020);
    let guide_color = rgb(0x8fa8bd);
    let fold_color = rgb(0xd0d0d0);
    let paper = rgb(0x595959);

    // hierarchy guides (HSM state nesting guide style) — element rows only
    for r in v_rows {
        if r.kind.is_relation() || r.kind.is_member() {
            continue;
        }
        let Some(pr) = r.parent_row else { continue };
        let parent = &v_rows[pr];
        let x = parent.x + 4.0;
        let y0 = parent.y + 7.0;
        let color = if r.selected { focus } else { guide_color };
        let w = if r.selected { 3.4 } else { 1.6 };
        polyline_stroke(
            window,
            o,
            &[(x, y0), (x, r.y), (r.x - 3.0, r.y)],
            w,
            color,
        );
    }

    // per-row decorations
    for r in v_rows {
        if let Some(rk) = r.kind.rel_kind() {
            // Transition-style relation row (dependency / realize) + no rail.
            let color = if r.selected { focus } else { rel_color(rk) };
            let ix = r.x + 16.0;
            let dpts = [
                (ix, r.y - 5.0),
                (ix, r.y + 5.0),
                (ix + 10.0, r.y),
            ];
            match rk {
                RelKind::Dependency => poly_fill(window, o, &dpts, color),
                RelKind::Realize => {
                    poly_fill(window, o, &dpts, paper);
                    let mut closed = dpts.to_vec();
                    closed.push(dpts[0]);
                    polyline_stroke(window, o, &closed, 1.8, color);
                }
            }
            continue;
        }
        if r.kind.is_member() {
            // Interface member row: small kind icon, no rail.
            let color = if r.selected { focus } else { kind_color(r.kind) };
            let ix = r.x + 16.0;
            match r.kind {
                RowKind::Attribute => {
                    rect_fill(window, o, ix + 1.0, r.y - 4.0, 8.0, 8.0, 2.0, color);
                }
                RowKind::Operation => {
                    line_stroke(window, o, ix + 1.0, r.y, ix + 9.0, r.y, 2.0, color);
                    line_stroke(window, o, ix + 5.0, r.y - 4.0, ix + 5.0, r.y + 4.0, 2.0, color);
                }
                _ => {}
            }
            continue;
        }
        let kc = if r.selected {
            focus
        } else if r.kind == RowKind::Interface {
            interface_color()
        } else {
            kind_color(r.kind)
        };
        if r.can_fold {
            poly_fill(window, o, &fold_tri(r.folded, r.x, r.y), fold_color);
        }
        let ix = r.x + 16.0;
        match r.kind {
            RowKind::Package | RowKind::Subsystem => {
                rect_fill(window, o, ix, r.y - 5.0, 10.0, 10.0, 2.0, kc);
            }
            RowKind::Component => {
                circle_paint(window, o, ix + 5.0, r.y, 5.0, kc);
            }
            RowKind::Interface => {
                let role = r.role.unwrap_or(InterfaceRole::Provides);
                let rad = if r.selected { 5.6 } else { 5.0 };
                paint_interface_icon(window, o, role, ix + 5.0, r.y, rad, kc);
            }
            RowKind::Dependency | RowKind::Realize | RowKind::Attribute | RowKind::Operation => {}
        }
        let x1 = r.label_end + 8.0;
        line_stroke(
            window,
            o,
            x1,
            r.y,
            right - 8.0,
            r.y,
            if r.selected { 4.5 } else { 2.6 },
            kc,
        );
    }

    // dependency links (HSM transition-style lane + arrowhead)
    for pass_selected in [false, true] {
        for l in v_links {
            if l.selected != pass_selected {
                continue;
            }
            let tc = if l.selected { focus } else { rel_color(l.kind) };
            let dir = if l.target_y > l.source_y { 1.0 } else { -1.0 };
            let w = if l.selected { 3.2 } else { 1.5 };
            let halo = if l.selected { 11.0 } else { 7.0 };
            let ah = if l.selected { 5.5 } else { 4.0 };
            let alen = if l.selected { 9.0 } else { 7.0 };
            let start_x = l.start_x;
            let base_y = l.target_y - dir * (alen + 1.0);
            line_stroke(window, o, start_x, l.source_y, l.x, l.source_y, w, tc);
            line_stroke(
                window,
                o,
                l.x,
                l.source_y + dir * 6.0,
                l.x,
                base_y - dir * 1.0,
                halo,
                paper,
            );
            line_stroke(window, o, l.x, l.source_y, l.x, base_y, w, tc);
            let tri = [
                (l.x - ah, base_y),
                (l.x + ah, base_y),
                (l.x, l.target_y - dir * 1.0),
            ];
            match l.kind {
                RelKind::Dependency => poly_fill(window, o, &tri, tc),
                RelKind::Realize => {
                    poly_fill(window, o, &tri, paper);
                    let mut closed = tri.to_vec();
                    closed.push(tri[0]);
                    polyline_stroke(
                        window,
                        o,
                        &closed,
                        if l.selected { 2.8 } else { 1.8 },
                        tc,
                    );
                }
            }
        }
    }

    // selected row highlight on top
    if let Some(sr) = selected_row {
        if let Some(r) = v_rows.get(sr) {
            let top = r.y - ROW / 2.0;
            rect_fill(
                window,
                o,
                0.0,
                top,
                right,
                ROW,
                0.0,
                rgba(0xffb0203a),
            );
            rect_fill(window, o, 0.0, top, 4.0, ROW, 0.0, focus);
            rect_stroke(
                window,
                o,
                0.75,
                top + 0.75,
                right - 1.5,
                ROW - 1.5,
                1.5,
                focus,
            );
        }
    }
}

impl Render for UmlDiagramPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scroll = div()
            .id("uml-diagram-scroll")
            .size_full()
            .overflow_scroll()
            .bg(rgb(0x595959));

        let Some(doc) = self.doc.as_ref() else {
            return scroll
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xf0a0a0))
                        .text_size(px(15.0))
                        .child("No UML model open."),
                )
                .into_any_element();
        };

        let lay: Layout = layout::layout(doc, &self.folded);
        if lay.rows.is_empty() {
            let weak = cx.entity().downgrade();
            return scroll
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xc4c4c4))
                        .text_size(px(15.0))
                        .child("Empty UML model."),
                )
                .context_menu(move |menu, _, _| root_menu(menu, &weak, ""))
                .into_any_element();
        }

        let mut row_calcs: Vec<RowCalc> = Vec::new();
        let mut selected_row: Option<usize> = None;
        for (i, r) in lay.rows.iter().enumerate() {
            let x = MARGIN + r.depth as f32 * INDENT;
            let text_x = x + 32.0;
            let y = MARGIN + 10.0 + i as f32 * ROW;
            let selected = self.selected.as_deref() == Some(r.key.as_str());
            if selected {
                selected_row = Some(i);
            }
            let style = if matches!(
                r.kind,
                RowKind::Package | RowKind::Subsystem | RowKind::Dependency | RowKind::Realize
            ) {
                1
            } else {
                0
            };
            let label_w = measure_line(window, &r.label, style);
            let meta_w = measure_line(window, &r.meta, 0) * 0.82;
            let label_end = text_x + label_w + 4.0 + meta_w;
            row_calcs.push(RowCalc {
                y,
                x,
                text_x,
                label_end,
                key: r.key.clone(),
                kind: r.kind,
                role: r.role,
                label: r.label.clone(),
                meta: r.meta.clone(),
                target: r.target.clone(),
                can_fold: r.can_fold,
                folded: r.folded,
                parent_row: r.parent_row,
                selected,
            });
        }

        let label_max = row_calcs
            .iter()
            .map(|r| r.label_end)
            .fold(200.0f32, f32::max);
        let lane0 = label_max + 24.0;
        let content_w = (lane0 + (lay.lane_count as f32).max(1.0) * LANE_GAP + 16.0)
            .max(label_max + 40.0);
        let content_h = MARGIN * 2.0 + row_calcs.len() as f32 * ROW + 24.0;

        let link_calcs: Vec<LinkCalc> = lay
            .links
            .iter()
            .map(|l| LinkCalc {
                source_row: l.source_row,
                start_x: row_calcs[l.source_row].label_end + 6.0,
                x: lane0 + l.lane as f32 * LANE_GAP,
                source_y: row_calcs[l.source_row].y,
                target_y: row_calcs[l.target_row].y,
                kind: l.kind,
                selected: row_calcs[l.source_row].selected,
            })
            .collect();

        let dep_targets: Vec<(String, String)> = lay
            .rows
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    RowKind::Component | RowKind::Interface | RowKind::Subsystem
                )
            })
            .map(|r| (r.key.clone(), format!("{} · {}", r.kind.label(), r.label)))
            .collect();

        let rows_v = row_calcs.clone();
        let links_v = link_calcs.clone();
        let canvas_el = canvas(
            move |_, _, _| {},
            move |bounds, _, window, _cx| {
                paint_uml(window, bounds, &rows_v, &links_v, selected_row, content_w);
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

        // DOM text labels
        for rc in &row_calcs {
            let is_rel = rc.kind.is_relation();
            let name_color = if rc.selected {
                rgb(0xffd27f)
            } else if let Some(rk) = rc.kind.rel_kind() {
                rel_color(rk)
            } else {
                rgb(0xf0f0f0)
            };
            let meta_color = if rc.selected {
                rgb(0xffb020)
            } else {
                rgb(0xc4c4c4)
            };
            let bold = matches!(rc.kind, RowKind::Package | RowKind::Subsystem) || is_rel;
            let mut name = div()
                .text_size(px(FONT_SIZE))
                .text_color(name_color)
                .child(rc.label.clone());
            if bold {
                name = name.font_weight(FontWeight::BOLD);
            }
            inner = inner.child(
                h_flex()
                    .absolute()
                    .left(px(rc.text_x))
                    .top(px(rc.y - ROW / 2.0))
                    .h(px(ROW))
                    .items_center()
                    .gap_1()
                    .child(name)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(meta_color)
                            .child(rc.meta.clone()),
                    ),
            );
        }

        // row hit areas (HSM style transparent overlays)
        let weak_rows = cx.entity().downgrade();
        for (ri, rc) in row_calcs.iter().enumerate() {
            let key = rc.key.clone();
            let select_key = rc.key.clone();
            let right_key = rc.key.clone();
            let menu_key = rc.key.clone();
            let kind = rc.kind;
            let current_target = rc.target.clone();
            let source_key = rc
                .parent_row
                .map(|p| row_calcs[p].key.clone())
                .unwrap_or_default();
            let weak = weak_rows.clone();
            let targets = dep_targets.clone();
            let hit = div()
                .id(ElementId::Name(format!("uml-row-{}", ri).into()))
                .absolute()
                .left(px(0.0))
                .top(px(rc.y - ROW / 2.0))
                .w(px(content_w))
                .h(px(ROW))
                .hover(|s| s.bg(rgba(0xffffff24)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev, _, cx| {
                        cx.emit(UmlEvent::Select(select_key.clone()));
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_this, _ev, _, cx| {
                        cx.emit(UmlEvent::Select(right_key.clone()));
                    }),
                );
            let weak_sel = weak.clone();
            let sel_key = rc.key.clone();
            let hit: AnyElement = hit
                .context_menu(move |menu, window, cx| {
                    let _ = weak_sel.update(cx, |_this, cx| {
                        cx.emit(UmlEvent::Select(sel_key.clone()));
                    });
                    row_menu(
                        menu,
                        &weak,
                        &menu_key,
                        kind,
                        &targets,
                        &current_target,
                        &source_key,
                        window,
                        cx,
                    )
                })
                .into_any_element();
            let _ = key;
            inner = inner.child(hit);
        }

        // link hit areas: click / right-click on a dependency/realize link
        // selects the corresponding relation row and opens its menu.
        let weak_links = cx.entity().downgrade();
        for (li, l) in link_calcs.iter().enumerate() {
            let src = &row_calcs[l.source_row];
            let rel_key = src.key.clone();
            let kind = src.kind;
            let current_target = src.target.clone();
            let source_key = src
                .parent_row
                .map(|p| row_calcs[p].key.clone())
                .unwrap_or_default();
            let targets = dep_targets.clone();
            let weak = weak_links.clone();
            let mk = |left: f32, top: f32, w: f32, h: f32, suffix: &str| -> AnyElement {
                let left_key = rel_key.clone();
                let right_key = rel_key.clone();
                let menu_key = rel_key.clone();
                let weak_sel = weak.clone();
                let sel_key = rel_key.clone();
                let targets = targets.clone();
                let current_target = current_target.clone();
                let source_key = source_key.clone();
                let weak = weak.clone();
                div()
                    .id(ElementId::Name(format!("uml-link-{}-{}", li, suffix).into()))
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w.max(4.0)))
                    .h(px(h.max(10.0)))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_this, _ev, _, cx| {
                            cx.emit(UmlEvent::Select(left_key.clone()));
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_this, _ev, _, cx| {
                            cx.emit(UmlEvent::Select(right_key.clone()));
                        }),
                    )
                    .context_menu(move |menu, window, cx| {
                        let _ = weak_sel.update(cx, |_this, cx| {
                            cx.emit(UmlEvent::Select(sel_key.clone()));
                        });
                        row_menu(
                            menu,
                            &weak,
                            &menu_key,
                            kind,
                            &targets,
                            &current_target,
                            &source_key,
                            window,
                            cx,
                        )
                    })
                    .into_any_element()
            };
            let y_min = l.source_y.min(l.target_y);
            let dy = (l.target_y - l.source_y).abs();
            inner = inner
                .child(mk(
                    l.x - 5.0,
                    y_min,
                    10.0,
                    dy.max(12.0),
                    "v",
                ))
                .child(mk(
                    l.start_x,
                    l.source_y - 5.0,
                    (l.x - l.start_x).max(8.0),
                    10.0,
                    "h",
                ))
                .child(mk(l.x - 10.0, l.target_y - 10.0, 20.0, 20.0, "a"));
        }

        // fold hit areas on top
        for rc in &row_calcs {
            if !rc.can_fold {
                continue;
            }
            let key = rc.key.clone();
            inner = inner.child(
                div()
                    .id(ElementId::Name(format!("uml-fold-{}", rc.key).into()))
                    .absolute()
                    .left(px(rc.x - 4.0))
                    .top(px(rc.y - ROW / 2.0))
                    .w(px(20.0))
                    .h(px(ROW))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_this, _ev, _, cx| {
                            cx.emit(UmlEvent::ToggleFold(key.clone()));
                            cx.stop_propagation();
                        }),
                    ),
            );
        }

        // legend: interface shapes + dependency transition
        inner = inner.child(
            h_flex()
                .absolute()
                .left(px(MARGIN))
                .bottom(px(4.0))
                .gap_3()
                .text_size(px(11.0))
                .text_color(rgb(0xc4c4c4))
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .w(px(9.0))
                                .h(px(9.0))
                                .rounded(px(4.5))
                                .bg(interface_color()),
                        )
                        .child("provides interface"),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .w(px(9.0))
                                .h(px(6.0))
                                .border_l_1()
                                .border_r_1()
                                .border_b_1()
                                .border_color(interface_color()),
                        )
                        .child("requires interface"),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(dependency_color())
                                .child("▶"),
                        )
                        .child("dependency"),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(realize_color())
                                .child("▷"),
                        )
                        .child("realize"),
                ),
        );

        let weak = cx.entity().downgrade();
        scroll
            .child(inner)
            .context_menu(move |menu, _, _| root_menu(menu, &weak, ""))
            .into_any_element()
    }
}
