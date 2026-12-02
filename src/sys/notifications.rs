use crate::config::FaithTradition;
use crate::state::machine::NotificationKind;
use crate::state::AppEvent;
use futures_util::StreamExt;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MessageStream};

const DEDUP_WINDOW: Duration = Duration::from_millis(2500);
const DEDUP_CAPACITY: usize = 24;

/// Passively observe desktop notifications using D-Bus BecomeMonitor without conflicting with plasmashell.
/// Monitors both standard `org.freedesktop.Notifications.Notify` AND Flatpak portal
/// `org.freedesktop.impl.portal.Notification.AddNotification` (used by ZapZap & sandboxed Flatpak apps on KDE Plasma 6).
pub async fn run_notification_monitor(tx: async_channel::Sender<AppEvent>) {
    // Dedicated session connection required because BecomeMonitor puts the connection in monitor-only mode
    let conn = match Connection::session().await {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!("Notification monitor skipped: {err}");
            return;
        }
    };

    let rules = vec![
        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
        "type='method_call',interface='org.freedesktop.impl.portal.Notification',member='AddNotification'",
        "type='method_call',interface='org.freedesktop.portal.Notification',member='AddNotification'",
    ];
    if let Err(err) = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Monitoring"),
            "BecomeMonitor",
            &(rules, 0u32),
        )
        .await
    {
        tracing::warn!("D-Bus BecomeMonitor unavailable ({err}); notification peek disabled");
        return;
    }

    tracing::info!(
        "Passive D-Bus notification monitor active (freedesktop.Notifications + Flatpak portal)"
    );
    let mut stream = MessageStream::from(&conn);
    let mut recent: VecDeque<(String, String, Instant)> = VecDeque::with_capacity(DEDUP_CAPACITY);

    while let Some(Ok(msg)) = stream.next().await {
        if msg.message_type() != zbus::message::Type::MethodCall {
            continue;
        }
        let header = msg.header();
        let iface = header.interface().map(|i| i.as_str()).unwrap_or("");
        let member = header.member().map(|m| m.as_str()).unwrap_or("");

        let parsed = match (iface, member) {
            ("org.freedesktop.Notifications", "Notify") => parse_freedesktop_notify(&msg),
            ("org.freedesktop.impl.portal.Notification", "AddNotification") => {
                parse_impl_portal_notify(&msg)
            }
            ("org.freedesktop.portal.Notification", "AddNotification") => {
                parse_portal_notify(&msg)
            }
            _ => None,
        };

        let Some(notif) = parsed else {
            continue;
        };

        if is_duplicate(&mut recent, &notif.sender, &notif.body) {
            continue;
        }

        let _ = tx
            .send(AppEvent::NotificationReceived {
                app: notif.app,
                sender: notif.sender,
                body: notif.body,
                kind: notif.kind,
            })
            .await;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedNotification {
    app: String,
    sender: String,
    body: String,
    kind: NotificationKind,
}

fn parse_freedesktop_notify(msg: &zbus::Message) -> Option<ParsedNotification> {
    let body = msg.body();
    let (app_name, _replaces_id, app_icon, summary, notif_body, _actions, hints, _timeout) =
        match body.deserialize::<(
            String,
            u32,
            String,
            String,
            String,
            Vec<String>,
            HashMap<String, OwnedValue>,
            i32,
        )>() {
            Ok(v) => v,
            Err(err) => {
                tracing::debug!("Failed to deserialize freedesktop Notify message: {err}");
                return None;
            }
        };

    let desktop_entry = extract_str_hint(&hints, "desktop-entry").unwrap_or_default();
    let category = extract_str_hint(&hints, "category").unwrap_or_default();

    build_parsed_notification(
        &app_name,
        &desktop_entry,
        &app_icon,
        &category,
        &summary,
        &notif_body,
    )
}

fn parse_impl_portal_notify(msg: &zbus::Message) -> Option<ParsedNotification> {
    let body = msg.body();
    let (app_id, notif_id, payload) =
        match body.deserialize::<(String, String, HashMap<String, OwnedValue>)>() {
            Ok(v) => v,
            Err(err) => {
                tracing::debug!("Failed to deserialize impl.portal AddNotification: {err}");
                return None;
            }
        };

    let title = extract_str_hint(&payload, "title").unwrap_or_default();
    let notif_body = extract_str_hint(&payload, "body").unwrap_or_default();
    let category = extract_str_hint(&payload, "category").unwrap_or_default();

    build_parsed_notification("", &app_id, &notif_id, &category, &title, &notif_body)
}

fn parse_portal_notify(msg: &zbus::Message) -> Option<ParsedNotification> {
    let body = msg.body();
    let (notif_id, payload) =
        match body.deserialize::<(String, HashMap<String, OwnedValue>)>() {
            Ok(v) => v,
            Err(err) => {
                tracing::debug!("Failed to deserialize portal AddNotification: {err}");
                return None;
            }
        };

    let title = extract_str_hint(&payload, "title").unwrap_or_default();
    let notif_body = extract_str_hint(&payload, "body").unwrap_or_default();
    let category = extract_str_hint(&payload, "category").unwrap_or_default();

    // Only accept direct portal call when notif_id identifies the app (e.g. "zapzap-account-...")
    // or wait for impl.portal.Notification which carries the authoritative Flatpak app_id.
    let inferred = infer_app_from_id(&notif_id)?;
    build_parsed_notification(&inferred, &notif_id, "", &category, &title, &notif_body)
}

fn build_parsed_notification(
    raw_app: &str,
    desktop_or_app_id: &str,
    extra_id: &str,
    category: &str,
    summary: &str,
    notif_body: &str,
) -> Option<ParsedNotification> {
    // Ignore our own UMI notifications
    if raw_app.eq_ignore_ascii_case("umi")
        || desktop_or_app_id.eq_ignore_ascii_case("org.umi.notch")
    {
        return None;
    }

    let clean_summary = strip_basic_html(summary.trim());
    let clean_body = strip_basic_html(notif_body.trim());
    if clean_summary.is_empty() && clean_body.is_empty() {
        return None;
    }

    let app = friendly_app_name(raw_app, desktop_or_app_id, extra_id);
    let sender = if clean_summary.is_empty() {
        app.clone()
    } else {
        clean_summary
    };

    let kind = classify_notification(&app, desktop_or_app_id, category, &sender, &clean_body);

    Some(ParsedNotification {
        app,
        sender,
        body: clean_body,
        kind,
    })
}

fn extract_str_hint(map: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let owned = map.get(key)?;
    match owned.downcast_ref::<&str>() {
        Ok(s) => Some(s.to_string()),
        Err(_) => {
            if let Value::Str(s) = &**owned {
                Some(s.to_string())
            } else {
                None
            }
        }
    }
}

fn infer_app_from_id(id: &str) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    if lower.contains("zapzap") {
        Some("ZapZap".to_string())
    } else if lower.contains("whatsapp") {
        Some("WhatsApp".to_string())
    } else if lower.contains("telegram") {
        Some("Telegram".to_string())
    } else if lower.contains("discord") {
        Some("Discord".to_string())
    } else {
        None
    }
}

