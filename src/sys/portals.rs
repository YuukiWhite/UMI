use crate::state::AppEvent;
use futures_util::StreamExt;
use std::collections::HashMap;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

/// Register native Wayland global shortcuts (`Meta+N` to Toggle UMI Notch)
/// via `org.freedesktop.portal.GlobalShortcuts` on KDE Plasma 6.
pub async fn run_global_shortcuts_portal(tx: async_channel::Sender<AppEvent>) {
    let Ok(conn) = Connection::session().await else {
        return;
    };
    let Ok(portal) = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.GlobalShortcuts",
    )
    .await
    else {
        return;
    };

    let session_token = format!("umi_gs_{}", std::process::id());
    let req_token = format!("umi_gs_req_{}", std::process::id());
    let mut create_opts: HashMap<&str, Value<'_>> = HashMap::new();
    create_opts.insert("handle_token", Value::from(req_token.as_str()));
    create_opts.insert("session_handle_token", Value::from(session_token.as_str()));

    let Ok(req_rule) = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|b| b.member("Response"))
    else {
        return;
    };
    let Ok(mut req_stream) = MessageStream::for_match_rule(req_rule.build(), &conn, Some(8)).await else {
        return;
    };

    let Ok(req_path) = portal.call::<_, _, OwnedObjectPath>("CreateSession", &(create_opts,)).await else {
        tracing::debug!("GlobalShortcuts portal CreateSession unsupported; use CLI `umi toggle`");
        return;
    };

    let mut session_handle: Option<OwnedObjectPath> = None;
    while let Some(Ok(msg)) = req_stream.next().await {
        if msg.header().path().map(|p| p.as_str()) != Some(req_path.as_str()) {
            continue;
        }
        if let Ok((code, results)) = msg.body().deserialize::<(u32, HashMap<String, OwnedValue>)>() {
            if code == 0 {
                session_handle = results
                    .get("session_handle")
                    .and_then(|v| {
                        OwnedObjectPath::try_from(v.clone())
                            .ok()
                            .or_else(|| {
                                String::try_from(v.clone())
                                    .ok()
                                    .and_then(|s| OwnedObjectPath::try_from(s).ok())
                            })
                    });
            }
        }
        break;
    }

    let Some(session) = session_handle else {
        return;
    };

    let mut toggle_opts: HashMap<&str, Value<'_>> = HashMap::new();
    toggle_opts.insert("description", Value::from("Toggle UMI Notch"));
    toggle_opts.insert("preferred_trigger", Value::from("LOGO+n"));

    let shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)> = vec![("toggle_umi", toggle_opts)];
    let mut bind_opts: HashMap<&str, Value<'_>> = HashMap::new();
    let bind_token = format!("umi_bind_{}", std::process::id());
    bind_opts.insert("handle_token", Value::from(bind_token.as_str()));

    if let Err(err) = portal
        .call::<_, _, OwnedObjectPath>("BindShortcuts", &(session.clone(), shortcuts, "", bind_opts))
        .await
    {
        tracing::debug!("GlobalShortcuts BindShortcuts skipped: {err}");
        return;
    }

    tracing::info!("XDG GlobalShortcuts portal registered (Meta+N)");

    let Ok(act_rule) = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.GlobalShortcuts")
        .and_then(|b| b.member("Activated"))
    else {
        return;
    };
    let Ok(mut act_stream) = MessageStream::for_match_rule(act_rule.build(), &conn, Some(16)).await else {
        return;
    };

    while let Some(Ok(msg)) = act_stream.next().await {
        let Ok((_sess, shortcut_id, _ts, _opts)) =
            msg.body()
                .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
        else {
            continue;
        };
        if shortcut_id == "toggle_umi" {
            let _ = tx.send(AppEvent::ToggleNotch).await;
        }
    }
}
