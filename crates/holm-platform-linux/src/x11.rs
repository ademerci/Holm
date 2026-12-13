//! Shared pure-Rust `x11rb` helpers, Wayland session detection, and `$PATH` executable lookup.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;

/// Returns `true` when running inside a Wayland session (`WAYLAND_DISPLAY` or `XDG_SESSION_TYPE=wayland`).
pub fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
}

/// Searches `$PATH` (default `/usr/bin:/bin`) for an executable file named `name`.
pub fn find_exe(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
    find_exe_in(name, &path_var)
}

/// [`find_exe`] in the folders of `path_env`. A relative folder (`.`, `bin`) is skipped: what it
/// names depends on where Holm was started.
pub fn find_exe_in(name: &str, path_env: &str) -> Option<PathBuf> {
    if name.trim().is_empty() || name.contains(['/', '\\', '\0']) || name.contains("..") {
        return None;
    }
    for folder in path_env.split(':') {
        if !folder.starts_with('/') {
            continue;
        }
        let candidate = Path::new(folder).join(name);
        if let Ok(meta) = std::fs::metadata(&candidate)
            && meta.is_file()
            && (meta.permissions().mode() & 0o111) != 0
        {
            return Some(candidate);
        }
    }
    None
}

/// Connects to the current X11 display if `DISPLAY` is set and non-empty.
pub fn try_connect() -> Option<(RustConnection, usize)> {
    let display = std::env::var("DISPLAY").ok()?;
    if display.trim().is_empty() {
        return None;
    }
    RustConnection::connect(None).ok()
}

pub fn intern_atom(conn: &RustConnection, name: &str) -> Option<u32> {
    conn.intern_atom(false, name.as_bytes())
        .ok()?
        .reply()
        .ok()
        .map(|r| r.atom)
}

pub fn send_client_message_to_root(
    conn: &RustConnection,
    root: Window,
    window: Window,
    msg_type: u32,
    data: [u32; 5],
) {
    let event = ClientMessageEvent::new(32, window, msg_type, data);
    let _ = conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
        event,
    );
}

pub fn change_property_atoms(conn: &RustConnection, window: Window, prop: u32, atoms: &[u32]) {
    let bytes: Vec<u8> = atoms.iter().flat_map(|a| a.to_ne_bytes()).collect();
    let _ = conn.change_property(
        PropMode::REPLACE,
        window,
        prop,
        AtomEnum::ATOM,
        32,
        atoms.len() as u32,
        &bytes,
    );
}

pub fn get_property_u32(conn: &RustConnection, window: Window, prop: u32) -> Vec<u32> {
    let Ok(cookie) = conn.get_property(false, window, prop, AtomEnum::ANY, 0, 64) else {
        return Vec::new();
    };
    let Ok(reply) = cookie.reply() else {
        return Vec::new();
    };
    if reply.format != 32 {
        return Vec::new();
    }
    reply.value32().map(|it| it.collect()).unwrap_or_default()
}

pub fn find_keycode(conn: &RustConnection, keysym: u32) -> Option<u8> {
    let setup = conn.setup();
    let min = setup.min_keycode;
    let max = setup.max_keycode;
    if max < min {
        return None;
    }
    let count = max - min + 1;
    let reply = conn.get_keyboard_mapping(min, count).ok()?.reply().ok()?;
    let syms_per_code = reply.keysyms_per_keycode as usize;
    if syms_per_code == 0 {
        return None;
    }
    for (idx, chunk) in reply.keysyms.chunks(syms_per_code).enumerate() {
        if chunk.contains(&keysym) {
            return u8::try_from(min as usize + idx).ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_try_connect_degrades_when_display_absent() {
        let _lock = holm_core::diag::Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let prev_disp = std::env::var_os("DISPLAY");
        let prev_wl = std::env::var_os("WAYLAND_DISPLAY");
        let prev_sess = std::env::var_os("XDG_SESSION_TYPE");
        unsafe {
            std::env::remove_var("DISPLAY");
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("XDG_SESSION_TYPE");
        }
        assert!(try_connect().is_none());
        assert!(!is_wayland_session());

        unsafe {
            std::env::set_var("WAYLAND_DISPLAY", "wayland-0");
        }
        assert!(is_wayland_session());
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::set_var("XDG_SESSION_TYPE", "Wayland");
        }
        assert!(is_wayland_session());

        unsafe {
            match prev_disp {
                Some(v) => std::env::set_var("DISPLAY", v),
                None => std::env::remove_var("DISPLAY"),
            }
            match prev_wl {
                Some(v) => std::env::set_var("WAYLAND_DISPLAY", v),
                None => std::env::remove_var("WAYLAND_DISPLAY"),
            }
            match prev_sess {
                Some(v) => std::env::set_var("XDG_SESSION_TYPE", v),
                None => std::env::remove_var("XDG_SESSION_TYPE"),
            }
        }
    }
}