pub fn friendly_app_name(raw_app: &str, desktop_or_app_id: &str, extra_id: &str) -> String {
    let combined = format!(
        "{} {} {}",
        raw_app.trim(),
        desktop_or_app_id.trim(),
        extra_id.trim()
    )
    .to_ascii_lowercase();

    if combined.contains("zapzap") {
        return "ZapZap".to_string();
    }
    if combined.contains("whatsapp") {
        return "WhatsApp".to_string();
    }
    if combined.contains("telegram") {
        return "Telegram".to_string();
    }
    if combined.contains("discord") || combined.contains("vesktop") {
        return "Discord".to_string();
    }
    if combined.contains("slack") {
        return "Slack".to_string();
    }
    if combined.contains("thunderbird") {
        return "Thunderbird".to_string();
    }

    let trimmed = raw_app.trim();
    if !trimmed.is_empty() && !trimmed.contains('.') {
        return trimmed.to_string();
    }

    // Parse reverse-DNS Flatpak app_id like "com.rtosta.zapzap" or "org.gnome.Calendar"
    let source = if !desktop_or_app_id.trim().is_empty() {
        desktop_or_app_id.trim()
    } else {
        trimmed
    };
    if let Some(last) = source.rsplit('.').next() {
        let cleaned = last.trim_end_matches(".desktop").trim();
        if !cleaned.is_empty() {
            let mut chars = cleaned.chars();
            if let Some(first) = chars.next() {
                return format!("{}{}", first.to_uppercase(), chars.as_str());
            }
        }
    }

    "Notification".to_string()
}

