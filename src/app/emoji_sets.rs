//! The user's custom emoji sets: the tabs of the emoji panel (`emojipanel.rs`) and the longer
//! reaction picker of a message's menu (Premium for custom emoji). Menus are free functions, so
//! what they need is published through the egui context once a frame, as `custom_emoji.rs` does.

use std::sync::Arc;

use super::*;
use crate::backend::StickerSetInfo;

/// Sets whose emoji the reaction picker offers, and how many emoji at most.
const POOL_SETS: usize = 3;
const POOL_MAX: usize = 60;

#[derive(Default)]
pub(super) struct EmojiSets {
    /// Installed custom emoji sets; their emoji arrive one set at a time.
    pub(super) sets: Vec<StickerSetInfo>,
    /// Trending (not-installed) custom emoji sets, shown after the installed ones in the panel.
    pub(super) featured: Vec<StickerSetInfo>,
    /// The list was asked for once this session.
    requested: bool,
    /// The featured list was asked for once this session.
    requested_featured: bool,
    /// Sets already asked for.
    asked: HashSet<i64>,
}

/// What the message menu's picker offers beyond the quick reactions.
#[derive(Clone, Default)]
struct Pool {
    premium: bool,
    /// (document id, fallback emoji) of the first sets.
    custom: Arc<Vec<(i64, String)>>,
}

fn pool_slot() -> egui::Id {
    egui::Id::unique("reaction-pool")
}

fn wanted_slot() -> egui::Id {
    egui::Id::unique("reaction-pool-wanted")
}

fn large_slot() -> egui::Id {
    egui::Id::unique("large-emoji")
}

/// Messages of one to three emoji are drawn large (Settings → Chat Settings).
pub(super) fn large_emoji(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(large_slot())).unwrap_or(true)
}

impl App {
    /// Asks for the list of sets once.
    pub(super) fn request_emoji_sets(&mut self) {
        if !self.emoji_sets.requested {
            self.emoji_sets.requested = true;
            self.send(Cmd::LoadEmojiSets);
        }
    }

    /// Asks for the trending custom emoji sets once.
    pub(super) fn request_featured_emoji(&mut self) {
        if !self.emoji_sets.requested_featured {
            self.emoji_sets.requested_featured = true;
            self.send(Cmd::LoadFeaturedEmoji);
        }
    }

    /// Asks for one set's emoji once.
    pub(super) fn load_emoji_set(&mut self, id: i64) {
        if self.emoji_sets.asked.insert(id) {
            self.send(Cmd::LoadEmojiSet(id));
        }
    }

    /// Once a frame: publishes the settings and the reaction pool for the free functions, and
    /// loads the sets when the picker was opened.
    pub(super) fn emoji_sets_frame(&mut self, ctx: &egui::Context) {
        let custom: Vec<(i64, String)> = self.emoji_sets.sets.iter().take(POOL_SETS).flat_map(|s| s.stickers.iter().cloned()).take(POOL_MAX).collect();
        let pool = Pool { premium: self.profile.premium, custom: Arc::new(custom) };
        let wanted = ctx.data_mut(|d| {
            d.insert_temp(large_slot(), self.settings.large_emoji);
            d.insert_temp(pool_slot(), pool);
            d.remove_temp::<bool>(wanted_slot()).unwrap_or(false)
        });
        if wanted && self.profile.premium {
            self.request_emoji_sets();
            let ids: Vec<i64> = self.emoji_sets.sets.iter().take(POOL_SETS).map(|s| s.id).collect();
            ids.into_iter().for_each(|id| self.load_emoji_set(id));
        }
    }

    pub(super) fn emoji_sets_event(&mut self, ev: Ev) {
        match ev {
            Ev::EmojiSets(sets) => {
                // Sets already listed keep their emoji until the new list is filled in.
                let old = std::mem::take(&mut self.emoji_sets.sets);
                self.emoji_sets.sets = sets
                    .into_iter()
                    .map(|mut s| {
                        if let Some(o) = old.iter().find(|o| o.id == s.id) {
                            s.stickers = o.stickers.clone();
                        }
                        s
                    })
                    .collect();
                // The first set's emoji are its tab's picture.
                let firsts: Vec<i64> = self.emoji_sets.sets.iter().map(|s| s.id).collect();
                firsts.into_iter().for_each(|id| self.load_emoji_set(id));
            }
            Ev::EmojiSet(set) => {
                if let Some(s) = self.emoji_sets.sets.iter_mut().find(|s| s.id == set.id).or_else(|| self.emoji_sets.featured.iter_mut().find(|s| s.id == set.id)) {
                    *s = set;
                }
            }
            Ev::FeaturedEmoji(sets) => {
                // Drop any that turned out to be installed since (listed in both would duplicate).
                let installed: HashSet<i64> = self.emoji_sets.sets.iter().map(|s| s.id).collect();
                self.emoji_sets.featured = sets.into_iter().filter(|s| !installed.contains(&s.id)).collect();
            }
            _ => {}
        }
    }

    /// An account switch: another account has other sets.
    pub(super) fn reset_emoji_sets(&mut self) {
        self.emoji_sets = EmojiSets::default();
    }
}

/// The reactions of a message's menu: the quick ones in a row and a button that opens the rest,
/// with the user's custom emoji for Premium.
pub(super) fn reaction_picker(ui: &mut Ui, id: i32, action: &mut Option<Action>) {
    let open_id = ui.scope_id().with(("more-reactions", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for e in emoji::QUICK_REACTIONS.iter().take(6) {
            if ui.add(egui::Button::new(egui::RichText::new(*e).size(18.0)).frame(false)).clicked() {
                *action = Some(Action::React(id, (*e).to_owned()));
            }
        }
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 8.0, glass::veil(24));
        }
        icons::draw(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), if open { Icon::ChevronUp } else { Icon::ChevronDown }, ink_dim());
        if resp.on_hover_text(l!("Більше реакцій", "More reactions")).clicked() {
            open = !open;
        }
    });
    ui.data_mut(|d| d.insert_temp(open_id, open));
    if !open {
        return;
    }
    let pool = ui.ctx().data(|d| d.get_temp::<Pool>(pool_slot())).unwrap_or_default();
    ui.ctx().data_mut(|d| d.insert_temp(wanted_slot(), true));
    let side = 28.0;
    let cols = 7;
    egui::ScrollArea::vertical().id_salt(("more-reactions-scroll", id)).max_height(180.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for row in emoji::STANDARD_REACTIONS.chunks(cols) {
            ui.horizontal(|ui| {
                for e in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, glass::veil(24));
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, *e, FontId::proportional(18.0), ink());
                    if resp.clicked() {
                        *action = Some(Action::React(id, (*e).to_owned()));
                    }
                }
            });
        }
        ui.add_space(4.0);
        if !pool.premium {
            let hint = l!("Власні емодзі як реакції — з Telegram Premium", "Custom emoji reactions need Telegram Premium");
            ui.add(egui::Label::new(egui::RichText::new(hint).size(12.0).color(ink_dim())).wrap());
            return;
        }
        if pool.custom.is_empty() {
            return;
        }
        ui.label(egui::RichText::new(l!("Власні емодзі", "Custom emoji")).size(12.0).color(ink_dim()));
        for row in pool.custom.chunks(cols) {
            ui.horizontal(|ui| {
                for (doc, _) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, glass::veil(24));
                    }
                    custom_emoji::paint_chip(ui.painter(), *doc, r.shrink(3.0));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        *action = Some(Action::React(id, Reaction::custom_key(*doc)));
                    }
                }
            });
        }
    });
}
