use std::collections::{HashMap, HashSet};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::security::SecurityGuards;
use crate::settings::Friend;

use super::crypto::{is_guid_n, new_guid_n};
use super::friends::{FriendProfile, InboxEndpoints};
use super::peer_guard::SharingGuards;

fn default_version() -> i32 {
    1
}

/// One member of a group chat: enough to seal a note for them and leave it in their inbox.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct GroupMember {
    pub key: String,
    pub name: String,
    pub topic: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

impl GroupMember {
    pub fn to_friend(&self) -> Friend {
        Friend {
            key: self.key.clone(),
            name: self.name.clone(),
            topic: self.topic.clone(),
            server: self.server.clone(),
            ..Default::default()
        }
    }

    pub fn from_friend(friend: &Friend) -> Self {
        Self {
            key: friend.key.clone(),
            name: friend.name.clone(),
            topic: friend.topic.clone(),
            server: friend.server.clone(),
        }
    }

    /// Whether this member has a valid P-256 public key, inbox topic, and safe non-blocked server URL.
    pub fn is_valid(&self) -> bool {
        self.is_valid_in(
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn is_valid_in(&self, endpoints: &InboxEndpoints, allow_loopback: bool) -> bool {
        if !SharingGuards::is_valid_topic(Some(&self.topic))
            || SharingGuards::try_canonicalize_p256_key(Some(&self.key)).is_none()
        {
            return false;
        }
        if let Some(ref srv) = self.server {
            let normalized = endpoints.normalize_server(Some(srv));
            if normalized.encode_utf16().count() > 200
                || !SharingGuards::is_safe_inbox_server_uri(Some(&normalized), allow_loopback)
            {
                return false;
            }
        }
        true
    }
}

/// A group chat, as this PC knows it. Kept with the chat history (`chats.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ChatGroup {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default = "default_version")]
    pub version: i32,
    pub members: Vec<GroupMember>,
    pub gone: Vec<String>,
    pub created: i64,
}

impl Default for ChatGroup {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            color: None,
            version: 1,
            members: Vec::new(),
            gone: Vec::new(),
            created: 0,
        }
    }
}

impl ChatGroup {
    pub const MAX_NAME: usize = 40;
    pub const MAX_MEMBERS: usize = 16;

    pub fn has(&self, key: &str) -> bool {
        self.members.iter().any(|m| m.key == key)
    }

    pub fn member(&self, key: &str) -> Option<&GroupMember> {
        self.members.iter().find(|m| m.key == key)
    }

    pub fn clean_name(name: Option<&str>) -> Option<String> {
        FriendProfile::clean_text(name, Self::MAX_NAME)
    }

    pub fn new_id() -> String {
        new_guid_n()
    }

    pub fn is_id(id: Option<&str>) -> bool {
        id.is_some_and(is_guid_n)
    }
}

/// One `"group-invite"` note's worth of a group: its name and a share of its members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupInvitePart {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub version: i32,
    pub index: usize,
    pub count: usize,
    pub members: Vec<GroupMember>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Dto {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    c: Option<String>,
    #[serde(default)]
    v: i32,
    #[serde(default)]
    p: i32,
    #[serde(default)]
    q: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    m: Option<Vec<MemberDto>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MemberDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    k: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    t: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    s: Option<String>,
}

/// Splits and validates group invite member lists across <= 4 KB `"group-invite"` notes.
pub struct GroupInvite;

impl GroupInvite {
    pub const MAX_PART_BYTES: usize = 1600;

    pub fn is_valid_topic(topic: &str) -> bool {
        SharingGuards::is_valid_topic(Some(topic))
    }

