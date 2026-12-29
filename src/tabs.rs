//! Slanted, overlapping tabs in the style of Sublime Text 3. Used by files and terminals.
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke};

pub const COLORS: [(&str, u32); 8] = [("Red", 0xd07277), ("Orange", 0xd9925b), ("Yellow", 0xdec184), ("Green", 0xa1c181),
    ("Teal", 0x6eb4bf), ("Blue", 0x73ade9), ("Purple", 0xb477cf), ("Pink", 0xe58fb4)];

pub fn rgb(c: u32) -> Color32 { Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) }

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Draws many small shapes that rarely change, like a minimap. They are turned into triangles only
/// when `key` changes; other frames reuse them, so scrolling does not pay for them again.
pub fn cached(painter: &egui::Painter, id: impl std::hash::Hash, key: impl std::hash::Hash, draw: impl FnOnce(&mut Vec<egui::Shape>)) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let ctx = painter.ctx();
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    ctx.pixels_per_point().to_bits().hash(&mut h);
    let (key, id) = (h.finish(), egui::Id::new(id));
    let old = ctx.data(|d| d.get_temp::<std::sync::Arc<(u64, egui::Mesh)>>(id)).filter(|c| c.0 == key);
    let mesh = old.unwrap_or_else(|| {
        let mut shapes = Vec::new();
        draw(&mut shapes);
        let options = ctx.tessellation_options(|o| *o);
        let mut t = egui::epaint::Tessellator::new(ctx.pixels_per_point(), options, [1, 1], Vec::new());
        let mut mesh = egui::Mesh::default();
        for s in shapes { t.tessellate_shape(s, &mut mesh); }
        let made = std::sync::Arc::new((key, mesh));
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    painter.add(egui::Shape::mesh(mesh.1.clone()));
}

pub struct Tab { pub id: egui::Id, pub title: String, pub dirty: bool, pub color: Option<Color32>, pub path: Option<String>, pub movable: bool }

pub enum Action { Select(usize), Close(usize), CloseOthers(usize), Color(usize, Option<Color32>), Move(usize, usize), Other(usize), Drop(usize, Pos2), New }

const RADIUS: f32 = 7.0;
const HEIGHT: f32 = 33.0;

/// Rounded top corners, and bottom corners that curve outwards into the area below. Left to right.
fn outline(r: Rect) -> Vec<Pos2> {
    let mut points = Vec::with_capacity(36);
    let mut arc = |cx: f32, cy: f32, from: f32, to: f32| for k in 0..=8 {
        let a = (from + (to - from) * k as f32 / 8.0).to_radians();
        points.push(pos2(cx + RADIUS * a.cos(), cy + RADIUS * a.sin()));
    };
    arc(r.left() - RADIUS, r.bottom() - RADIUS, 90.0, 0.0);
    arc(r.left() + RADIUS, r.top() + RADIUS, 180.0, 270.0);
    arc(r.right() - RADIUS, r.top() + RADIUS, 270.0, 360.0);
    arc(r.right() + RADIUS, r.bottom() - RADIUS, 180.0, 90.0);
    points
}

/// `front` is the color of the area below, so the active tab joins it. `reserve` keeps room on the right.
pub fn strip(ui: &mut egui::Ui, salt: &str, tabs: &[Tab], active: usize, front: Color32, reserve: f32) -> Option<Action> {
    let mut action = None;
    let v = ui.visuals().clone();
    let font = egui::FontId::proportional(13.0);
    let avail = (ui.available_width() - reserve).max(100.0);
    let n = tabs.len() as f32;
    let mut widths: Vec<f32> = tabs.iter().map(|t| {
        let text = ui.painter().layout_no_wrap(t.title.clone(), font.clone(), v.text_color()).size().x;
        (text + 44.0).clamp(110.0, 240.0)
    }).collect();
    let extra = RADIUS * 2.0 + 40.0; // margins and the + button
    let total = |w: &[f32]| w.iter().sum::<f32>() + extra;
    if total(&widths) > avail {
        // shrink to fit, then scroll
        let each = ((avail - extra) / n.max(1.0)).max(80.0);
        for w in &mut widths { *w = w.min(each); }
    }
    egui::ScrollArea::horizontal().id_salt(salt).max_width(avail).drag_to_scroll(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        let (area, back) = ui.allocate_exact_size(vec2(total(&widths).max(avail), HEIGHT), egui::Sense::click());
        ui.painter().rect_filled(area, 0.0, v.panel_fill);
        ui.painter().hline(area.x_range(), area.bottom() - 0.5, v.widgets.noninteractive.bg_stroke);
        if back.double_clicked() { action = Some(Action::New); }
        let mut rects = Vec::with_capacity(tabs.len());
        let mut x = area.left() + RADIUS + 1.0;
        for w in &widths {
            rects.push(Rect::from_min_size(pos2(x, area.top() + 4.0), vec2(*w, HEIGHT - 4.0)));
            x += w;
        }
        let plus = Rect::from_center_size(pos2(x + RADIUS + 16.0, area.center().y + 2.0), vec2(24.0, 22.0));
        // bring the active tab into view when it changes or moves
        if let Some((t, r)) = tabs.get(active).zip(rects.get(active)) {
            let key = ui.id().with((salt, "shown"));
            let now = (t.id, active);
            if ui.data(|d| d.get_temp::<(egui::Id, usize)>(key)) != Some(now) {
                ui.scroll_to_rect(r.expand2(vec2(RADIUS, 0.0)), None);
                ui.data_mut(|d| d.insert_temp(key, now));
            }
        }
        // the active tab is drawn last, so its curved corners lie over the neighbors
        let order = (0..tabs.len()).filter(|&i| i != active).chain((active < tabs.len()).then_some(active));
        for i in order {
            let (t, r, on) = (&tabs[i], rects[i], i == active);
            let id = ui.id().with((salt, t.id));
            let hit = ui.interact(r, id, egui::Sense::click_and_drag());
            let close = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), vec2(17.0, 17.0));
            let x_hit = ui.interact(close, id.with("x"), egui::Sense::click());
            let hovered = hit.hovered() || x_hit.hovered();
            // dragging: swap with a neighbor once the pointer passes its middle
            if hit.drag_started_by(egui::PointerButton::Primary) { action = Some(Action::Select(i)); }
            else if hit.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = hit.interact_pointer_pos() {
                    if i + 1 < rects.len() && p.x > rects[i + 1].center().x { action = Some(Action::Move(i, i + 1)); }
                    else if i > 0 && p.x < rects[i - 1].center().x { action = Some(Action::Move(i, i - 1)); }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            // released somewhere else: the file tabs can change sides this way
            if t.movable && hit.drag_stopped() {
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) { action = Some(Action::Drop(i, p)); }
            }
            if on {
                let fill = t.color.map_or(front, |c| mix(front, c, 0.25));
                let points = outline(r);
                let mut mesh = egui::Mesh::default();
                for (k, p) in points.iter().enumerate() {
                    mesh.colored_vertex(*p, fill);
                    mesh.colored_vertex(pos2(p.x, r.bottom()), fill);
                    if k > 0 {
                        let b = (k * 2) as u32;
                        mesh.add_triangle(b - 2, b - 1, b);
                        mesh.add_triangle(b - 1, b + 1, b);
                    }
                }
                ui.painter().add(egui::Shape::mesh(mesh));
                ui.painter().add(egui::Shape::line(points, Stroke::new(1.0_f32, v.window_stroke.color)));
                ui.painter().hline(r.left() - RADIUS + 1.0..=r.right() + RADIUS - 1.0, r.bottom() - 0.5, Stroke::new(1.5_f32, fill));
                ui.painter().hline(r.left() + RADIUS..=r.right() - RADIUS, r.top() + 1.0, Stroke::new(2.0_f32, t.color.unwrap_or_else(crate::theme::accent)));
            } else {
                let body = r.shrink2(vec2(2.0, 3.0));
                let base = mix(v.panel_fill, front, if hovered { 0.9 } else { 0.4 });
                ui.painter().rect_filled(body, 6.0, t.color.map_or(base, |c| mix(base, c, 0.22)));
                if let Some(c) = t.color { ui.painter().hline(body.left() + 6.0..=body.right() - 6.0, body.top() + 1.0, Stroke::new(2.0_f32, c)); }
            }
            let color = if on { v.strong_text_color() } else { v.widgets.inactive.fg_stroke.color };
            let clip = Rect::from_min_max(pos2(r.left() + 12.0, r.top()), pos2(close.left() - 3.0, r.bottom()));
            ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()))
                .text(pos2(clip.left(), r.center().y), egui::Align2::LEFT_CENTER, &t.title, font.clone(), color);
            if x_hit.hovered() { ui.painter().rect_filled(close, 4.0, v.widgets.hovered.weak_bg_fill); }
            if t.dirty && !x_hit.hovered() { ui.painter().circle_filled(close.center(), 3.5, crate::theme::accent()); }
            else if on || hovered { ui.painter().text(close.center(), egui::Align2::CENTER_CENTER, "×", egui::FontId::proportional(15.0), color); }
            if x_hit.clicked() || hit.middle_clicked() { action = Some(Action::Close(i)); }
            else if hit.clicked() { action = Some(Action::Select(i)); }
            hit.on_hover_text(&t.title).context_menu(|ui| {
                ui.label("Tab color");
                ui.horizontal(|ui| for (name, c) in COLORS {
                    let (s, r) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::click());
                    ui.painter().circle_filled(s.center(), 7.0, rgb(c));
                    if r.on_hover_text(name).clicked() { action = Some(Action::Color(i, Some(rgb(c)))); ui.close_menu(); }
                });
                if ui.button("No color").clicked() { action = Some(Action::Color(i, None)); ui.close_menu(); }
                ui.separator();
                if t.movable && ui.button("Move to other side").clicked() { action = Some(Action::Other(i)); ui.close_menu(); }
                if ui.button("Close").clicked() { action = Some(Action::Close(i)); ui.close_menu(); }
                if let Some(p) = &t.path {
                    if ui.button("Copy full path").clicked() { ui.ctx().copy_text(p.clone()); ui.close_menu(); }
                }
                if ui.button("Close others").clicked() { action = Some(Action::CloseOthers(i)); ui.close_menu(); }
            });
        }
        let add = ui.interact(plus, ui.id().with((salt, "new")), egui::Sense::click());
        if add.hovered() { ui.painter().rect_filled(plus, 5.0, v.widgets.hovered.weak_bg_fill); }
        ui.painter().text(plus.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(17.0), v.widgets.inactive.fg_stroke.color);
        if add.clicked() { action = Some(Action::New); }
    });
    action
}
