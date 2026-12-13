//! Accessibility: names for custom-painted rows (AccessKit reads them to screen readers) and the
//! keyboard glue egui lacks — Esc closing a menu before anything under it, arrows entering an
//! open menu, and a visible focus ring on every focusable widget while navigating by keyboard.

use eframe::egui::{self, Key, Modifiers, Response, Role, StrokeKind, WidgetInfo};

use super::{App, l, lf, lp};
use crate::backend::{ChatInfo, Msg};
use crate::glass;

impl App {
    /// Start of the frame, before `hotkeys`: an open popup takes Esc first, so one press closes the
    /// menu and not also the chat under it.
    pub(super) fn a11y_keys(&self, ctx: &egui::Context) {
        let (nav, pointer) = ctx.input(|i| {
            let nav = [Key::Tab, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|k| i.key_pressed(*k));
            (nav, i.pointer.any_pressed())
        });
        if pointer {
            glass::set_keyboard(false);
        } else if nav && !ctx.input(|i| i.modifiers.command || i.modifiers.alt) {
            glass::set_keyboard(true);
        }
        if egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            egui::Popup::close_all(ctx);
        }
        trap_focus(ctx);
    }

    /// End of the frame, when every widget has its rect: arrows step into an open menu that has no
    /// focus yet, and the focused widget gets its ring.
    pub(super) fn a11y_after(&self, ctx: &egui::Context) {
        let focused = ctx.memory(|m| m.focused());
        if focused.is_none() && egui::Popup::is_any_open(ctx) {
            let (down, up) = ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp)));
            if (down || up)
                && let Some(id) = menu_item(ctx, down)
            {
                ctx.memory_mut(|m| m.request_focus(id));
                glass::set_keyboard(true);
            }
        }
        // Text fields draw their own focus outline.
        if !glass::keyboard() || ctx.text_edit_focused() {
            return;
        }
        let Some(w) = focused.and_then(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).copied())) else { return };
        if !w.visible || w.interact_rect.area() <= 0.0 {
            return;
        }
        // Just outside the widget, so the glass rim under it doesn't swallow the ring.
        let r = w.interact_rect.expand(1.5);
        let radius = (r.height() / 2.0).min(20.0);
        ctx.layer_painter(w.layer_id).rect_stroke(r, radius, egui::Stroke::new(2.5, glass::ACCENT), StrokeKind::Outside);
    }
}

/// The topmost box open over the window, as the last pass drew it.
struct Modal {
    backdrop: egui::Id,
    /// Its controls in Tab order, menus opened from it included.
    items: Vec<egui::Id>,
}

/// Boxes open over the window, oldest first: each backdrop with where focus was before it
/// opened; and the last control focused inside the top one.
#[derive(Clone, Default)]
struct Trap {
    open: Vec<(egui::Id, Option<egui::Id>)>,
    inside: Option<egui::Id>,
}

fn trap_key() -> egui::Id {
    egui::Id::unique("a11y-modal-trap")
}

/// Whether a box covers the window: hotkeys and Esc then belong to it, not to the chat under it.
pub(super) fn modal_shown(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Trap>(trap_key())).is_some_and(|t| !t.open.is_empty())
}

/// Every box over the window starts with a backdrop: a rect over the whole window that catches
/// clicks but is no control. Whatever comes after the last one, on its layer and above, is the box.
fn top_modal(ctx: &egui::Context) -> Option<Modal> {
    let screen = ctx.content_rect();
    let order: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    ctx.viewport(|v| {
        let w = &v.prev_pass.widgets;
        let mut layers: Vec<egui::LayerId> = w.layer_ids().collect();
        layers.sort_by_key(|l| (l.order, order.iter().position(|x| x == l)));
        let backdrop = |r: &egui::WidgetRect| {
            r.sense.senses_click() && !r.sense.is_focusable() && r.interact_rect.intersect(screen).area() >= screen.area() * 0.95
        };
        let (at, k, id) = layers
            .iter()
            .enumerate()
            .flat_map(|(at, l)| w.get_layer(*l).enumerate().map(move |(k, r)| (at, k, r)))
            .filter(|(_, _, r)| backdrop(r))
            .last()
            .map(|(at, k, r)| (at, k, r.id))?;
        let items = layers[at..]
            .iter()
            .enumerate()
            .flat_map(|(n, l)| w.get_layer(*l).skip(if n == 0 { k + 1 } else { 0 }))
            .filter(|r| r.enabled && r.visible && r.sense.is_focusable())
            .map(|r| r.id)
            .collect();
        Some(Modal { backdrop: id, items })
    })
}

