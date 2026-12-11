#![forbid(unsafe_code)]

//! Hardened GIF URL validation, safe block-by-block inspection, capped LZW
//! decoding, SSRF-safe bounded disk/memory cache, 25 fps playback state, and
//! GIPHY search.

pub mod cache;
pub mod decoder;
pub mod inspector;
pub mod player;
pub mod search;
pub mod url;

pub use cache::GifCache;
pub use decoder::{DecodeOptions, GifAnimation, GifDecoder, GifFrame, PixelFormat};
pub use inspector::{GifInspector, InspectResult};
pub use player::GifPlaybackState;
pub use search::{GifResult, GifSearch, GifSearchError};
pub use url::ChatGif;
