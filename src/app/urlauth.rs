//! Logging in to websites with Telegram: a "Log in" button or a link to one of the server's
//! `url_auth_domains` asks "Log in to <domain> as <name>?", as in Telegram Desktop. The domain
//! comes from the server's answer, never from the button, and nothing is accepted by itself.

use super::*;
use crate::backend::{UrlAuthAsk, UrlAuthFrom};

struct UrlAuthState {
    ask: UrlAuthAsk,
    write: bool,
    share_phone: bool,
    picked_code: Option<String>,
}

#[derive(Default)]
pub(super) struct UrlAuth {
    /// Hosts whose links ask the server first (lower case).
    domains: Vec<String>,
    requested: bool,
    /// The question on screen and the user's choices.
    ask: Option<UrlAuthState>,
}

/// The lower-case host of an http(s) link.
fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    // `user@host` must not pass for `user`.
    let host = host.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_lowercase())
}

impl UrlAuth {
    /// A link that goes through `requestUrlAuth`.
    fn covers(&self, url: &str) -> bool {
        host(url).is_some_and(|h| self.domains.contains(&h))
    }
}

impl App {
    pub(super) fn url_auth_load(&mut self) {
        if !self.url_auth.requested {
            self.url_auth.requested = true;
            self.send(Cmd::LoadUrlAuthDomains);
        }
    }

    /// A link from a message: `false` when it isn't a login link and should open as usual.
    pub(super) fn url_auth_link(&mut self, url: &str) -> bool {
        if !self.url_auth.covers(url) {
            return false;
        }
        self.send(Cmd::RequestUrlAuth { from: UrlAuthFrom::Link, url: url.to_owned() });
        true
    }

    pub(super) fn url_auth_button(&mut self, peer: PeerId, msg: i32, button_id: i32, url: String) {
        self.send(Cmd::RequestUrlAuth { from: UrlAuthFrom::Button { peer, msg, button_id }, url });
    }

    pub(super) fn url_auth_event(&mut self, ev: Ev) {
        match ev {
            Ev::UrlAuthDomains(domains) => self.url_auth.domains = domains,
            Ev::UrlAuthAsk(ask) => {
                // The name in the question comes with the own profile.
                if self.profile.first.is_empty() {
                    self.send(Cmd::LoadProfile);
                }
                self.url_auth.ask = Some(UrlAuthState { ask, write: true, share_phone: false, picked_code: None });
            }
            Ev::UrlAuthOpen(url) => self.url_auth_open(&url),
            _ => {}
        }
    }

    fn url_auth_open(&mut self, url: &str) {
        if self.demo {
            // No browser from the demo: show where it would go.
            self.toast = Some((lf!("Відкрилося б: {url}", "Would open: {url}"), 0.0, false));
        } else {
            self.open_link(url);
        }
    }

