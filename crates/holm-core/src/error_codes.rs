use std::error::Error;
use std::io;

use crate::sharing::SharingError;
use crate::sharing::crypto::CryptoError;
use crate::sharing::file_transfer::TransferError;
use crate::sharing::relay_link::RelayError;
use crate::sharing::screen_stream::StreamError;
use crate::sharing::secure_channel::ChannelError;
use crate::sharing::video_call::CallError;

/// Classification result returned by [`ErrorCodes::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorInfo {
    pub code: &'static str,
    pub reason: String,
}

/// Short codes for transfer, stream, and inbox failures (`Error HM-R02 · ...`),
/// matching C# `WinNotch.ErrorCodes`.
pub struct ErrorCodes;

impl ErrorCodes {
    /// The relay or inbox server couldn't be reached (DNS, no internet, port 4001 blocked).
    pub const RELAY_UNREACHABLE: &'static str = "HM-R01";
    /// The relay was reached, but the other side never came to it within the wait.
    pub const PARTNER_NO_SHOW: &'static str = "HM-R02";
    /// The connection dropped in the middle (Wi-Fi, sleep, the relay closed it).
    pub const DROPPED: &'static str = "HM-R03";
    /// The friend's inbox couldn't take the invitation (server down, refused, rate-limited).
    pub const INBOX_FAILED: &'static str = "HM-I01";
    /// The encrypted data didn't check out (a wrong code, or both sides on different keys).
    pub const CRYPTO: &'static str = "HM-C01";
    /// The other side sent something Holm doesn't understand (another version, damaged data).
    pub const PROTOCOL: &'static str = "HM-P01";
    /// Reading or writing a file on this computer failed (disk full, no permission).
    pub const LOCAL_FILE: &'static str = "HM-F01";
    /// The screen couldn't be read for a stream.
    pub const SCREEN_CAPTURE: &'static str = "HM-S01";
    /// Anything else: the error type names it.
    pub const UNKNOWN: &'static str = "HM-X00";