/// Keeps keyboard focus inside the topmost box: Tab wraps around its controls instead of walking
/// on to the chat behind it, focus left behind is pulled in, and when the box closes focus goes
/// back to the control that opened it.
fn trap_focus(ctx: &egui::Context) {
    let mut trap = ctx.data(|d| d.get_temp::<Trap>(trap_key())).unwrap_or_default();
    let focused = ctx.memory(|m| m.focused());
    let alive = |id: egui::Id| ctx.viewport(|v| v.prev_pass.widgets.contains(id));
    while let Some(&(backdrop, back)) = trap.open.last()
        && !alive(backdrop)
    {
        trap.open.pop();
        trap.inside = None;
        // Esc clears focus, and a Close button that was pressed is gone with its box.
        if focused.is_none_or(|f| !alive(f))
            && let Some(back) = back.filter(|b| alive(*b))
        {
            ctx.memory_mut(|m| m.request_focus(back));
        }
    }
    let modal = top_modal(ctx);
    if let Some(m) = &modal
        && !trap.open.iter().any(|(b, _)| *b == m.backdrop)
    {
        trap.open.push((m.backdrop, focused.filter(|f| !m.items.contains(f))));
        trap.inside = None;
    }
    if let Some(Modal { items, .. }) = modal.filter(|m| !m.items.is_empty()) {
        let at = focused.and_then(|f| items.iter().position(|x| *x == f));
        let (tab, back) = ctx.input(|i| (i.key_pressed(Key::Tab) && (i.modifiers.is_none() || i.modifiers.shift_only()), i.modifiers.shift));
        let (first, last) = (items[0], items[items.len() - 1]);
        let target = match at {
            Some(0) if tab && back => Some(last),
            Some(k) if tab && !back && k + 1 == items.len() => Some(first),
            Some(_) => None,
            None if tab => Some(if back { last } else { first }),
            // Focus behind the box (where it was when the box opened, or moved by arrows).
            None => focused.filter(|f| alive(*f)).map(|_| trap.inside.filter(|i| items.contains(i)).unwrap_or(first)),
        };
        if at.is_some() {
            trap.inside = focused;
        }
        match (target, focused) {
            (Some(t), _) if tab || glass::keyboard() => ctx.memory_mut(|m| {
                m.request_focus(t);
                // egui already read this Tab as a step: drop it, or the step would leave the target.
                m.move_focus(egui::FocusDirection::None);
            }),
            // A pointer user's text field behind the box must not keep taking keys.
            (Some(_), Some(f)) => ctx.memory_mut(|m| m.surrender_focus(f)),
            _ => {}
        }
    }
    ctx.data_mut(|d| d.insert_temp(trap_key(), trap));
}

/// The first (or last) focusable item of the topmost open menu.
fn menu_item(ctx: &egui::Context, first: bool) -> Option<egui::Id> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| l.order == egui::Order::Foreground).collect());
    ctx.viewport(|v| {
        layers.iter().rev().find_map(|layer| {
            let mut items = v.this_pass.widgets.get_layer(*layer).filter(|w| w.enabled && w.visible && w.sense.is_focusable());
            if first { items.next() } else { items.last() }.map(|w| w.id)
        })
    })
}

/// Keeps the keyboard-focused row on screen inside its scroll area.
fn follow(resp: &Response) {
    if resp.gained_focus() && glass::keyboard() {
        resp.scroll_to_me(None);
    }
}

/// A chat list row: name, unread count and the last message, as Telegram Desktop announces it.
pub(super) fn describe_chat(resp: &Response, chat: &ChatInfo, selected: bool) {
    follow(resp);
    resp.widget_info(|| {
        let mut label = chat.title.clone();
        if chat.unread > 0 {
            let n = chat.unread;
            label += ", ";
            label += &lp!(n, ["{n} непрочитане", "{n} непрочитані", "{n} непрочитаних"], ["{n} unread message", "{n} unread messages"]);
        } else if chat.unread_mark {
            label += ", ";
            label += l!("позначено непрочитаним", "marked as unread");
        }
        if !chat.last_text.is_empty() {
            let text = chat.last_text.replace('\n', " ");
            label += ". ";
            label += &lf!("Останнє: {text}", "Last message: {text}");
        }
        WidgetInfo::selected(Role::ListItem, true, selected, label)
    });
}

/// A message bubble: author, text (or what the media is) and time.
pub(super) fn describe_msg(resp: &Response, m: &Msg) {
    follow(resp);
    resp.widget_info(|| {
        let who = super::author(m, "");
        let text = super::chatview::preview(m);
        let time = &m.time;
        WidgetInfo::labeled(Role::ListItem, true, lf!("{who}: {text}. Надіслано о {time}", "{who}: {text}. Sent at {time}"))
    });
}

/// Glass buttons that can't be pressed only sense hover.
fn active(resp: &Response) -> bool {
    resp.enabled() && resp.sense.senses_click()
}

/// A hand-painted row or tile that does something when pressed.
pub(super) fn button(resp: &Response, label: &str) {
    follow(resp);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, active(resp), label));
}

/// One choice of a pick-one group (colours, wallpapers, a list of options), with the picked one marked.
pub(super) fn radio(resp: &Response, on: bool, label: &str) {
    follow(resp);
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, active(resp), on, label));
}

/// A row with an on/off switch.
pub(super) fn check(resp: &Response, on: bool, label: &str) {
    follow(resp);
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, active(resp), on, label));
}

/// A row that folds a list open or shut, read out with whether it is open.
pub(super) fn expander(resp: &Response, open: bool, label: &str) {
    button(resp, label);
    resp.ctx.accesskit_node_builder(resp.id, |node| node.set_expanded(open));
}

/// `radio` in a chain: a glass capsule whose accent shows the picked option.
pub(super) fn picked(resp: Response, on: bool, label: &str) -> Response {
    radio(&resp, on, label);
    resp
}

/// `check` in a chain: a glass capsule whose accent shows it is on.
pub(super) fn toggled(resp: Response, on: bool, label: &str) -> Response {
    check(&resp, on, label);
    resp
}

/// `button` in a chain: a fuller name than the icon or word on it, such as what a row's
/// Delete deletes, so a list of rows doesn't read as the same button over and over.
pub(super) fn named(resp: Response, label: &str) -> Response {
    button(&resp, label);
    resp
}

/// A name for a stock widget that has none of its own, such as a combo box without a label,
/// which otherwise reads only its value.
pub(super) fn name(resp: &Response, label: &str) {
    resp.ctx.accesskit_node_builder(resp.id, |node| node.set_label(label));
}

/// A dialog's title read out as its heading; custom-painted boxes have no window title of their own.
pub(super) fn title(ui: &egui::Ui, rect: egui::Rect, id: &str, text: &str) {
    let resp = ui.interact(rect, ui.scope_id().with((id, "a11y-title")), egui::Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
}