    /// Splits the group's member list into JSON parts each <= [`Self::MAX_PART_BYTES`].
    pub fn parts(group: &ChatGroup) -> Vec<String> {
        let mut shares: Vec<Vec<MemberDto>> = Vec::new();
        let mut share: Vec<MemberDto> = Vec::new();
        for member in &group.members {
            let dto = MemberDto {
                k: Some(member.key.clone()),
                n: Some(Self::fit(&member.name, 120)),
                t: Some(member.topic.clone()),
                s: member.server.clone(),
            };
            share.push(dto.clone());
            if share.len() > 1 && Self::serialized_size(group, &share) > Self::MAX_PART_BYTES {
                share.pop();
                shares.push(share);
                share = vec![dto];
            }
        }
        if !share.is_empty() {
            shares.push(share);
        }
        let count = shares.len();
        shares
            .into_iter()
            .enumerate()
            .map(|(i, members)| {
                serde_json::to_string(&Self::dto_of(group, members, i as i32, count as i32))
                    .expect("GroupInvite Dto serializes")
            })
            .collect()
    }

    fn dto_of(group: &ChatGroup, members: Vec<MemberDto>, index: i32, count: i32) -> Dto {
        Dto {
            id: Some(group.id.clone()),
            n: Some(Self::fit(&group.name, 160)),
            c: group.color.clone(),
            v: group.version,
            p: index,
            q: count,
            m: Some(members),
        }
    }

    fn serialized_size(group: &ChatGroup, members: &[MemberDto]) -> usize {
        let max_m = ChatGroup::MAX_MEMBERS as i32;
        serde_json::to_vec(&Self::dto_of(group, members.to_vec(), max_m, max_m))
            .map(|v| v.len())
            .unwrap_or(usize::MAX)
    }

    /// Truncates `text` along grapheme boundaries to at most `max_bytes` UTF-8 bytes.
    pub fn fit(text: &str, max_bytes: usize) -> String {
        if text.len() <= max_bytes {
            return text.to_string();
        }
        let mut fitted = String::new();
        let mut bytes = 0usize;
        for g in text.graphemes(true) {
            if bytes + g.len() > max_bytes {
                break;
            }
            bytes += g.len();
            fitted.push_str(g);
        }
        fitted
    }

    /// Parses and validates one received `"group-invite"` JSON part.
    pub fn parse_part(json: Option<&str>) -> Option<GroupInvitePart> {
        Self::parse_part_in(
            json,
            &InboxEndpoints::default(),
            SecurityGuards::allow_loopback_for_tests(),
        )
    }

