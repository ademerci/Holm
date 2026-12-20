//! Procedural controls (`BatteryGlyph`, `MiniSlider`, `NotchButton`,
//! `PrismGlass`, `AeroScenery`, `DesignDetail`, `DotMatrix`/`DotTextBlock`,
//! `VerityFace`/`VerityLane`/`TreatView`, `UsageRing`/`AiMarks`, `ToggleSwitch`,
//! `UpdateBadge`, `SkyLayer`, `Snowfall`/`WinterScene`, `VerityWinter`,
//! `WinterArt`/`WinterVillage`/`SantaHat`/`WinterCandle`).

pub mod aero_scenery;
pub mod battery_glyph;
pub mod design_detail;
pub mod dot_matrix;
pub mod mini_slider;
pub mod notch_button;
pub mod prism_glass;
pub mod sky_layer;
pub mod snowfall;
pub mod toggle_switch;
pub mod update_badge;
pub mod usage_ring;
pub mod verity;
pub mod verity_winter;
pub mod winter_art;

pub use aero_scenery::AeroScenery;
pub use battery_glyph::BatteryGlyph;
pub use design_detail::DesignDetail;
pub use dot_matrix::{DotGlyph, DotMatrix, DotTextBlock};
pub use mini_slider::MiniSlider;
pub use notch_button::{NotchButton, NotchButtonContent, NotchButtonKind};
pub use prism_glass::PrismGlass;
pub use sky_layer::SkyLayer;
pub use snowfall::{Snowfall, WinterScene};
pub use toggle_switch::ToggleSwitch;
pub use update_badge::UpdateBadge;
pub use usage_ring::{
    AMPLE_COLOR, ANTIGRAVITY_SVG, AiLauncherTextures, AiMarks, CLAUDE_COLOR, CRITICAL_COLOR,
    OPENAI_KNOT_SVG, TRACK_COLOR, UsageRing, WATCH_COLOR, svg_path_to_vector_path, usage_arc_path,
};
pub use verity::{TreatView, VerityCue, VerityFace, VerityLane};
pub use verity_winter::VerityWinter;
pub use winter_art::{SNOWFLAKE_SVG, SantaHat, WinterArt, WinterCandle, WinterVillage};
