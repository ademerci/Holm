//! The account fake of `ci.md`: an in-process service with the documents, the preconditions and the rules of
//! `formats-account.md` 6, and error answers written by hand from 4.6. It never contacts anything.

use crate::wire::{self, Answer, Request};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub field: String,
    pub text: String,
    pub update_time: String,
}

#[derive(Debug, Default)]
pub struct Fake {
    /// email → (uid, password).
    pub users: BTreeMap<String, (String, String)>,
    /// Path (escaped, as in the URL) → document.
    pub docs: BTreeMap<String, Stored>,
    /// Every request seen, for "no request" tests (T1) and "password in no request" (T4).
    pub log: Vec<Request>,
    /// A clock for `updateTime`.
    pub tick: u64,
    /// Answer every request with "no connection".
    pub offline: bool,
}

fn answer(status: u16, body: String) -> (u16, Vec<u8>) {
    (status, body.into_bytes())
}

fn err(status: u16, code: &str) -> (u16, Vec<u8>) {
    if code.chars().all(|c| c.is_ascii_uppercase() || c == '_') && status == 400 {
        answer(status, format!("{{\"error\":{{\"message\":\"{code}\"}}}}"))
    } else {
        answer(status, format!("{{\"error\":{{\"status\":\"{code}\"}}}}"))
    }
}

impl Fake {
    /// Sends a request; `None` stands for "no connection".
    pub fn send(&mut self, r: &Request) -> Option<(u16, Vec<u8>)> {
        self.log.push(r.clone());
        if self.offline {
            return None;
        }
        let body = r.body.clone().unwrap_or_default();
        let field = |name: &str| -> Option<String> {
            let n =
                holm_base::json::parse(body.as_bytes(), holm_base::json::Source::Network).ok()?;
            let m = crate::members(&n)?;
            match &crate::member(&m, name)?.value {
                holm_base::json::Value::Text(Ok(s)) => Some(s.clone()),
                _ => None,
            }
        };
        if let Some(rest) = r.url.strip_prefix(wire::AUTH) {
            let op = rest.split('?').next().unwrap_or("");
            return Some(match op {
                "signUp" | "signInWithPassword" => {
                    let (Some(email), Some(pw)) = (field("email"), field("password")) else {
                        return Some(err(400, "INVALID_EMAIL"));
                    };
                    if op == "signUp" {
                        if self.users.contains_key(&email) {
                            return Some(err(400, "EMAIL_EXISTS"));
                        }
                        let uid = format!("FAKEUID{:04}", self.users.len() + 1);
                        self.users.insert(email.clone(), (uid, pw.clone()));
                    }
                    match self.users.get(&email) {
                        Some((uid, p)) if *p == pw => answer(
                            200,
                            format!(
                                "{{\"localId\":\"{uid}\",\"idToken\":\"T-{uid}\",\"refreshToken\":\"R-{uid}\",\"expiresIn\":\"3600\"}}"
                            ),
                        ),
                        _ => err(400, "INVALID_LOGIN_CREDENTIALS"),
                    }
                }
                "delete" => {
                    let uid =
                        field("idToken").and_then(|t| t.strip_prefix("T-").map(str::to_owned));
                    self.users.retain(|_, u| Some(&u.0) != uid.as_ref());
                    answer(200, "{}".into())
                }
                _ => err(404, "NOT_FOUND"),
            });
        }
        let Some(path) = r.url.strip_prefix(&format!("{}/", wire::BASE)) else {
            return Some(err(404, "NOT_FOUND"));
        };
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let uid = r
            .bearer
            .as_deref()
            .and_then(|t| t.strip_prefix("T-"))
            .unwrap_or("");
        let segs: Vec<&str> = path.split('/').collect();
        let allowed = match segs.as_slice() {
            ["users", u] => *u == wire::escape(uid),
            ["users", u, "sync", s] => *u == wire::escape(uid) && crate::SECTIONS.contains(s),
            _ => false,
        };
        if uid.is_empty() || uid.len() > 128 || !allowed {
            return Some(err(403, "PERMISSION_DENIED"));
        }
        let vault = segs.len() == 2;
        Some(match r.method {
            "GET" => match self.docs.get(path) {
                None => err(404, "NOT_FOUND"),
                Some(d) => answer(
                    200,
                    format!(
                        "{{\"name\":\"x\",\"fields\":{{\"{}\":{{\"stringValue\":\"{}\"}}}},\"updateTime\":\"{}\"}}",
                        d.field, d.text, d.update_time
                    ),
                ),
            },
            "DELETE" => {
                self.docs.remove(path);
                answer(200, "{}".into())
            }
            "PATCH" => {
                let name = if vault { "vault" } else { "data" };
                let Some(text) = (|| {
                    let n =
                        holm_base::json::parse(body.as_bytes(), holm_base::json::Source::Network)
                            .ok()?;
                    let f =
                        crate::members(&n).and_then(|m| crate::member(&m, "fields").cloned())?;
                    let fm = crate::members(&f)?;
                    if fm.len() != 1 || fm[0].0 != name {
                        return None;
                    }
                    let v = crate::members(fm[0].1)?;
                    match &crate::member(&v, "stringValue")?.value {
                        holm_base::json::Value::Text(Ok(s)) => Some(s.clone()),
                        _ => None,
                    }
                })() else {
                    return Some(err(403, "PERMISSION_DENIED"));
                };
                let section = (!vault).then(|| segs[3]);
                if !wire::sealed_ok(section, &text) {
                    return Some(err(403, "PERMISSION_DENIED"));
                }
                let current = self.docs.get(path);
                if query == "currentDocument.exists=false" {
                    if current.is_some() {
                        return Some(err(409, "ALREADY_EXISTS"));
                    }
                } else if let Some(t) = query.strip_prefix("currentDocument.updateTime=") {
                    match current {
                        None => return Some(err(404, "NOT_FOUND")),
                        Some(d) if wire::escape(&d.update_time) != t => {
                            return Some(err(400, "FAILED_PRECONDITION"));
                        }
                        _ => {}
                    }
                }
                // A stored vault is never replaced (6).
                if vault && current.is_some_and(|d| d.field == "vault") {
                    return Some(err(403, "PERMISSION_DENIED"));
                }
                self.tick += 1;
                let update_time =
                    format!("2026-12-27T08:05:{:02}.{:06}Z", self.tick % 60, self.tick);
                self.docs.insert(
                    path.to_owned(),
                    Stored {
                        field: name.into(),
                        text,
                        update_time,
                    },
                );
                answer(200, "{}".into())
            }
            _ => err(404, "NOT_FOUND"),
        })
    }

    /// `send` as a borrowed answer for the readers of `wire`.
    pub fn call<T>(
        &mut self,
        r: &Request,
        read: impl FnOnce(&Answer) -> Result<T, wire::Error>,
    ) -> Result<T, wire::Error> {
        let (status, body) = self.send(r).ok_or(wire::Error::Offline)?;
        read(&Answer {
            status,
            body: &body,
        })
    }
}