    /// Classifies any standard Rust error into its `(Code, Reason)` pair.
    pub fn of(err: &(dyn Error + 'static)) -> ErrorInfo {
        if let Some(sharing) = err.downcast_ref::<SharingError>() {
            return Self::of_sharing(sharing);
        }
        if let Some(crypto) = err.downcast_ref::<CryptoError>() {
            let _ = crypto;
            return Self::crypto();
        }
        if let Some(channel) = err.downcast_ref::<ChannelError>() {
            return Self::of_channel(channel);
        }
        if let Some(relay) = err.downcast_ref::<RelayError>() {
            return Self::of_relay(relay);
        }
        if let Some(transfer) = err.downcast_ref::<TransferError>() {
            return Self::of_transfer(transfer);
        }
        if let Some(stream) = err.downcast_ref::<StreamError>() {
            return Self::of_stream(stream);
        }
        if let Some(call) = err.downcast_ref::<CallError>() {
            return Self::of_call(call);
        }
        if let Some(req) = err.downcast_ref::<reqwest::Error>() {
            return Self::of_reqwest(req);
        }
        if err.downcast_ref::<tokio::time::error::Elapsed>().is_some() {
            return Self::partner_no_show();
        }
        if let Some(io_err) = err.downcast_ref::<io::Error>() {
            return Self::of_io(io_err);
        }
        ErrorInfo {
            code: Self::UNKNOWN,
            reason: err.to_string(),
        }
    }

    pub fn of_sharing(err: &SharingError) -> ErrorInfo {
        match err {
            SharingError::Crypto(_) => Self::crypto(),
            SharingError::Channel(c) => Self::of_channel(c),
            SharingError::Relay(r) => Self::of_relay(r),
            SharingError::Transfer(t) => Self::of_transfer(t),
            SharingError::Stream(s) => Self::of_stream(s),
            SharingError::Call(c) => Self::of_call(c),
            SharingError::Io(io_err) => Self::of_io(io_err),
            SharingError::Json(_) | SharingError::InvalidInput(_) => Self::protocol(),
            SharingError::Cancelled | SharingError::Timeout => Self::partner_no_show(),
            SharingError::Identity(_) => Self::crypto(),
            SharingError::Nearby(n) => ErrorInfo {
                code: Self::UNKNOWN,
                reason: n.to_string(),
            },
        }
    }

    pub fn of_channel(err: &ChannelError) -> ErrorInfo {
        match err {
            ChannelError::AuthenticationFailed => Self::crypto(),
            ChannelError::BadFrameLength | ChannelError::FrameTooLarge => Self::protocol(),
            ChannelError::UnexpectedEof | ChannelError::Closed => ErrorInfo {
                code: Self::DROPPED,
                reason: "the connection was closed".to_string(),
            },
            ChannelError::InvalidKeyLength | ChannelError::CounterOverflow => Self::crypto(),
            ChannelError::Io(io_err) => Self::of_io(io_err),
        }
    }

    pub fn of_relay(err: &RelayError) -> ErrorInfo {
        match err {
            RelayError::DnsFailed(io_err) => ErrorInfo {
                code: Self::RELAY_UNREACHABLE,
                reason: format!("couldn't reach the relay ({:?})", io_err.kind()),
            },
            RelayError::Unreachable => ErrorInfo {
                code: Self::RELAY_UNREACHABLE,
                reason: "couldn't reach the relay".to_string(),
            },
            RelayError::Closed => ErrorInfo {
                code: Self::DROPPED,
                reason: "the connection was closed".to_string(),
            },
            RelayError::UnexpectedReply | RelayError::Rejected(_) => Self::protocol(),
            RelayError::InvalidTokenLength => Self::crypto(),
            RelayError::Cancelled => Self::partner_no_show(),
            RelayError::Io(io_err) => Self::of_io(io_err),
        }
    }

    pub fn of_transfer(err: &TransferError) -> ErrorInfo {
        match err {
            TransferError::NoDiskSpace => ErrorInfo {
                code: Self::LOCAL_FILE,
                reason: "the disk is full".to_string(),
            },
            TransferError::OfferTimeout
            | TransferError::FrameIdleTimeout
            | TransferError::Cancelled
            | TransferError::SenderCancelled => Self::partner_no_show(),
            TransferError::BadFileCount
            | TransferError::BadTextOffer
            | TransferError::TooLarge
            | TransferError::InvalidData(_)
            | TransferError::FileShort(_) => Self::protocol(),
            TransferError::Channel(c) => Self::of_channel(c),
            TransferError::Io(io_err) => Self::of_io(io_err),
        }
    }

    pub fn of_stream(err: &StreamError) -> ErrorInfo {
        match err {
            StreamError::FrameTooLarge | StreamError::InvalidData(_) => Self::protocol(),
            StreamError::Cancelled => Self::partner_no_show(),
            StreamError::Channel(c) => Self::of_channel(c),
        }
    }

    pub fn of_call(err: &CallError) -> ErrorInfo {
        match err {
            CallError::BadVideoSize
            | CallError::BadAudioLength
            | CallError::TooManyKeepalives
            | CallError::OversizedAnswer => Self::protocol(),
            CallError::Cancelled => Self::partner_no_show(),
            CallError::Channel(c) => Self::of_channel(c),
        }
    }

    pub fn of_reqwest(err: &reqwest::Error) -> ErrorInfo {
        if let Some(status) = err.status() {
            Self::of_http_status(Some(status.as_u16()))
        } else {
            Self::of_http_status(None)
        }
    }

    pub fn of_http_status(status: Option<u16>) -> ErrorInfo {
        match status {
            Some(code) => ErrorInfo {
                code: Self::INBOX_FAILED,
                reason: format!("the server answered {code}"),
            },
            None => ErrorInfo {
                code: Self::INBOX_FAILED,
                reason: "couldn't reach the server".to_string(),
            },
        }
    }

    pub fn of_io(err: &io::Error) -> ErrorInfo {
        // Inspect wrapped inner error if present (mirrors IOException wrapping SocketException).
        if let Some(inner) = err.get_ref() {
            if let Some(relay) = inner.downcast_ref::<RelayError>() {
                return Self::of_relay(relay);
            }
            if let Some(req) = inner.downcast_ref::<reqwest::Error>() {
                return Self::of_reqwest(req);
            }
        }

        let msg = err.to_string();
        if msg.starts_with("Couldn't reach") || msg.contains("refused the note") {
            let reason = match extract_http_status(&msg) {
                Some(code) => format!("the inbox answered {code}"),
                None => "couldn't reach their inbox".to_string(),
            };
            return ErrorInfo {
                code: Self::INBOX_FAILED,
                reason,
            };
        }

        if is_disk_full(err) {
            return ErrorInfo {
                code: Self::LOCAL_FILE,
                reason: "the disk is full".to_string(),
            };
        }

        match err.kind() {
            io::ErrorKind::PermissionDenied => ErrorInfo {
                code: Self::LOCAL_FILE,
                reason: "no permission to write the file".to_string(),
            },
            io::ErrorKind::InvalidData => Self::protocol(),
            io::ErrorKind::UnexpectedEof => ErrorInfo {
                code: Self::DROPPED,
                reason: "the connection was closed".to_string(),
            },
            io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => ErrorInfo {
                code: Self::DROPPED,
                reason: "the connection was reset".to_string(),
            },
            io::ErrorKind::ConnectionRefused
            | io::ErrorKind::HostUnreachable
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::AddrNotAvailable
            | io::ErrorKind::TimedOut => ErrorInfo {
                code: Self::RELAY_UNREACHABLE,
                reason: format!("couldn't reach the relay ({:?})", err.kind()),
            },
            _ => ErrorInfo {
                code: Self::DROPPED,
                reason: "the connection dropped".to_string(),
            },
        }
    }

    pub fn partner_no_show() -> ErrorInfo {
        ErrorInfo {
            code: Self::PARTNER_NO_SHOW,
            reason: "the other side didn't come to the relay in time".to_string(),
        }
    }

    pub fn crypto() -> ErrorInfo {
        ErrorInfo {
            code: Self::CRYPTO,
            reason: "the encrypted data didn't check out".to_string(),
        }
    }

    pub fn protocol() -> ErrorInfo {
        ErrorInfo {
            code: Self::PROTOCOL,
            reason: "unexpected data from the other side".to_string(),
        }
    }

    pub fn screen_capture(detail: Option<&str>) -> ErrorInfo {
        ErrorInfo {
            code: Self::SCREEN_CAPTURE,
            reason: detail
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("the screen couldn't be read")
                .to_string(),
        }
    }

    /// Formats `"Error HM-R02 · the other side didn't come to the relay in time"` for a notch line.
    pub fn describe(err: &(dyn Error + 'static)) -> String {
        let info = Self::of(err);
        Self::format(&info)
    }

    pub fn format(info: &ErrorInfo) -> String {
        format!("Error {} · {}", info.code, info.reason)
    }
}

fn extract_http_status(msg: &str) -> Option<&str> {
    let bytes = msg.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'('
            && i + 4 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4] == b')'
        {
            return std::str::from_utf8(&bytes[i + 1..i + 4]).ok();
        }
    }
    None
}

