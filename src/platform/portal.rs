//! Inside a Flatpak sandbox notifications and opening files go through the XDG desktop portals
//! (`org.freedesktop.portal.Notification`, `org.freedesktop.portal.OpenURI`), so the manifest needs
//! no `--talk-name` for them and the host sees which app asked. Outside the sandbox these are unused.

use std::collections::HashMap;
use std::os::fd::AsFd;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use zbus::blocking::Connection;
use zbus::zvariant::{Fd, Value};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const NOTIFY: &str = "org.freedesktop.portal.Notification";
const OPEN: &str = "org.freedesktop.portal.OpenURI";

/// Whether we run inside Flatpak: the sandbox always has this file (`FLATPAK_ID` is the fallback).
pub fn sandboxed() -> bool {
    static IN: OnceLock<bool> = OnceLock::new();
    *IN.get_or_init(|| Path::new("/.flatpak-info").exists() || std::env::var_os("FLATPAK_ID").is_some())
}

/// One session bus connection for all portal calls: `ActionInvoked` is sent to the connection
/// that added the notification.
fn conn() -> Option<&'static Connection> {
    static CONN: OnceLock<Option<Connection>> = OnceLock::new();
    CONN.get_or_init(|| Connection::session().map_err(|e| crate::errlog::record(&format!("portal unavailable: {e}"))).ok()).as_ref()
}

/// Opens a file or folder through the OpenURI portal, handing it over as a file descriptor (paths
/// inside the sandbox mean nothing to the host). `folder` shows the folder the file is in instead.
/// Runs on its own thread; falls back to `xdg-open` if the portal is missing.
pub fn open_path(path: &Path, folder: bool) {
    let path = path.to_owned();
    std::thread::spawn(move || {
        let sent = std::fs::File::open(&path).ok().zip(conn()).is_some_and(|(file, conn)| {
            let method = if folder { "OpenDirectory" } else { "OpenFile" };
            let options: HashMap<&str, Value> = HashMap::new();
            conn.call_method(Some(DEST), PATH, Some(OPEN), method, &("", Fd::from(file.as_fd()), options)).is_ok()
        });
        if !sent {
            let _ = open::that_detached(if folder { path.parent().unwrap_or(&path) } else { &path });
        }
    });
}

/// Opens a link through the OpenURI portal (already checked by `safe_url`).
pub fn open_uri(url: &str) {
    let url = url.to_owned();
    std::thread::spawn(move || {
        let options: HashMap<&str, Value> = HashMap::new();
        let sent = conn().is_some_and(|c| c.call_method(Some(DEST), PATH, Some(OPEN), "OpenURI", &("", url.as_str(), options)).is_ok());
        if !sent {
            let _ = open::that_detached(&url);
        }
    });
}

/// Callbacks of notifications with buttons, by our id; the portal has no "closed" signal, so an
/// entry lives until a button is pressed or the next notification with that id replaces it.
type OnAction = Box<dyn FnOnce(&str) + Send>;
static WAITING: Mutex<Option<HashMap<u32, OnAction>>> = Mutex::new(None);

/// Ids are ours with the portal; 0 means "none", so they start at 1.
fn next_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Shows a notification through the portal: `replace` (if not 0) takes the place of the one with
/// that id. Returns the id, or `None` when there is no portal. Blocking: call from a thread.
pub fn notify(replace: u32, title: &str, body: &str, actions: &[(&'static str, String)]) -> Option<u32> {
    let conn = conn()?;
    listen(conn);
    let id = if replace != 0 { replace } else { next_id() };
    let buttons: Vec<HashMap<&str, Value>> =
        actions.iter().map(|(key, label)| HashMap::from([("label", Value::from(label.as_str())), ("action", Value::from(*key))])).collect();
    let mut n: HashMap<&str, Value> = HashMap::from([("title", Value::from(title)), ("body", Value::from(body)), ("default-action", Value::from("default"))]);
    if !buttons.is_empty() {
        n.insert("buttons", Value::from(buttons));
    }
    conn.call_method(Some(DEST), PATH, Some(NOTIFY), "AddNotification", &(id.to_string(), n)).ok()?;
    Some(id)
}

/// Delivers the next button press (or click, `"default"`) on notification `id` to `on_action`.
pub fn on_action(id: u32, on_action: impl FnOnce(&str) + Send + 'static) {
    if let Ok(mut w) = WAITING.lock() {
        w.get_or_insert_with(HashMap::new).insert(id, Box::new(on_action));
    }
}

/// Starts (once) the thread that waits for `ActionInvoked`. The match rule is added before the
/// first notification goes out, so no click is missed.
fn listen(conn: &'static Connection) {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(NOTIFY)
            .and_then(|b| b.member("ActionInvoked"))
            .and_then(|b| b.path(PATH))
            .map(|b| b.build());
        let messages = match rule.and_then(|r| zbus::blocking::MessageIterator::for_match_rule(r, conn, None)) {
            Ok(m) => m,
            Err(e) => return crate::errlog::record(&format!("notification buttons unavailable: {e}")),
        };
        let _ = std::thread::Builder::new().name("portal-actions".into()).spawn(move || {
            for msg in messages.flatten() {
                let Ok((id, action, _)) = msg.body().deserialize::<(String, String, Vec<zbus::zvariant::OwnedValue>)>() else { continue };
                let Ok(id) = id.parse::<u32>() else { continue };
                let callback = WAITING.lock().ok().and_then(|mut w| w.as_mut()?.remove(&id));
                if let Some(f) = callback {
                    f(&action);
                }
            }
        });
    });
}
