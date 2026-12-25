//! Renderer-owned resource bundles: cached ring meshes and post-process target groups.
//!
//! Low-level GL resource wrappers, uniform caching, state tracking, and shared draw helpers
//! live in `render::gl`. This module contains only renderer-level caches/target groupings.

use std::collections::HashMap;

use web_sys::WebGl2RenderingContext as Gl;

use super::gl::{ColorFbo, Mesh, Renderbuffer};
use super::meshes::build_ring_mesh;

const RING_CACHE_QUANTIZATION: f32 = 1_000.0;
const MAX_RING_CACHE_ENTRIES: usize = 32;

/// Quantize ring bounds so slightly different floating-point values share one GPU mesh.
#[inline]
fn ring_cache_key(inner: f32, outer: f32) -> (i32, i32) {
    (
        (inner * RING_CACHE_QUANTIZATION).round() as i32,
        (outer * RING_CACHE_QUANTIZATION).round() as i32,
    )
}

pub(super) struct RingMeshCache {
    entries: HashMap<(i32, i32), Mesh>,
}

impl RingMeshCache {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub(super) fn ensure(&mut self, gl: &Gl, inner: f32, outer: f32) -> Result<(), String> {
        let key = ring_cache_key(inner, outer);
        if self.entries.contains_key(&key) {
            return Ok(());
        }
        let mesh = build_ring_mesh(gl, inner, outer, 128)?;
        let evict_key = if self.entries.len() >= MAX_RING_CACHE_ENTRIES {
            self.entries.keys().next().copied()
        } else {
            None
        };
        if let Some(evict_key) = evict_key
            && let Some(mut evicted) = self.entries.remove(&evict_key)
        {
            evicted.destroy();
        }
        self.entries.insert(key, mesh);
        Ok(())
    }

    pub(super) fn get(&self, inner: f32, outer: f32) -> Option<&Mesh> {
        self.entries.get(&ring_cache_key(inner, outer))
    }

    pub(super) fn destroy(&mut self) {
        for (_, mut mesh) in self.entries.drain() {
            mesh.destroy();
        }
    }
}

impl Drop for RingMeshCache {
    fn drop(&mut self) {
        self.destroy();
    }
}

pub(super) struct PostProcessTargets {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) scene_fbo: ColorFbo,
    pub(super) _scene_depth: Renderbuffer,
    pub(super) bloom_fbo_a: ColorFbo,
    pub(super) bloom_fbo_b: ColorFbo,
    pub(super) bloom_w: i32,
    pub(super) bloom_h: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_cache_key_quantizes_bounds_stably() {
        assert_eq!(ring_cache_key(1.25, 2.5), (1250, 2500));
        assert_eq!(ring_cache_key(1.2504, 2.4996), ring_cache_key(1.25, 2.5));
        assert_ne!(ring_cache_key(1.25, 2.5), ring_cache_key(1.26, 2.5));
        assert_ne!(ring_cache_key(1.25, 2.5), ring_cache_key(1.25, 2.51));
    }
}