fn is_disk_full(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    if let Some(code) = err.raw_os_error() {
        #[cfg(unix)]
        if code == 28 || code == 122 {
            // ENOSPC (28) / EDQUOT (122)
            return true;
        }
        #[cfg(windows)]
        if code == 112 || code == 39 || code == -2147024784 || code == -2147024857 {
            // ERROR_DISK_FULL / ERROR_HANDLE_DISK_FULL and HRESULT 0x80070070 / 0x80070027
            return true;
        }
        #[cfg(not(any(unix, windows)))]
        let _ = code;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_failure_has_its_own_code() {
        assert_eq!(ErrorCodes::partner_no_show().code, ErrorCodes::PARTNER_NO_SHOW);
        assert_eq!(
            ErrorCodes::of(&SharingError::Cancelled).code,
            ErrorCodes::PARTNER_NO_SHOW
        );
        assert_eq!(
            ErrorCodes::of(&SharingError::Timeout).code,
            ErrorCodes::PARTNER_NO_SHOW
        );
        assert_eq!(
            ErrorCodes::of(&SharingError::Call(CallError::Cancelled)).code,
            ErrorCodes::PARTNER_NO_SHOW
        );
        assert_eq!(
            ErrorCodes::of(&CallError::BadVideoSize).code,
            ErrorCodes::PROTOCOL
        );
        assert_eq!(
            ErrorCodes::of(&RelayError::Unreachable).code,
            ErrorCodes::RELAY_UNREACHABLE
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::ConnectionReset)).code,
            ErrorCodes::DROPPED
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::UnexpectedEof)).code,
            ErrorCodes::DROPPED
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::other("broken pipe")).code,
            ErrorCodes::DROPPED
        );
        assert_eq!(
            ErrorCodes::of(&ChannelError::AuthenticationFailed).code,
            ErrorCodes::CRYPTO
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::InvalidData)).code,
            ErrorCodes::PROTOCOL
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::PermissionDenied)).code,
            ErrorCodes::LOCAL_FILE
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::StorageFull)).code,
            ErrorCodes::LOCAL_FILE
        );
        assert_eq!(
            ErrorCodes::of(&io::Error::from(io::ErrorKind::TimedOut)).code,
            ErrorCodes::RELAY_UNREACHABLE
        );

        #[derive(Debug)]
        struct CustomErr;
        impl std::fmt::Display for CustomErr {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("InvalidOperationException")
            }
        }
        impl Error for CustomErr {}
        assert_eq!(ErrorCodes::of(&CustomErr).code, ErrorCodes::UNKNOWN);
    }

    #[test]
    fn inbox_refusal_names_its_http_status() {
        let io_429 = io::Error::other("relay.holmnotch.ch refused the note (429)");
        let info = ErrorCodes::of(&io_429);
        assert_eq!(info.code, ErrorCodes::INBOX_FAILED);
        assert!(info.reason.contains("429"));

        let io_503 = io::Error::other("x refused the note (503)");
        let desc = ErrorCodes::describe(&io_503);
        assert!(desc.starts_with("Error HM-I01 · "), "got {desc}");

        let http = ErrorCodes::of_http_status(Some(429));
        assert_eq!(http.code, ErrorCodes::INBOX_FAILED);
        assert!(http.reason.contains("429"));
    }
}
