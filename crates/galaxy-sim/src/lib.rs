pub use crate::sim::bridge;

mod camera;
mod content;
mod render;
mod sim;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

use crate::camera::CameraController;
use crate::content::{CinematicScene, all_scene_summaries, hud_metadata};
use crate::render::Renderer;
use crate::sim::bridge::{
    ZoomPreset, clamp_bloom_strength, clamp_time_scale, zoom_preset_summaries,
};
use crate::sim::quality::QualityTier;
use crate::sim::time::sanitize_frame_dt;
use crate::sim::universe::GalaxyUniverse;

#[cfg(test)]
mod docs_hygiene;

#[cfg(test)]
pub(crate) fn test_universe() -> &'static GalaxyUniverse {
    static UNIVERSE: std::sync::OnceLock<GalaxyUniverse> = std::sync::OnceLock::new();
    UNIVERSE.get_or_init(|| GalaxyUniverse::generate(2026_1224))
}

/// Primary WebAssembly handle exposed to TypeScript 7.
#[wasm_bindgen]
pub struct GalaxyEngine {
    universe: GalaxyUniverse,
    renderer: Renderer,
    camera: CameraController,
    width: i32,
    height: i32,
}

#[wasm_bindgen]
impl GalaxyEngine {
    /// Initialize the Rust galaxy simulation & WebGL2 renderer bound to an HTML `<canvas>`.
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<GalaxyEngine, JsValue> {
        console_error_panic_hook::set_once();

        let opts = js_sys::Object::new();
        js_sys::Reflect::set(&opts, &"antialias".into(), &false.into())?;
        js_sys::Reflect::set(&opts, &"powerPreference".into(), &"high-performance".into())?;

        let ctx = canvas
            .get_context_with_context_options("webgl2", &opts)?
            .ok_or_else(|| JsValue::from_str("WebGL2 is required for Aether Galaxy Simulation"))?
            .dyn_into::<WebGl2RenderingContext>()?;

        let universe = GalaxyUniverse::try_generate(2026_1224)
            .map_err(|e| JsValue::from_str(&format!("Invalid universe catalog: {e}")))?;
        let renderer = Renderer::new(ctx, &universe).map_err(|e| JsValue::from_str(&e))?;
        let camera = CameraController::new();

        let width = (canvas.width() as i32).max(2);
        let height = (canvas.height() as i32).max(2);

        Ok(GalaxyEngine {
            universe,
            renderer,
            camera,
            width,
            height,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = (width as i32).max(2);
        self.height = (height as i32).max(2);
    }

    /// Advance world/camera clocks, camera/cinematic splines, quadtree LOD, and render one frame.
    ///
    /// `wall_dt_seconds` is the clamped wall-clock frame delta from the TypeScript boundary
    /// (`[0, 0.08]` s, no minimum). The engine applies the same defensive cap, then derives the
    /// monotonic world simulation delta (`0` when paused, otherwise `wall_dt * time_scale`) and
    /// steps the world/camera deterministically in bounded substeps.
    pub fn tick(&mut self, wall_dt_seconds: f64) -> Result<(), JsValue> {
        let wall_dt = sanitize_frame_dt(wall_dt_seconds);
        if wall_dt > 0.0 {
            self.renderer.record_frame_time_ms(wall_dt * 1000.0);
        }
        self.camera.step(wall_dt_seconds, &self.universe);
        let frame = self.camera.build_render_frame(self.width, self.height);
        self.renderer
            .render(&self.universe, &frame)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Return the catalog of curated star systems and planets for the Navigator UI.
    pub fn get_systems_catalog(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&self.universe.summaries())
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Return the list of curated cinematic flyover scenes.
    pub fn get_cinematic_scenes(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&all_scene_summaries())
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Return user-facing metadata for the canonical zoom/scale presets.
    pub fn get_zoom_presets(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&zoom_preset_summaries())
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Return single-source HUD control metadata (slider limits, shortcuts, help, initial state).
    pub fn get_hud_metadata(&self) -> Result<JsValue, JsValue> {
        serde_wasm_bindgen::to_value(&hud_metadata()).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Return live telemetry for the HUD (altitude, scale regime, active LOD patches, target info,
    /// and live quality/render-scale/adaptive state).
    pub fn get_telemetry(&self) -> Result<JsValue, JsValue> {
        let quality = self.renderer.quality_status();
        let t = self.camera.telemetry_with_render(
            &self.universe,
            self.renderer.active_patches,
            self.renderer.max_lod_depth,
            &quality,
        );
        serde_wasm_bindgen::to_value(&t).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    pub fn start_cinematic(&mut self, scene_id: u32) -> Result<(), JsValue> {
        let scene = validate_scene_id(scene_id).map_err(|e| JsValue::from_str(&e))?;
        self.camera.start_cinematic(scene, &self.universe);
        Ok(())
    }

    pub fn exit_cinematic(&mut self) {
        self.camera.take_manual_control();
    }

    /// Smoothly warp to a star system + planet at a specified altitude in planet radii.
    /// Altitudes are clamped to the shared scale model range (`0.0035`..`50_000` radii);
    /// use [`Self::warp_to_body_preset`] for the canonical surface/orbit/system/galaxy targets.
    pub fn warp_to_body(
        &mut self,
        system_index: usize,
        planet_index: usize,
        dest_alt_radii: f64,
    ) -> Result<(), JsValue> {
        validate_warp_altitude(dest_alt_radii).map_err(|e| JsValue::from_str(&e))?;
        validate_body_indices(&self.universe, system_index, planet_index)
            .map_err(|e| JsValue::from_str(&e))?;
        self.camera
            .warp_to(system_index, planet_index, dest_alt_radii, &self.universe);
        Ok(())
    }

    /// Smoothly warp to a star system + planet at a canonical scale preset:
    /// 0 = Surface Flyover (gas giants skim at 0.85), 1 = Planetary Orbit (2.1),
    /// 2 = Star System (95), 3 = Spiral Galaxy (29,000).
    pub fn warp_to_body_preset(
        &mut self,
        system_index: usize,
        planet_index: usize,
        level: u32,
    ) -> Result<(), JsValue> {
        validate_body_indices(&self.universe, system_index, planet_index)
            .map_err(|e| JsValue::from_str(&e))?;
        validate_zoom_level(level).map_err(|e| JsValue::from_str(&e))?;
        self.camera
            .warp_to_preset(system_index, planet_index, level, &self.universe);
        Ok(())
    }

    /// Zoom smoothly to a scale preset on the focused body:
    /// 0 = Surface Flyover, 1 = Planetary Orbit, 2 = Star System, 3 = Spiral Galaxy.
    pub fn zoom_preset(&mut self, level: u32) -> Result<(), JsValue> {
        validate_zoom_level(level).map_err(|e| JsValue::from_str(&e))?;
        self.camera.zoom_to_preset(level, &self.universe);
        Ok(())
    }

    pub fn pointer_drag(&mut self, dx: f64, dy: f64, right_button: bool) {
        self.camera.on_pointer_drag(dx, dy, right_button);
    }

    pub fn wheel_zoom(&mut self, delta_y: f64) {
        self.camera.on_wheel(delta_y);
    }

    pub fn set_key_bit(&mut self, bit: u32, down: bool) {
        self.camera.set_key(bit, down);
    }

    /// Set the world/simulation clock scale (`[0, 200]`); does not affect camera/ornament clocks.
    pub fn set_time_scale(&mut self, scale: f64) {
        self.camera.time_scale = clamp_time_scale(scale);
    }

    /// Pause/resume the world simulation clock only (orbits, rotation, world shaders).
    /// Camera/director motion and decorative starfield twinkle continue on their own clocks.
    pub fn set_paused(&mut self, paused: bool) {
        self.camera.set_paused(paused);
    }

    pub fn set_show_orbits(&mut self, show: bool) {
        self.camera.show_orbits = show;
    }

    pub fn set_bloom_strength(&mut self, strength: f32) {
        self.camera.bloom_strength = clamp_bloom_strength(strength);
    }

    /// Enable or disable reduced camera motion. When enabled, the camera leaves continuous
    /// cinematic/warp motion for a calm manual pose and future scene launches stay static.
    pub fn set_reduce_motion(&mut self, reduce: bool) {
        self.camera.set_reduce_motion(reduce);
    }

    /// Select a render quality tier by level (`0` Performance, `1` Balanced, `2` High, `3` Ultra).
    /// Rejects out-of-range levels; resets adaptive scaling and rebuilds tier-dependent GPU caches.
    pub fn set_quality_tier(&mut self, level: u32) -> Result<(), JsValue> {
        let tier = validate_quality_level(level).map_err(|e| JsValue::from_str(&e))?;
        self.renderer.set_quality_tier(tier);
        Ok(())
    }
}

fn validate_body_indices(
    universe: &GalaxyUniverse,
    system_index: usize,
    planet_index: usize,
) -> Result<(), String> {
    let Some(system) = universe.systems.get(system_index) else {
        return Err(format!(
            "Invalid system index {system_index} (catalog has {} systems)",
            universe.systems.len()
        ));
    };
    if planet_index >= system.planets.len() {
        return Err(format!(
            "Invalid planet index {planet_index} for system {system_index} ({} planets)",
            system.planets.len()
        ));
    }
    Ok(())
}

fn validate_warp_altitude(dest_alt_radii: f64) -> Result<(), String> {
    if dest_alt_radii.is_finite() {
        Ok(())
    } else {
        Err("Warp destination altitude must be a finite number".to_string())
    }
}

fn validate_scene_id(scene_id: u32) -> Result<CinematicScene, String> {
    CinematicScene::from_id(scene_id)
        .ok_or_else(|| format!("Invalid cinematic scene id {scene_id}"))
}

fn validate_zoom_level(level: u32) -> Result<ZoomPreset, String> {
    ZoomPreset::from_level(level)
        .ok_or_else(|| format!("Invalid zoom preset level {level} (expected 0..=3)"))
}

fn validate_quality_level(level: u32) -> Result<QualityTier, String> {
    QualityTier::from_level(level)
        .ok_or_else(|| format!("Invalid quality tier level {level} (expected 0..=3)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_commands_validate_scene_ids_and_zoom_levels() {
        assert_eq!(validate_scene_id(0), Ok(CinematicScene::GrandOdyssey));
        assert_eq!(validate_scene_id(6), Ok(CinematicScene::GalaxyPanorama));
        assert!(validate_scene_id(7).is_err());
        assert_eq!(validate_zoom_level(0), Ok(ZoomPreset::Surface));
        assert_eq!(validate_zoom_level(3), Ok(ZoomPreset::Galaxy));
        assert!(validate_zoom_level(4).is_err());
    }

    #[test]
    fn bridge_commands_validate_quality_tier_levels() {
        assert_eq!(validate_quality_level(0), Ok(QualityTier::Performance));
        assert_eq!(validate_quality_level(1), Ok(QualityTier::Balanced));
        assert_eq!(validate_quality_level(2), Ok(QualityTier::High));
        assert_eq!(validate_quality_level(3), Ok(QualityTier::Ultra));
        assert!(validate_quality_level(4).is_err());
        assert!(validate_quality_level(u32::MAX).is_err());
    }

    #[test]
    fn bridge_commands_validate_body_indices_and_warp_altitude() {
        let universe = test_universe();
        assert!(validate_body_indices(universe, 0, 1).is_ok());
        assert!(validate_body_indices(universe, 1, 0).is_ok());
        assert!(validate_body_indices(universe, 0, 99).is_err());
        assert!(validate_body_indices(universe, 99, 0).is_err());
        assert!(validate_warp_altitude(0.72).is_ok());
        assert!(validate_warp_altitude(f64::NAN).is_err());
        assert!(validate_warp_altitude(f64::INFINITY).is_err());
    }
}