pub fn classify_notification(
    app: &str,
    desktop_or_app_id: &str,
    category: &str,
    sender: &str,
    body: &str,
) -> NotificationKind {
    let app_l = format!("{app} {desktop_or_app_id}").to_ascii_lowercase();
    let cat_l = category.to_ascii_lowercase();
    let text_l = format!("{app} {sender} {body}").to_ascii_lowercase();

    // 1. Prayer & Devotion (distinct faith-aware badges)
    if text_l.contains("sholat")
        || text_l.contains("salat")
        || text_l.contains("adzan")
        || text_l.contains("azan")
        || text_l.contains("subuh")
        || text_l.contains("dzuhur")
        || text_l.contains("ashar")
        || text_l.contains("maghrib")
        || text_l.contains("isya")
        || app_l.contains("prayer")
        || app_l.contains("muslim")
    {
        return NotificationKind::Prayer(FaithTradition::Islam);
    }
    if text_l.contains("tri sandhya") || text_l.contains("purnama") || text_l.contains("tilem") {
        return NotificationKind::Prayer(FaithTradition::Hindu);
    }
    if text_l.contains("angelus") || text_l.contains("kompletorium") || text_l.contains("katolik") {
        return NotificationKind::Prayer(FaithTradition::Katolik);
    }
    if text_l.contains("saat teduh") || text_l.contains("renungan") || text_l.contains("devotion") {
        return NotificationKind::Prayer(FaithTradition::Kristen);
    }
    if text_l.contains("puja bakti") || text_l.contains("uposatha") || text_l.contains("meditasi") {
        return NotificationKind::Prayer(FaithTradition::Buddha);
    }
    if text_l.contains("sembahyang") || text_l.contains("khonghucu") {
        return NotificationKind::Prayer(FaithTradition::Khonghucu);
    }

    // 2. WhatsApp / ZapZap
    if app_l.contains("zapzap")
        || app_l.contains("whatsapp")
        || app_l.contains("wasistlos")
        || app_l.contains("whatsie")
    {
        return NotificationKind::WhatsApp;
    }

    // 3. Focus / Pomodoro / Timer
    if app_l.contains("pomodoro")
        || app_l.contains("focus timer")
        || app_l.contains("timer")
        || app_l.contains("alarm")
        || app_l.contains("kclock")
    {
        return NotificationKind::Pomodoro;
    }

    // 4. Mail
    if cat_l.starts_with("email")
        || app_l.contains("mail")
        || app_l.contains("thunderbird")
        || app_l.contains("geary")
        || app_l.contains("gmail")
        || app_l.contains("outlook")
        || app_l.contains("proton")
    {
        return NotificationKind::Mail;
    }

    // 5. Calendar / Tasks / Reminders
    if app_l.contains("calendar")
        || app_l.contains("kalender")
        || app_l.contains("korganizer")
        || app_l.contains("merkuro")
        || app_l.contains("todo")
        || app_l.contains("reminder")
    {
        return NotificationKind::Calendar;
    }

    // 6. General Chat / IM
    if cat_l.starts_with("im")
        || app_l.contains("telegram")
        || app_l.contains("discord")
        || app_l.contains("vesktop")
        || app_l.contains("slack")
        || app_l.contains("signal")
        || app_l.contains("element")
        || app_l.contains("matrix")
        || app_l.contains("messenger")
        || app_l.contains("line")
        || app_l.contains("wechat")
    {
        return NotificationKind::Chat;
    }

    NotificationKind::System
}