    pub(super) fn url_auth_view(&mut self, ui: &mut Ui) {
        let Some(st) = &mut self.url_auth.ask else { return };
        let me = format!("{} {}", self.profile.first, self.profile.last).trim().to_owned();
        let domain = &st.ask.domain;
        let title = if me.is_empty() { lf!("Увійти на {domain}?", "Log in to {domain}?") } else { lf!("Увійти на {domain} як {me}?", "Log in to {domain} as {me}?") };
        let bot = &st.ask.bot_name;
        let body = if st.ask.request_phone {
            lf!(
                "{bot} передасть сайту {domain} ваше ім'я, ім'я користувача й фото профілю. Сайт також просить ваш номер телефону.",
                "{bot} will give {domain} your name, username and profile photo. The site also asks for your phone number."
            )
        } else {
            lf!(
                "{bot} передасть сайту {domain} ваше ім'я, ім'я користувача й фото профілю. Номер телефону сайт не отримає.",
                "{bot} will give {domain} your name, username and profile photo. The site won't get your phone number."
            )
        };
        let meta = [st.ask.browser.as_str(), st.ask.platform.as_str(), st.ask.region.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let details = if st.ask.ip.is_empty() { meta } else if meta.is_empty() { st.ask.ip.clone() } else { format!("{meta} ({})", st.ask.ip) };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("url-auth-bg"), Sense::CLICK);
        let extra_h = (if details.is_empty() { 0.0 } else { 24.0 })
            + (if st.ask.write_access { 26.0 } else { 0.0 })
            + (if st.ask.request_phone { 26.0 } else { 0.0 })
            + (if st.ask.match_codes.is_empty() { 0.0 } else { 62.0 });
        let panel = Rect::from_center_size(screen.center(), vec2((screen.width() - 32.0).min(430.0), (200.0_f32 + extra_h).min(screen.height() - 40.0)));
        glass::glass(ui.painter(), panel, Glass::panel(24.0).with_shadow());
        let inner = panel.shrink(20.0);
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        child.spacing_mut().item_spacing.y = 8.0;
        child.label(egui::RichText::new(title).size(17.0).color(ink()).strong());
        child.label(egui::RichText::new(body).size(13.5).color(ink_dim()));
        if !details.is_empty() {
            child.label(egui::RichText::new(details).size(12.5).color(ink_dim()));
        }
        if st.ask.write_access {
            child.checkbox(&mut st.write, lf!("Дозволити {bot} надсилати мені повідомлення", "Allow {bot} to send me messages"));
        }
        if st.ask.request_phone {
            child.checkbox(&mut st.share_phone, l!("Поділитися номером телефону", "Share my phone number"));
        }
        if !st.ask.match_codes.is_empty() {
            child.label(egui::RichText::new(l!("Оберіть код із сайту", "Select the code shown on the website")).size(12.5).color(ink()));
            child.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for code in &st.ask.match_codes {
                    let active = st.picked_code.as_deref() == Some(code.as_str());
                    if info::chip(ui, code, active).clicked() {
                        st.picked_code = Some(code.clone());
                    }
                }
            });
        }
        let can_login = st.ask.match_codes.is_empty() || st.picked_code.is_some();
        let w = (inner.width() - 16.0) / 3.0;
        let by = inner.bottom() - 36.0;
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let b0 = glass::button(ui, Rect::from_min_size(pos2(inner.left(), by), vec2(w, 36.0)), "url-auth-cancel", l!("Скасувати", "Cancel"), false, true).clicked() || esc;
        let b1 = glass::button(ui, Rect::from_min_size(pos2(inner.left() + w + 8.0, by), vec2(w, 36.0)), "url-auth-decline", l!("Не входити", "Don't log in"), false, true).clicked();
        let b2 = glass::button(ui, Rect::from_min_size(pos2(inner.left() + (w + 8.0) * 2.0, by), vec2(w, 36.0)), "url-auth-accept", l!("Увійти", "Log in"), true, can_login).clicked();
        if !b0 && !b1 && !(b2 && can_login) {
            return;
        }
        let Some(st) = self.url_auth.ask.take() else { return };
        if b1 {
            if matches!(st.ask.from, UrlAuthFrom::Link) {
                self.send(Cmd::DeclineUrlAuth { url: st.ask.url.clone() });
            }
            self.url_auth_open(&st.ask.url);
        } else if b2 && can_login {
            self.send(Cmd::AcceptUrlAuth {
                write_allowed: st.ask.write_access && st.write,
                share_phone: st.ask.request_phone && st.share_phone,
                match_code: st.picked_code,
                from: st.ask.from,
                url: st.ask.url,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn hosts() {
        assert_eq!(host("https://Example.org/login?x=1"), Some("example.org".into()));
        assert_eq!(host("http://example.org:8080"), Some("example.org".into()));
        assert_eq!(host("https://example.org@evil.com/"), Some("evil.com".into()));
        assert_eq!(host("mailto:a@example.org"), None);
        assert_eq!(host("https:///path"), None);
    }
}
