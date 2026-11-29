//! Pure-Rust D-Bus (`zbus 5`) session and system bus helpers.
//!
//! Lazily opens a connection on first use, reconnects if disconnected, and degrades
//! cleanly to `None`/empty values in headless environments without a bus daemon.

use std::collections::HashMap;
use std::future::poll_fn;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use holm_platform::Subscription;
use tokio::sync::Mutex;
use zbus::export::futures_core::Stream;
use zbus::export::serde;
use zbus::fdo::MonitoringProxy;
use zbus::names::{BusName, InterfaceName, MemberName};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, Message, MessageStream};

pub(crate) async fn next_message(stream: &mut MessageStream) -> Option<zbus::Result<Message>> {
    poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await
}

const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

#[derive(Clone)]
enum BusKind {
    Session,
    System,
    Custom(Option<String>),
}

/// Shared D-Bus connection wrapper mirroring `Holm.Platform.Linux/Bus.cs`.
#[derive(Clone)]
pub struct Bus {
    kind: BusKind,
    conn: Arc<Mutex<Option<Connection>>>,
}

impl Bus {
    pub fn session() -> &'static Self {
        static SESSION: OnceLock<Bus> = OnceLock::new();
        SESSION.get_or_init(|| Self::new(BusKind::Session))
    }

    pub fn system() -> &'static Self {
        static SYSTEM: OnceLock<Bus> = OnceLock::new();
        SYSTEM.get_or_init(|| Self::new(BusKind::System))
    }

    pub fn custom(address: Option<String>) -> Self {
        Self::new(BusKind::Custom(address))
    }

    fn new(kind: BusKind) -> Self {
        Self {
            kind,
            conn: Arc::new(Mutex::new(None)),
        }
    }

    fn resolved_address(&self) -> Option<String> {
        match &self.kind {
            BusKind::Session => {
                if let Some(addr) = std::env::var_os("DBUS_SESSION_BUS_ADDRESS") {
                    let s = addr.to_string_lossy().into_owned();
                    return if s.trim().is_empty() { None } else { Some(s) };
                }
                if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR")
                    && !xdg.is_empty()
                {
                    let sock = Path::new(&xdg).join("bus");
                    if sock.exists() {
                        return Some(format!("unix:path={}", sock.display()));
                    }
                }
                None
            }
            BusKind::System => {
                if let Some(addr) = std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS") {
                    let s = addr.to_string_lossy().into_owned();
                    return if s.trim().is_empty() { None } else { Some(s) };
                }
                let sock = Path::new("/run/dbus/system_bus_socket");
                if sock.exists() {
                    Some(format!("unix:path={}", sock.display()))
                } else {
                    None
                }
            }
            BusKind::Custom(addr) => addr.clone().filter(|s| !s.trim().is_empty()),
        }
    }

    pub async fn connect(&self) -> Option<Connection> {
        let mut guard = self.conn.lock().await;
        if let Some(existing) = guard.as_ref() {
            return Some(existing.clone());
        }
        let addr = self.resolved_address()?;
        let builder = zbus::conn::Builder::address(addr.as_str()).ok()?;
        let connection = builder.build().await.ok()?;
        *guard = Some(connection.clone());
        Some(connection)
    }

    pub async fn invalidate(&self) {
        let mut guard = self.conn.lock().await;
        *guard = None;
    }

    async fn with_reconnect<T, F, Fut>(&self, op: F) -> Option<T>
    where
        F: Fn(Connection) -> Fut,
        Fut: std::future::Future<Output = zbus::Result<T>>,
    {
        let conn = self.connect().await?;
        match op(conn).await {
            Ok(v) => Some(v),
            Err(zbus::Error::InputOutput(_)) => {
                self.invalidate().await;
                let conn2 = self.connect().await?;
                op(conn2).await.ok()
            }
            Err(_) => None,
        }
    }

    pub async fn get_all_props(
        &self,
        service: &str,
        path: &str,
        interface: &str,
    ) -> HashMap<String, OwnedValue> {
        let res: Option<HashMap<String, OwnedValue>> = self
            .with_reconnect(|conn| async move {
                let msg = conn
                    .call_method(
                        Some(BusName::try_from(service)?),
                        ObjectPath::try_from(path)?,
                        Some(InterfaceName::try_from(PROPERTIES_IFACE)?),
                        MemberName::try_from("GetAll")?,
                        &(interface,),
                    )
                    .await?;
                msg.body()
                    .deserialize::<HashMap<String, OwnedValue>>()
                    .map_err(Into::into)
            })
            .await;
        res.unwrap_or_default()
    }

    pub async fn get_prop(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        property: &str,
    ) -> Option<OwnedValue> {
        self.with_reconnect(|conn| async move {
            let msg = conn
                .call_method(
                    Some(BusName::try_from(service)?),
                    ObjectPath::try_from(path)?,
                    Some(InterfaceName::try_from(PROPERTIES_IFACE)?),
                    MemberName::try_from("Get")?,
                    &(interface, property),
                )
                .await?;
            msg.body().deserialize::<OwnedValue>().map_err(Into::into)
        })
        .await
    }

    pub async fn set_prop(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        property: &str,
        value: Value<'_>,
    ) {
        let _ = self
            .with_reconnect(|conn| {
                let val = value.try_clone();
                async move {
                    let v = val?;
                    conn.call_method(
                        Some(BusName::try_from(service)?),
                        ObjectPath::try_from(path)?,
                        Some(InterfaceName::try_from(PROPERTIES_IFACE)?),
                        MemberName::try_from("Set")?,
                        &(interface, property, v),
                    )
                    .await?;
                    Ok(())
                }
            })
            .await;
    }

    pub async fn call_no_args(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        method: &str,
    ) -> bool {
        self.with_reconnect(|conn| async move {
            conn.call_method(
                Some(BusName::try_from(service)?),
                ObjectPath::try_from(path)?,
                Some(InterfaceName::try_from(interface)?),
                MemberName::try_from(method)?,
                &(),
            )
            .await?;
            Ok(())
        })
        .await
        .is_some()
    }

    pub async fn call_body<B, R>(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Option<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType + Sync,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        self.with_reconnect(|conn| async move {
            let msg = conn
                .call_method(
                    Some(BusName::try_from(service)?),
                    ObjectPath::try_from(path)?,
                    Some(InterfaceName::try_from(interface)?),
                    MemberName::try_from(method)?,
                    body,
                )
                .await?;
            msg.body().deserialize::<R>().map_err(Into::into)
        })
        .await
    }

    pub async fn call_unit<B>(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> bool
    where
        B: serde::Serialize + zbus::zvariant::DynamicType + Sync,
    {
        self.with_reconnect(|conn| async move {
            conn.call_method(
                Some(BusName::try_from(service)?),
                ObjectPath::try_from(path)?,
                Some(InterfaceName::try_from(interface)?),
                MemberName::try_from(method)?,
                body,
            )
            .await?;
            Ok(())
        })
        .await
        .is_some()
    }

    pub async fn list_names(&self) -> Vec<String> {
        let res: Option<Vec<String>> = self
            .with_reconnect(|conn| async move {
                let msg = conn
                    .call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "ListNames",
                        &(),
                    )
                    .await?;
                msg.body()
                    .deserialize::<Vec<String>>()
                    .map_err(Into::into)
            })
            .await;
        res.unwrap_or_default()
    }

    pub async fn watch_signal<F>(
        &self,
        rule: MatchRule<'static>,
        handler: F,
    ) -> Option<Subscription>
    where
        F: Fn(Message) + Send + Sync + 'static,
    {
        let conn = self.connect().await?;
        let mut stream = MessageStream::for_match_rule(rule, &conn, None).await.ok()?;
        let handle = crate::spawn_task(async move {
            while let Some(item) = next_message(&mut stream).await {
                if let Ok(msg) = item {
                    handler(msg);
                }
            }
        })?;
        Some(Subscription::from_fn(move || {
            handle.abort();
        }))
    }

    /// Opens a fresh, dedicated D-Bus connection switched into `BecomeMonitor` mode.
    /// Never shares the normal RPC connection (the D-Bus specification forbids RPC calls
    /// after `BecomeMonitor`).
    pub async fn open_monitor(&self, rules: &[MatchRule<'_>]) -> Option<(Connection, MessageStream)> {
        let addr = self.resolved_address()?;
        let conn = zbus::conn::Builder::address(addr.as_str())
            .ok()?
            .build()
            .await
            .ok()?;
        let stream = MessageStream::from(&conn);
        let proxy = MonitoringProxy::new(&conn).await.ok()?;
        proxy.become_monitor(rules, 0).await.ok()?;
        Some((conn, stream))
    }
}