fn is_duplicate(
    recent: &mut VecDeque<(String, String, Instant)>,
    sender: &str,
    body: &str,
) -> bool {
    let now = Instant::now();
    while let Some((_, _, ts)) = recent.front() {
        if now.duration_since(*ts) > DEDUP_WINDOW {
            recent.pop_front();
        } else {
            break;
        }
    }

    let dup = recent.iter().any(|(s, b, _)| s == sender && b == body);
    if !dup {
        if recent.len() >= DEDUP_CAPACITY {
            recent.pop_front();
        }
        recent.push_back((sender.to_string(), body.to_string(), now));
    }
    dup
}

fn strip_basic_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            '\n' | '\r' if !in_tag => out.push(' '),
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_zapzap_and_prayer_distinctly() {
        let zap = build_parsed_notification(
            "",
            "com.rtosta.zapzap",
            "zapzap-account-1-abc",
            "im.received",
            "Budi",
            "Otw kampus bro",
        )
        .expect("ZapZap portal payload should parse");
        assert_eq!(zap.app, "ZapZap");
        assert_eq!(zap.sender, "Budi");
        assert_eq!(zap.kind, NotificationKind::WhatsApp);

        let sholat = build_parsed_notification(
            "Prayer",
            "",
            "",
            "",
            "Waktu Maghrib (Surabaya)",
            "Selamat menunaikan ibadah.",
        )
        .expect("Prayer notification should parse");
        assert_eq!(sholat.kind, NotificationKind::Prayer(FaithTradition::Islam));

        let tg = build_parsed_notification(
            "",
            "org.telegram.desktop",
            "",
            "im.received",
            "Andi",
            "Halo",
        )
        .unwrap();
        assert_eq!(tg.app, "Telegram");
        assert_eq!(tg.kind, NotificationKind::Chat);

        let mail = build_parsed_notification(
            "Thunderbird",
            "org.mozilla.Thunderbird",
            "",
            "email.arrived",
            "GitHub",
            "New release",
        )
        .unwrap();
        assert_eq!(mail.kind, NotificationKind::Mail);
    }

    #[test]
    fn dedups_portal_and_impl_portal_pair() {
        let mut recent = VecDeque::new();
        assert!(!is_duplicate(&mut recent, "Budi", "Halo"));
        assert!(is_duplicate(&mut recent, "Budi", "Halo"));
        assert!(!is_duplicate(&mut recent, "Budi", "Halo lagi"));
    }

    #[test]
    fn deserializes_zapzap_wire_portal_message_with_icon_bytes() {
        // Exact payload structure sent by ZapZap Flatpak PortalNotificationBackend:
        // AddNotification(app_id: "com.rtosta.zapzap", id: "zapzap-account-1-...", payload: a{sv})
        let mut payload: HashMap<&str, Value<'_>> = HashMap::new();
        payload.insert("title", Value::from("Budi Santoso"));
        payload.insert("body", Value::from("Halo, jadi ketemu jam 7?"));
        payload.insert("priority", Value::from("normal"));
        payload.insert("category", Value::from("im.received"));
        payload.insert("display-hint", Value::from(vec!["show-as-new"]));
        // Nested GIcon tuple ("bytes", ay) exactly like ZapZap's _create_icon_arg
        let icon_bytes = Value::from(vec![0x89u8, 0x50, 0x4E, 0x47]);
        let icon_tuple = zbus::zvariant::StructureBuilder::new()
            .add_field("bytes")
            .add_field(icon_bytes)
            .build()
            .unwrap();
        payload.insert("icon", Value::Structure(icon_tuple));

        let msg = zbus::Message::method_call(
            "/org/freedesktop/portal/desktop",
            "AddNotification",
        )
        .unwrap()
        .interface("org.freedesktop.impl.portal.Notification")
        .unwrap()
        .build(&("com.rtosta.zapzap", "zapzap-account-1-deadbeef", payload))
        .unwrap();

        let parsed = parse_impl_portal_notify(&msg)
            .expect("Must deserialize real ZapZap Flatpak portal wire payload");
        assert_eq!(parsed.app, "ZapZap");
        assert_eq!(parsed.sender, "Budi Santoso");
        assert_eq!(parsed.body, "Halo, jadi ketemu jam 7?");
        assert_eq!(parsed.kind, NotificationKind::WhatsApp);
    }
}
