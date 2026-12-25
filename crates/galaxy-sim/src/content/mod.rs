//! Declarative game content authored on top of the neutral simulation model.
//!
//! `catalog` owns the declarative hero star-system/planet data (`catalog.toml`), its
//! validation/default resolution, and default universe composition; `scenes` owns cinematic
//! scene metadata. Content depends on `sim` types, never on WebGL or camera controller state.

pub mod catalog;
pub mod scenes;

pub use scenes::{CinematicScene, all_scene_summaries, hud_metadata};