/// Extracts a string or object path from a `zvariant::Value`.
pub fn value_text(value: &Value<'_>) -> String {
    match value {
        Value::Str(s) => s.to_string(),
        Value::ObjectPath(p) => p.to_string(),
        Value::Value(inner) => value_text(inner),
        _ => String::new(),
    }
}

/// Extracts a boolean from a `zvariant::Value`.
pub fn value_bool(value: &Value<'_>) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => value_bool(inner),
        _ => None,
    }
}

/// Extracts the first string argument of a D-Bus message if present.
pub fn first_string(msg: &Message) -> String {
    msg.body()
        .deserialize::<(String,)>()
        .map(|(s,)| s)
        .or_else(|_| msg.body().deserialize::<String>())
        .unwrap_or_default()
}

/// Extracts the first boolean argument of a D-Bus message if present.
pub fn first_bool(msg: &Message) -> Option<bool> {
    msg.body()
        .deserialize::<bool>()
        .or_else(|_| msg.body().deserialize::<(bool,)>().map(|(b,)| b))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn headless_bus_degrades_gracefully_without_address() {
        let bus = Bus::custom(None);
        assert!(bus.connect().await.is_none());
        assert!(bus.get_all_props("org.a", "/a", "org.a").await.is_empty());
        assert!(bus.get_prop("org.a", "/a", "org.a", "P").await.is_none());
        assert!(!bus.call_no_args("org.a", "/a", "org.a", "M").await);
        assert!(bus.list_names().await.is_empty());
        assert!(bus.open_monitor(&[]).await.is_none());
    }
}
