//! "Open file" through `org.freedesktop.portal.FileChooser`, the desktop's own picker on
//! GNOME, KDE and wlroots desktops alike. Blocks the calling thread until the user answers.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use zbus::MatchRule;
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::bus::{Bus, value_text};

/// How long the picker may stay open before Holm stops waiting for it.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Asks the portal for files. `None`: no portal answers here (use another picker);
/// `Some`: the user's choice, empty when they cancelled. `filters` are (name, glob patterns).
pub fn open_files(
    title: &str,
    multiple: bool,
    filters: &[(String, Vec<String>)],
) -> Option<Vec<PathBuf>> {
    crate::block_on(open_files_async(title, multiple, filters))
}

async fn open_files_async(
    title: &str,
    multiple: bool,
    filters: &[(String, Vec<String>)],
) -> Option<Vec<PathBuf>> {
    let conn = Bus::session().connect().await?;
    let token = format!(
        "holm_files_{:x}_{:x}",
        std::process::id(),
        jiff::Timestamp::now().as_nanosecond() & 0xffff_ffff
    );
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender("org.freedesktop.portal.Desktop")
        .and_then(|b| b.interface("org.freedesktop.portal.Request"))
        .and_then(|b| b.member("Response"))
        .ok()?
        .build();
    // Listen before asking, so a fast answer is not missed.
    let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, None)
        .await
        .ok()?;

    let portal_filters: Vec<(String, Vec<(u32, String)>)> = filters
        .iter()
        .map(|(name, patterns)| {
            (
                name.clone(),
                patterns.iter().map(|p| (0u32, p.clone())).collect(),
            )
        })
        .collect();
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("multiple", Value::Bool(multiple));
    if !portal_filters.is_empty() {
        options.insert("filters", Value::from(portal_filters));
    }

    let reply = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.FileChooser"),
            "OpenFile",
            &("", title, options),
        )
        .await
        .ok()?;
    let request = reply
        .body()
        .deserialize::<OwnedObjectPath>()
        .ok()
        .map(|p| p.to_string())
        .unwrap_or_default();

    let answer = tokio::time::timeout(ANSWER_TIMEOUT, async {
        while let Some(item) = crate::bus::next_message(&mut stream).await {
            let Ok(msg) = item else { continue };
            let header = msg.header();
            let path = header.path().map(|p| p.as_str()).unwrap_or("");
            if path != request && !path.ends_with(&format!("/{token}")) {
                continue;
            }
            return msg
                .body()
                .deserialize::<(u32, HashMap<String, OwnedValue>)>()
                .ok();
        }
        None
    })
    .await
    .ok()
    .flatten();
    // The portal was there: whatever happened next is the user's answer, not a reason to ask again.
    let Some((code, results)) = answer else {
        return Some(Vec::new());
    };
    if code != 0 {
        return Some(Vec::new());
    }
    Some(results.get("uris").map(|v| uri_paths(v)).unwrap_or_default())
}

/// The local files among the portal's `file://` addresses.
fn uri_paths(value: &Value<'_>) -> Vec<PathBuf> {
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| file_path(&value_text(item)))
            .collect(),
        Value::Value(inner) => uri_paths(inner),
        _ => Vec::new(),
    }
}

fn file_path(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    url.to_file_path().ok().filter(|p| p.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_uris_become_local_paths_and_others_are_dropped() {
        let uris = Value::from(vec![
            "file:///home/ana/My%20Codes.2fas".to_string(),
            "https://example.com/x.json".to_string(),
            "not a uri".to_string(),
        ]);
        assert_eq!(uri_paths(&uris), vec![PathBuf::from("/home/ana/My Codes.2fas")]);
    }
}