    pub fn parse_part_in(
        json: Option<&str>,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<GroupInvitePart> {
        let raw = json?;
        if raw.trim().is_empty() || raw.len() > Self::MAX_PART_BYTES {
            return None;
        }
        let dto: Dto = serde_json::from_str(raw).ok()?;
        let id = dto.id.filter(|id| ChatGroup::is_id(Some(id)))?;
        let name = ChatGroup::clean_name(dto.n.as_deref())?;
        if !(1..=ChatGroup::MAX_MEMBERS as i32).contains(&dto.q)
            || dto.p < 0
            || dto.p >= dto.q
            || !(1..=GroupRules::MAX_VERSION).contains(&dto.v)
        {
            return None;
        }
        let raw_members = dto.m?;
        if raw_members.is_empty() || raw_members.len() > ChatGroup::MAX_MEMBERS {
            return None;
        }
        let mut members: Vec<GroupMember> = Vec::with_capacity(raw_members.len());
        for m in raw_members {
            let member = Self::clean_member(&m, endpoints, allow_loopback)?;
            if members.iter().all(|x| x.key != member.key) {
                members.push(member);
            }
        }
        Some(GroupInvitePart {
            id,
            name,
            color: FriendProfile::clean_color(dto.c.as_deref()),
            version: dto.v,
            index: dto.p as usize,
            count: dto.q as usize,
            members,
        })
    }

    fn clean_member(
        m: &MemberDto,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<GroupMember> {
        let key = m.k.as_deref()?;
        let topic = m.t.as_deref()?;
        if !Self::is_valid_topic(topic) {
            return None;
        }
        let key = SharingGuards::try_canonicalize_p256_key(Some(key))?;
        let server = match m.s.as_deref() {
            None => None,
            Some(s) => {
                let norm = endpoints.normalize_server(Some(s));
                if norm.encode_utf16().count() > 200
                    || !SharingGuards::is_safe_inbox_server_uri(Some(&norm), allow_loopback)
                {
                    return None;
                }
                Some(norm)
            }
        };
        let name = FriendProfile::clean_text(m.n.as_deref(), FriendProfile::MAX_NAME)
            .unwrap_or_else(|| "Friend".to_string());
        Some(GroupMember {
            key,
            name,
            topic: topic.to_string(),
            server,
        })
    }
}

/// Reassembles multi-part group invites by sender, group id, and version. Bounded globally and per sender so
/// one peer cannot evict others.
#[derive(Debug, Default)]
pub struct GroupInviteAssembler {
    pending: HashMap<String, (String, Vec<Option<GroupInvitePart>>, Timestamp)>,
}

impl GroupInviteAssembler {
    const PATIENCE_SECS: i64 = 10 * 60;
    const MAX_PENDING: usize = 32;
    pub const MAX_PENDING_PER_SENDER: usize = 4;

    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the complete [`ChatGroup`] once all parts arrive (immediately for 1-part invites).
    pub fn add(
        &mut self,
        sender_key: &str,
        part: GroupInvitePart,
        now: Timestamp,
    ) -> Option<ChatGroup> {
        let canonical_sender = SharingGuards::try_canonicalize_p256_key(Some(sender_key));
        let sender_key = canonical_sender.as_deref().unwrap_or(sender_key);
        let patience = SignedDuration::from_secs(Self::PATIENCE_SECS);
        self.pending
            .retain(|_, (_, _, since)| now.duration_since(*since) <= patience);

        let key = format!("{sender_key}|{}|{}", part.id, part.version);
        let needs_new = self
            .pending
            .get(&key)
            .is_none_or(|(_, parts, _)| parts.len() != part.count);
        if needs_new {
            if !self.pending.contains_key(&key) {
                let mut sender_entries: Vec<(&String, Timestamp)> = self
                    .pending
                    .iter()
                    .filter(|(_, (sender, _, _))| sender == sender_key)
                    .map(|(k, (_, _, since))| (k, *since))
                    .collect();
                if sender_entries.len() >= Self::MAX_PENDING_PER_SENDER {
                    sender_entries.sort_by_key(|(_, since)| *since);
                    let oldest_of_sender = sender_entries[0].0.clone();
                    self.pending.remove(&oldest_of_sender);
                }
                if self.pending.len() >= Self::MAX_PENDING
                    && let Some(oldest_key) = self
                        .pending
                        .iter()
                        .min_by_key(|(_, (_, _, since))| *since)
                        .map(|(k, _)| k.clone())
                {
                    self.pending.remove(&oldest_key);
                }
            }
            self.pending.insert(
                key.clone(),
                (sender_key.to_string(), vec![None; part.count], now),
            );
        }

        let entry = self.pending.get_mut(&key)?;
        let idx = part.index;
        entry.1[idx] = Some(part);
        if entry.1.iter().any(Option::is_none) {
            return None;
        }

        let (_, parts, _) = self.pending.remove(&key)?;
        let mut members: Vec<GroupMember> = Vec::new();
        let mut first_meta: Option<(String, String, Option<String>, i32)> = None;
        for part_opt in parts {
            let p = part_opt?;
            if first_meta.is_none() {
                first_meta = Some((p.id, p.name, p.color, p.version));
            }
            for m in p.members {
                if members.len() >= ChatGroup::MAX_MEMBERS {
                    break;
                }
                if members.iter().all(|x| x.key != m.key) {
                    members.push(m);
                }
            }
        }
        if members.len() < 2 {
            return None;
        }
        let (id, name, color, version) = first_meta?;
        Some(ChatGroup {
            id,
            name,
            color,
            version,
            members,
            gone: Vec::new(),
            created: 0,
        })
    }
}

/// Authorization and monotonic merge rules for group memberships.
pub struct GroupRules;

/// Looks a key up among our own friends, for [`GroupRules::merge_with_known_friends`].
pub type KnownFriendResolver<'a> = dyn Fn(&str) -> Option<Friend> + 'a;

impl GroupRules {
    pub const MAX_VERSION: i32 = 1_000_000;
    pub const MAX_VERSION_JUMP: i32 = 100;

    /// Merges an incoming group invite/update with `existing`; returns `None` if ignored.
    pub fn merge(
        existing: Option<&ChatGroup>,
        incoming: &ChatGroup,
        sender_key: &str,
        my_key: &str,
        sender_is_friend: bool,
        left: bool,
        now: i64,
    ) -> Option<ChatGroup> {
        Self::merge_with_known_friends(
            existing,
            incoming,
            sender_key,
            my_key,
            sender_is_friend,
            left,
            now,
            None,
        )
    }

    /// [`Self::merge`], with a member who is a friend of ours taken from our own card of them
    /// (`resolve_known_friend`) instead of the name, inbox and server the member list claims.
    #[allow(clippy::too_many_arguments)]
    pub fn merge_with_known_friends(
        existing: Option<&ChatGroup>,
        incoming: &ChatGroup,
        sender_key: &str,
        my_key: &str,
        sender_is_friend: bool,
        left: bool,
        now: i64,
        resolve_known_friend: Option<&KnownFriendResolver<'_>>,
    ) -> Option<ChatGroup> {
        let canon_sender = SharingGuards::try_canonicalize_p256_key(Some(sender_key));
        let sender_key = canon_sender.as_deref().unwrap_or(sender_key);
        let canon_me = SharingGuards::try_canonicalize_p256_key(Some(my_key));
        let my_key = canon_me.as_deref().unwrap_or(my_key);
        if !(1..=Self::MAX_VERSION).contains(&incoming.version) {
            return None;
        }
        if !incoming.has(my_key) || !incoming.has(sender_key) || left {
            return None;
        }

        let resolve_member = |m: &GroupMember| -> GroupMember {
            let key = SharingGuards::try_canonicalize_p256_key(Some(&m.key))
                .unwrap_or_else(|| m.key.clone());
            if let Some(known) = resolve_known_friend.and_then(|resolve| resolve(&key)) {
                return GroupMember::from_friend(&known);
            }
            GroupMember {
                key,
                name: m.name.clone(),
                topic: m.topic.clone(),
                server: m.server.clone(),
            }
        };

        let Some(existing) = existing else {
            if sender_key != my_key && !sender_is_friend {
                return None;
            }
            return Some(ChatGroup {
                id: incoming.id.clone(),
                name: incoming.name.clone(),
                color: incoming.color.clone(),
                version: incoming.version,
                members: incoming
                    .members
                    .iter()
                    .take(ChatGroup::MAX_MEMBERS)
                    .map(resolve_member)
                    .collect(),
                gone: Vec::new(),
                created: now,
            });
        };

        if sender_key != my_key && !existing.has(sender_key) {
            return None;
        }
        // Prevent any member from freezing metadata permanently with a huge version.
        if incoming.version > existing.version.saturating_add(Self::MAX_VERSION_JUMP) {
            return None;
        }
        let gone_set: HashSet<&str> = existing.gone.iter().map(String::as_str).collect();
        let added: Vec<GroupMember> = incoming
            .members
            .iter()
            .map(resolve_member)
            .filter(|m| !existing.has(&m.key) && !gone_set.contains(m.key.as_str()))
            .collect();
        let newer = incoming.version > existing.version;
        let room = ChatGroup::MAX_MEMBERS.saturating_sub(existing.members.len());
        if !newer && (added.is_empty() || room == 0) {
            return None;
        }
        let mut members: Vec<GroupMember> = existing.members.iter().map(resolve_member).collect();
        members.extend(added.into_iter().take(room));
        Some(ChatGroup {
            id: existing.id.clone(),
            name: if newer {
                incoming.name.clone()
            } else {
                existing.name.clone()
            },
            color: if newer {
                incoming.color.clone()
            } else {
                existing.color.clone()
            },
            version: existing.version.max(incoming.version),
            members,
            gone: existing.gone.clone(),
            created: existing.created,
        })
    }

    /// Removes `member_key` and records a tombstone so stale invites cannot re-add them.
    pub fn leave(group: &mut ChatGroup, member_key: &str) -> bool {
        let canonical = SharingGuards::try_canonicalize_p256_key(Some(member_key));
        let member_key = canonical.as_deref().unwrap_or(member_key);
        let before = group.members.len();
        group.members.retain(|m| {
            m.key != member_key
                && SharingGuards::try_canonicalize_p256_key(Some(&m.key)).as_deref()
                    != Some(member_key)
        });
        if group.members.len() == before {
            return false;
        }
        if !group.gone.iter().any(|k| k == member_key) {
            group.gone.push(member_key.to_string());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::chat::ChatText;
    use crate::sharing::crypto::new_guid_n;
    use crate::sharing::friends::{FriendIdentity, FriendNote, FriendNoteKind, FriendNotes};

    #[test]
    fn group_invite_of_16_members_splits_under_4kb_and_reassembles_out_of_order() {
        let ids: Vec<FriendIdentity> = (0..ChatGroup::MAX_MEMBERS)
            .map(|i| {
                FriendIdentity::create(&format!("Member {i:02} 🎉"), Some(FriendIdentity::RELAY_SERVER))
                    .unwrap()
            })
            .collect();
        let alice = &ids[0];
        let bob = &ids[1];
        let group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Weekend Squad".into(),
            color: Some("#34C759".into()),
            version: 1,
            members: ids
                .iter()
                .map(|id| GroupMember::from_friend(&id.as_friend()))
                .collect(),
            gone: Vec::new(),
            created: 0,
        };

        let parts = GroupInvite::parts(&group);
        assert!(parts.len() >= 2);
        assert!(parts.iter().all(|p| p.len() <= GroupInvite::MAX_PART_BYTES));

        let sealed_notes: Vec<String> = parts
            .iter()
            .map(|p| {
                let mut note = FriendNote::new(FriendNoteKind::GroupInvite, &alice.name, 100);
                note.text = Some(p.clone());
                note.group_id = Some(group.id.clone());
                FriendNotes::seal(alice, &bob.as_friend(), &note).unwrap()
            })
            .collect();
        assert!(sealed_notes.iter().all(|n| n.encode_utf16().count() < 4096));

        let mut assembler = GroupInviteAssembler::new();
        let now: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
        let mut assembled = None;
        for (idx, sealed) in sealed_notes.iter().enumerate().rev() {
            let (opened, sender) = FriendNotes::open(bob, sealed).unwrap();
            assert_eq!(sender, alice.public_key);
            assert_eq!(opened.kind, FriendNoteKind::GroupInvite);
            let parsed = GroupInvite::parse_part(opened.text.as_deref()).unwrap();
            assembled = assembler.add(&sender, parsed, now);
            if idx > 0 {
                assert!(assembled.is_none());
            }
        }

        let assembled = assembled.unwrap();
        assert_eq!(assembled.id, group.id);
        assert_eq!(assembled.name, "Weekend Squad");
        assert_eq!(assembled.color.as_deref(), Some("#34C759"));
        assert_eq!(assembled.members.len(), ChatGroup::MAX_MEMBERS);

        let mut expected_keys: Vec<String> = ids.iter().map(|i| i.public_key.clone()).collect();
        expected_keys.sort();
        let mut got_keys: Vec<String> = assembled.members.iter().map(|m| m.key.clone()).collect();
        got_keys.sort();
        assert_eq!(got_keys, expected_keys);
    }

    #[test]
    fn group_rules_enforce_membership_authorization_and_leave_tombstones() {
        let alice = FriendIdentity::create("Alice", None).unwrap();
        let bob = FriendIdentity::create("Bob", None).unwrap();
        let carol = FriendIdentity::create("Carol", None).unwrap();
        let dave = FriendIdentity::create("Dave", None).unwrap();
        let outsider = FriendIdentity::create("Outsider", None).unwrap();

        let initial = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Crew".into(),
            color: None,
            version: 1,
            members: vec![
                GroupMember::from_friend(&alice.as_friend()),
                GroupMember::from_friend(&bob.as_friend()),
            ],
            gone: Vec::new(),
            created: 0,
        };

        assert!(
            GroupRules::merge(
                None,
                &initial,
                &alice.public_key,
                &bob.public_key,
                false,
                false,
                10
            )
            .is_none()
        );

        let joined = GroupRules::merge(
            None,
            &initial,
            &alice.public_key,
            &bob.public_key,
            true,
            false,
            10,
        )
        .unwrap();
        assert_eq!(joined.members.len(), 2);

        let hijack = ChatGroup {
            id: initial.id.clone(),
            name: "Hijacked".into(),
            color: None,
            version: 99,
            members: vec![
                GroupMember::from_friend(&outsider.as_friend()),
                GroupMember::from_friend(&bob.as_friend()),
            ],
            gone: Vec::new(),
            created: 0,
        };
        assert!(
            GroupRules::merge(
                Some(&joined),
                &hijack,
                &outsider.public_key,
                &bob.public_key,
                true,
                false,
                20
            )
            .is_none()
        );

        let with_carol = ChatGroup {
            id: initial.id.clone(),
            name: "Crew".into(),
            color: None,
            version: 2,
            members: vec![
                GroupMember::from_friend(&alice.as_friend()),
                GroupMember::from_friend(&bob.as_friend()),
                GroupMember::from_friend(&carol.as_friend()),
            ],
            gone: Vec::new(),
            created: 0,
        };
        let mut merged = GroupRules::merge(
            Some(&joined),
            &with_carol,
            &alice.public_key,
            &bob.public_key,
            true,
            false,
            30,
        )
        .unwrap();
        assert_eq!(merged.members.len(), 3);
        assert!(merged.has(&carol.public_key));

        assert!(GroupRules::leave(&mut merged, &carol.public_key));
        assert!(!merged.has(&carol.public_key));

        let stale_with_dave = ChatGroup {
            id: initial.id.clone(),
            name: "Crew".into(),
            color: None,
            version: 3,
            members: vec![
                GroupMember::from_friend(&alice.as_friend()),
                GroupMember::from_friend(&bob.as_friend()),
                GroupMember::from_friend(&carol.as_friend()),
                GroupMember::from_friend(&dave.as_friend()),
            ],
            gone: Vec::new(),
            created: 0,
        };
        let after_leave = GroupRules::merge(
            Some(&merged),
            &stale_with_dave,
            &alice.public_key,
            &bob.public_key,
            true,
            false,
            40,
        )
        .unwrap();
        assert!(!after_leave.has(&carol.public_key));
        assert!(after_leave.has(&dave.public_key));

        assert!(
            GroupRules::merge(
                None,
                &stale_with_dave,
                &alice.public_key,
                &bob.public_key,
                true,
                true,
                50
            )
            .is_none()
        );
    }

    #[test]
    fn group_chat_gif_reaction_leave_and_edit_notes_round_trip() {
        let alice = FriendIdentity::create("Alice", None).unwrap();
        let bob = FriendIdentity::create("Bob", None).unwrap();
        let group_id = ChatGroup::new_id();
        let msg_id = new_guid_n();

        let max_text = "x".repeat(ChatText::MAX_BYTES);
        let mut max_note = FriendNote::new(FriendNoteKind::GroupChat, "Alice", 100);
        max_note.text = Some(max_text.clone());
        max_note.message_id = Some(msg_id.clone());
        max_note.group_id = Some(group_id.clone());
        let sealed_max = FriendNotes::seal(&alice, &bob.as_friend(), &max_note).unwrap();
        assert!(sealed_max.encode_utf16().count() < 4096);

        let (opened_max, sender) = FriendNotes::open(&bob, &sealed_max).unwrap();
        assert_eq!(sender, alice.public_key);
        assert_eq!(opened_max.kind, FriendNoteKind::GroupChat);
        assert_eq!(opened_max.text.as_deref(), Some(max_text.as_str()));
        assert_eq!(opened_max.group_id.as_deref(), Some(group_id.as_str()));

        let good_gif = "https://media.giphy.com/media/abc123/giphy.gif";
        let mut good_gif_note = FriendNote::new(FriendNoteKind::GroupChat, "Alice", 101);
        good_gif_note.text = Some(good_gif.into());
        good_gif_note.message_id = Some(new_guid_n());
        good_gif_note.gif = Some(good_gif.into());
        good_gif_note.group_id = Some(group_id.clone());
        let (opened_good, _) =
            FriendNotes::open(&bob, &FriendNotes::seal(&alice, &bob.as_friend(), &good_gif_note).unwrap())
                .unwrap();
        assert_eq!(opened_good.gif.as_deref(), Some(good_gif));

        let evil_gif = "https://evil.example/tracker.gif";
        let mut evil_gif_note = FriendNote::new(FriendNoteKind::GroupChat, "Alice", 102);
        evil_gif_note.text = Some(evil_gif.into());
        evil_gif_note.message_id = Some(new_guid_n());
        evil_gif_note.gif = Some(evil_gif.into());
        evil_gif_note.group_id = Some(group_id.clone());
        let (opened_evil, _) =
            FriendNotes::open(&bob, &FriendNotes::seal(&alice, &bob.as_friend(), &evil_gif_note).unwrap())
                .unwrap();
        assert!(opened_evil.gif.is_none());

        let mut react_note = FriendNote::new(FriendNoteKind::GroupReaction, "Alice", 103);
        react_note.text = Some("🔥".into());
        react_note.message_id = Some(msg_id.clone());
        react_note.group_id = Some(group_id.clone());
        let (react, _) =
            FriendNotes::open(&bob, &FriendNotes::seal(&alice, &bob.as_friend(), &react_note).unwrap())
                .unwrap();
        assert_eq!(react.kind, FriendNoteKind::GroupReaction);
        assert_eq!(react.text.as_deref(), Some("🔥"));

        let mut leave_note = FriendNote::new(FriendNoteKind::GroupLeave, "Alice", 104);
        leave_note.group_id = Some(group_id.clone());
        let (leave, _) =
            FriendNotes::open(&bob, &FriendNotes::seal(&alice, &bob.as_friend(), &leave_note).unwrap())
                .unwrap();
        assert_eq!(leave.kind, FriendNoteKind::GroupLeave);
        assert_eq!(leave.group_id.as_deref(), Some(group_id.as_str()));

        // Blocked fork server member rejects group invite part
        let fork = FriendIdentity::create("Fork", Some("https://holynotch.elifox.ch")).unwrap();
        let blocked_member = GroupMember::from_friend(&fork.as_friend());
        assert!(!blocked_member.is_valid());
        assert!(GroupMember::from_friend(&alice.as_friend()).is_valid());
        let poisoned_group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Squad".into(),
            color: None,
            version: 1,
            members: vec![GroupMember::from_friend(&alice.as_friend()), blocked_member],
            gone: Vec::new(),
            created: 0,
        };
        let parts = GroupInvite::parts(&poisoned_group);
        assert_eq!(parts.len(), 1);
        assert!(GroupInvite::parse_part(Some(&parts[0])).is_none());
    }

    #[test]
    fn group_rules_blocks_version_freeze_and_prefers_local_friends() {
        let me = FriendIdentity::create("Alice", Some(FriendIdentity::RELAY_SERVER)).unwrap();
        let bob = FriendIdentity::create("Bob", Some(FriendIdentity::RELAY_SERVER)).unwrap();
        let carol = FriendIdentity::create("Carol", Some(FriendIdentity::RELAY_SERVER)).unwrap();
        let two = || {
            vec![
                GroupMember::from_friend(&me.as_friend()),
                GroupMember::from_friend(&bob.as_friend()),
            ]
        };

        let existing = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Team".into(),
            color: None,
            version: 1,
            members: two(),
            gone: Vec::new(),
            created: 0,
        };

        // Huge version jump (i32::MAX) must be rejected.
        let mut freeze_attempt = existing.clone();
        freeze_attempt.name = "Hijacked".into();
        freeze_attempt.version = i32::MAX;
        assert!(
            GroupRules::merge(
                Some(&existing),
                &freeze_attempt,
                &bob.public_key,
                &me.public_key,
                true,
                false,
                1000
            )
            .is_none()
        );
        // So must a jump of more than MAX_VERSION_JUMP; one within it goes through.
        freeze_attempt.version = existing.version + GroupRules::MAX_VERSION_JUMP + 1;
        assert!(
            GroupRules::merge(
                Some(&existing),
                &freeze_attempt,
                &bob.public_key,
                &me.public_key,
                true,
                false,
                1000
            )
            .is_none()
        );
        freeze_attempt.version = existing.version + GroupRules::MAX_VERSION_JUMP;
        assert_eq!(
            GroupRules::merge(
                Some(&existing),
                &freeze_attempt,
                &bob.public_key,
                &me.public_key,
                true,
                false,
                1000
            )
            .unwrap()
            .name,
            "Hijacked"
        );

        // GroupInviteAssembler caps pending per sender at 4 (evicting oldest pending for that sender).
        let mut assembler = GroupInviteAssembler::new();
        let now = Timestamp::now();
        let member_list = two();
        let ids: Vec<String> = (0..GroupInviteAssembler::MAX_PENDING_PER_SENDER + 2)
            .map(|_| ChatGroup::new_id())
            .collect();
        let part = |id: &str, name: String, index: usize| GroupInvitePart {
            id: id.to_string(),
            name,
            color: None,
            version: 1,
            index,
            count: 2,
            members: vec![member_list[index].clone()],
        };
        for (i, id) in ids.iter().enumerate() {
            let at = now + SignedDuration::from_secs(i as i64);
            assert!(assembler.add(&bob.public_key, part(id, format!("G{i}"), 0), at).is_none());
        }
        // Oldest partial group (ids[0]) was evicted when bob exceeded the cap; the newest completes.
        assert!(
            assembler
                .add(&bob.public_key, part(&ids[0], "G0".into(), 1), now + SignedDuration::from_secs(20))
                .is_none()
        );
        let last = ids.len() - 1;
        assert!(
            assembler
                .add(
                    &bob.public_key,
                    part(&ids[last], format!("G{last}"), 1),
                    now + SignedDuration::from_secs(21)
                )
                .is_some()
        );

        // Local friend card takes precedence over untrusted group-supplied server/topic/name.
        let mut local_bob = bob.as_friend();
        local_bob.name = "Real Bob".into();
        local_bob.server = Some(FriendIdentity::RELAY_SERVER.to_string());
        let spoofed_group = ChatGroup {
            id: ChatGroup::new_id(),
            name: "Group2".into(),
            color: None,
            version: 1,
            members: vec![
                GroupMember::from_friend(&me.as_friend()),
                GroupMember {
                    key: bob.public_key.clone(),
                    name: "Spoofed Bob".into(),
                    topic: "wnf-spoofedtopic123456".into(),
                    server: Some("https://evil.example".into()),
                },
                GroupMember::from_friend(&carol.as_friend()),
            ],
            gone: Vec::new(),
            created: 0,
        };
        let resolve = |k: &str| (k == local_bob.key).then(|| local_bob.clone());
        let merged = GroupRules::merge_with_known_friends(
            None,
            &spoofed_group,
            &carol.public_key,
            &me.public_key,
            true,
            false,
            1000,
            Some(&resolve),
        )
        .unwrap();
        let bob_member = merged.member(&bob.public_key).unwrap();
        assert_eq!(bob_member.name, "Real Bob");
        assert_eq!(bob_member.topic, local_bob.topic);
        assert_eq!(bob_member.server.as_deref(), Some(FriendIdentity::RELAY_SERVER));

        // A padded copy of a member's key still names that member when they leave.
        let mut group = existing.clone();
        assert!(GroupRules::leave(&mut group, &format!("{}==", bob.public_key)));
        assert!(!group.has(&bob.public_key));
        assert_eq!(group.gone, vec![bob.public_key.clone()]);
    }
}
