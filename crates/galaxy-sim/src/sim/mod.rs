//! Neutral simulation layer: orbital/universe model, terrain field, scale/time/transforms,
//! the generated Rust/TypeScript bridge DTOs, and the plain render-frame contract consumed by
//! the WebGL renderer.
//!
//! Dependency direction inside the crate:
//! `content -> sim` (declarative catalog/scenes use sim types);
//! `camera -> sim + content` (camera produces `sim::frame::RenderFrame` and owns no GL state);
//! `render -> sim` (renderer consumes the frame and owns all WebGL/`web_sys` resources);
//! `lib.rs` is the thin wasm-bindgen facade that wires these modules together and re-exports
//! `sim::bridge` for the generated TypeScript contract test.
//!
//! No module under `sim` imports `web_sys`, `render`, `camera`, or `content`.

pub mod bridge;
pub mod frame;
pub mod lod;
pub mod math;
pub mod quality;
pub mod scale;
pub mod terrain;
pub mod time;
pub mod transform;
pub mod universe;
