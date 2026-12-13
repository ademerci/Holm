use std::net::{IpAddr, SocketAddrV4};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};

use thiserror::Error;
use tokio::sync::watch;

pub mod chat;
pub mod chat_crypto;
pub mod crypto;
pub mod dev_rank;
pub mod file_transfer;
pub mod friend_invite;
pub mod friends;
pub mod friends_service;
pub mod group_chat;
pub mod inbox;
pub mod nearby;
pub mod own_devices;
pub mod peer_guard;
pub mod phone_share;
pub mod relay_link;
pub mod screen_stream;
pub mod secure_channel;
pub mod send_later;
pub mod share_code;
pub mod video_call;
pub mod waves;

pub use chat::{
    ChatMessageMeta, ChatReaction, ChatSaveScheduler, ChatState, ChatStorageKeyFn, ChatStore,
    ChatText, FriendMessage, StoredChatGroup, StoredGroupMember, clamp_server_timestamp,
    clean_gif_url, from_typed_gif_url, is_trusted_gif_host,
};
pub use chat_crypto::ChatCrypto;
pub use crypto::{
    CryptoError, base64url_decode, base64url_encode, derive_key_from_hash,
    derive_key_from_hash_ephemeral, export_p256_private_pkcs8, export_p256_private_scalar_d,
    export_p256_spki_der, generate_p256_keypair, hex_decode, hex_lower, hex_upper,
    import_p256_private_pkcs8, import_p256_private_raw, is_guid_d, is_guid_n, new_guid_d,
    new_guid_n,
};
pub use dev_rank::{DevRank, DevRanks};
pub use file_transfer::{
    FileTransfer, ShareFile, ShareOffer, TransferError, TransferGuards, TransferTimeouts,
};
pub use friend_invite::FriendInvite;
pub use friends::{
    FriendActivity, FriendExt, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes,
    FriendProfile, InboxEndpoints, OwnDevice, OwnDevices,
};
pub use friends_service::{
    ExportedIdentity, FriendProofAttempts, FriendRequestResult, FriendsCallbacks, FriendsService,
    InviteResult,
};
pub use group_chat::{
    ChatGroup, GroupInvite, GroupInviteAssembler, GroupInvitePart, GroupMember, GroupRules,
};
pub use inbox::{FriendInbox, InboxEvent};
pub use nearby::{NearbyError, NearbyPeer, NearbyService};
pub use peer_guard::{PeerEventKind, PeerGuard, SharingGuards};
pub use phone_share::{
    LanAddress, PhoneFile, PhoneRequest, PhoneShare, PhoneShareCallbacks, RouteKind, RouteResult,
};
pub use relay_link::{RelayError, RelayLink};
pub use screen_stream::{StreamError, StreamHost, StreamProtocol};
pub use secure_channel::{ChannelError, RecvHalf, SecureChannel};
pub use send_later::SendLater;
pub use share_code::ShareCode;
pub use video_call::{
    AudioChunker, CallAnswer, CallEnd, CallError, CallPlayout, CallProtocol, CallSession,
};
pub use waves::WaveLimit;

/// Network adapter classification for `LanAddress::pick`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanInterfaceType {
    Unknown,
    Ethernet,
    Wireless80211,
    GigabitEthernet,
    FastEthernetT,
    FastEthernetFx,
    Ethernet3Megabit,
    Ppp,
    Tunnel,
    Loopback,
    Other(i32),
}

/// Candidate local network interface address for `PhoneShare` LAN hosting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanCandidate {
    pub name: String,
    pub description: String,
    pub kind: LanInterfaceType,
    pub up: bool,
    pub address: IpAddr,
    pub has_gateway: bool,
}

/// Cooperative cancellation token with hierarchical child propagation.
#[derive(Clone, Debug)]
pub struct CancelToken {
    inner: Arc<CancelInner>,
}

#[derive(Debug)]
struct CancelInner {
    tx: watch::Sender<bool>,
    rx: watch::Receiver<bool>,
    children: Mutex<Vec<Weak<CancelInner>>>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            inner: Arc::new(CancelInner {
                tx,
                rx,
                children: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn cancel(&self) {
        let _ = self.inner.tx.send(true);
        let children = {
            let mut guard = self
                .inner
                .children
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let list: Vec<Arc<CancelInner>> = guard.iter().filter_map(Weak::upgrade).collect();
            guard.clear();
            list
        };
        for child in children {
            Self { inner: child }.cancel();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        *self.inner.rx.borrow()
    }

    pub async fn cancelled(&self) {
        let mut rx = self.inner.rx.clone();
        if *rx.borrow_and_update() {
            return;
        }
        while rx.changed().await.is_ok() {
            if *rx.borrow() {
                return;
            }
        }
    }

    pub fn child_token(&self) -> Self {
        let child = Self::new();
        if self.is_cancelled() {
            child.cancel();
            return child;
        }
        {
            let mut guard = self
                .inner
                .children
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            guard.retain(|w| w.strong_count() > 0);
            guard.push(Arc::downgrade(&child.inner));
        }
        // Re-check in case cancel() raced with pushing into children.
        if self.is_cancelled() {
            child.cancel();
        }
        child
    }
}

/// Unified sharing error across friends, invites, inbox, and OS sealing boundaries.
#[derive(Debug, Error)]
pub enum SharingError {
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("channel error: {0}")]
    Channel(#[from] ChannelError),
    #[error("relay error: {0}")]
    Relay(#[from] RelayError),
    #[error("nearby error: {0}")]
    Nearby(#[from] NearbyError),
    #[error("transfer error: {0}")]
    Transfer(#[from] TransferError),
    #[error("stream error: {0}")]
    Stream(#[from] StreamError),
    #[error("call error: {0}")]
    Call(#[from] CallError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("identity seal error: {0}")]
    Identity(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("operation timed out")]
    Timeout,
}

/// Decouples `holm-core` key sealing from `holm-platform` (`IIdentityPlatform`).
pub trait IdentitySeal: Send + Sync {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError>;
    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, SharingError>;
    fn account_name(&self) -> String;
    fn device_name(&self) -> String;
}

/// Abstracts OS disk free space and LAN interface discovery so `holm-core` stays OS-agnostic.
pub trait SharingSystem: Send + Sync {
    fn available_free_bytes(&self, folder: &Path) -> Option<u64>;
    fn lan_candidates(&self) -> Vec<LanCandidate>;
    fn ipv4_broadcast_targets(&self, port: u16) -> Vec<SocketAddrV4>;
}

/// Default `SharingSystem` used when OS-level probes are not injected.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopSharingSystem;

impl SharingSystem for NoopSharingSystem {
    fn available_free_bytes(&self, _folder: &Path) -> Option<u64> {
        None
    }

    fn lan_candidates(&self) -> Vec<LanCandidate> {
        Vec::new()
    }

    fn ipv4_broadcast_targets(&self, _port: u16) -> Vec<SocketAddrV4> {
        Vec::new()
    }
}
