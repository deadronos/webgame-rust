use super::*;
use crate::camera::clearance::{compute_min_clearance, spherical_dir};
use crate::camera::telemetry::{
    LIGHT_SPEED_KM_S, VELOCITY_SMOOTHING_RATE, au_per_second_to_km_s, format_speed_display,
    smooth_speed, speed_km_s_to_c,
};
use crate::sim::bridge::FlightMode;
use crate::sim::scale::{self, ScaleRegime, ScaleSample};
use crate::sim::terrain::surface_radius_norm;
use crate::sim::time::{
    MAX_FRAME_DT_SECONDS, SIM_TIME_WRAP_SECONDS, VISUAL_TIME_WRAP_SECONDS, sanitize_frame_dt,
    wrap_sim_time,
};
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::PlanetArchetype;
use crate::test_universe;

fn assert_unit(v: DVec3, label: &str) {
    assert!(v.is_finite(), "{label} is not finite: {v:?}");
    assert!(
        (v.length() - 1.0).abs() < 1e-9,
        "{label} should be unit length, got {}",
        v.length()
    );
}

fn assert_camera_basis(c: &CameraController) {
    assert_unit(c.cam_forward, "cam_forward");
    assert_unit(c.cam_up, "cam_up");
    assert_unit(c.cam_right, "cam_right");
    assert!(c.cam_forward.dot(c.cam_up).abs() < 1e-9);
    assert!(c.cam_forward.dot(c.cam_right).abs() < 1e-9);
    assert!(c.cam_up.dot(c.cam_right).abs() < 1e-9);
    assert!(
        (c.cam_forward.cross(c.cam_up) - c.cam_right).length() < 1e-9,
        "camera basis should be right-handed"
    );
}

fn manual_camera(system_index: usize, planet_index: usize, alt_radii: f64) -> CameraController {
    let mut c = CameraController::new();
    c.take_manual_control();
    c.mode = CameraMode::Manual;
    c.warp = None;
    c.system_index = system_index;
    c.planet_index = planet_index;
    c.sim_time = 0.0;
    c.real_time = 0.0;
    c.visual_time = 0.0;
    c.manual_blend = None;
    set_altitude(&mut c, alt_radii);
    c
}

fn set_altitude(c: &mut CameraController, alt_radii: f64) {
    let dir = spherical_dir(0.35, 0.2);
    c.alt_radii = alt_radii;
    c.target_alt_radii = alt_radii;
    c.apply_spherical_pose(dir, 1.0 + alt_radii, 0.0, 0.0);
}

fn scale_sample(c: &CameraController, universe: &GalaxyUniverse) -> ScaleSample {
    let sys = &universe.systems[c.system_index];
    let planet = &sys.planets[c.planet_index];
    let p_pos = sys.body_position_au(c.planet_index, c.sim_time);
    ScaleSample::derive(planet.radius_km, p_pos, sys.galaxy_pos_ly, c.cam_rel_planet)
}

#[test]
fn new_camera_starts_in_grand_odyssey_cinematic() {
    let c = CameraController::new();
    assert_eq!(c.mode, CameraMode::Cinematic);
    assert_eq!(c.cinematic_scene, CinematicScene::GrandOdyssey);
    assert_eq!(c.system_index, 0);
    assert_eq!(c.planet_index, 1);
    assert!((c.alt_radii - scale::GRAND_ODYSSEY_GALAXY_HIGH_ALT_RADII).abs() < 1e-9);
    assert!(c.target_alt_radii > 30_000.0);
    assert_eq!(c.cinematic_caption, CinematicScene::GrandOdyssey.label());
    assert!(c.warp.is_none());
    assert_eq!(c.show_orbits, DEFAULT_SHOW_ORBITS);
    assert_eq!(c.paused, DEFAULT_PAUSED);
    assert_eq!(c.time_scale, DEFAULT_TIME_SCALE);
    assert_eq!(c.bloom_strength, DEFAULT_BLOOM_STRENGTH as f32);
    assert!(!c.reduce_motion);
    assert_eq!(c.key_mask, 0);
    assert!(c.warp.is_none());
}

#[test]
fn reduce_motion_stops_cinematic_and_keeps_scene_launch_calm() {
    let universe = test_universe();
    let mut c = CameraController::new();
    assert!(!c.reduce_motion);

    c.set_reduce_motion(true);
    assert!(c.reduce_motion);
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.warp.is_none());

    // No-input reduced-motion manual flight holds a static pose (the first step settles the
    // manual look-at orientation, then the pose stays fixed).
    c.step(0.05, universe);
    c.step(0.05, universe);
    let pose = c.cam_rel_planet;
    let forward = c.cam_forward;
    for _ in 0..12 {
        c.step(0.05, universe);
    }
    assert!((c.cam_rel_planet - pose).length() < 1e-9);
    assert!((c.cam_forward - forward).length() < 1e-9);
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.telemetry(universe, 0, 0).reduce_motion);

    // Starting a scene under reduced motion skips the flyover/entry transfer, lands on the
    // scene's opening composition, and settles through the deterministic manual handoff blend.
    assert!(
        c.alt_radii > 1.0,
        "precondition: calm startup is high altitude"
    );
    c.start_cinematic(CinematicScene::AureliaCanyon, universe);
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.manual_blend.is_some());
    assert_eq!(c.system_index, 0);
    assert_eq!(c.planet_index, 1);
    assert!(
        c.alt_radii < 1.0,
        "reduced-motion scene launch should jump to its surface opening composition, got alt {}",
        c.alt_radii
    );
    for _ in 0..55 {
        c.step(0.05, universe);
    }
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.manual_blend.is_none(), "handoff blend should finish");
    let scene_pose = c.cam_rel_planet;
    let scene_forward = c.cam_forward;
    for _ in 0..12 {
        c.step(0.05, universe);
    }
    let drift = (c.cam_rel_planet - scene_pose).length();
    assert!(
        drift < 1e-4,
        "reduced-motion scene pose should stay calm (only tiny terrain-clearance tracking), got {drift}"
    );
    assert!((c.cam_forward - scene_forward).length() < 1e-9);

    // Manual input still works while reduced motion is enabled.
    let altitude_before = c.alt_radii;
    c.set_key(1, true);
    c.step(0.05, universe);
    c.set_key(1, false);
    assert!(c.alt_radii < altitude_before);

    // Disabling the preference restores normal continuous cinematic playback.
    c.set_reduce_motion(false);
    assert!(!c.telemetry(universe, 0, 0).reduce_motion);
    c.start_cinematic(CinematicScene::GrandOdyssey, universe);
    c.step(0.05, universe);
    assert_eq!(c.mode, CameraMode::Cinematic);
    c.step(0.05, universe);
    assert_eq!(c.mode, CameraMode::Cinematic);
    assert!(c.cinematic_time > 0.0);
}

#[test]
fn reduce_motion_takeover_is_pose_exact_then_blends_calm() {
    let universe = test_universe();
    let mut c = CameraController::new();
    c.step(0.05, universe);
    c.step(0.05, universe);
    assert_eq!(c.mode, CameraMode::Cinematic);
    assert!(c.cinematic_time > 0.0);

    let captured = c.capture_pose();
    c.set_reduce_motion(true);
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.warp.is_none());
    // Takeover captures the exact rendered pose for the handoff blend (no one-frame jump).
    assert!((c.cam_rel_planet - captured.cam_rel_planet).length() < 1e-12);
    assert!((c.cam_forward - captured.cam_forward).length() < 1e-12);
    assert!((c.cam_up - captured.cam_up).length() < 1e-12);
    assert!(c.manual_blend.is_some());

    for _ in 0..25 {
        c.step(0.05, universe);
    }
    assert!(
        c.manual_blend.is_none(),
        "handoff blend should complete in ~1 s"
    );
    let calm_pose = c.cam_rel_planet;
    let calm_forward = c.cam_forward;
    for _ in 0..12 {
        c.step(0.05, universe);
    }
    assert!((c.cam_rel_planet - calm_pose).length() < 1e-9);
    assert!((c.cam_forward - calm_forward).length() < 1e-9);
    assert_eq!(c.mode, CameraMode::Manual);
}

#[test]
fn start_cinematic_selects_scene_targets() {
    let universe = test_universe();
    let expected = [
        (CinematicScene::GrandOdyssey, 0usize, 1usize),
        (CinematicScene::AureliaCanyon, 0, 1),
        (CinematicScene::BorealisRings, 0, 3),
        (CinematicScene::PyrosMagma, 0, 0),
        (CinematicScene::TitanisMoonrise, 0, 5),
        (CinematicScene::VesperaBiolum, 1, 0),
        (CinematicScene::GalaxyPanorama, 0, 1),
    ];
    for (scene, system, planet) in expected {
        let mut c = CameraController::new();
        c.start_cinematic(scene, universe);
        assert_eq!(c.mode, CameraMode::Cinematic);
        assert_eq!(c.cinematic_scene, scene);
        assert_eq!(c.cinematic_caption, scene.label());
        assert!(c.cinematic_time.abs() < 1e-12);
        assert!(c.warp.is_none());
        assert!(c.visual_time.abs() < 1e-12);
        // Entry blends from the current pose and settles on the scene's target body.
        c.sample_cinematic_at(8.0, universe);
        assert_eq!(c.system_index, system, "scene {scene:?}");
        assert_eq!(c.planet_index, planet, "scene {scene:?}");
        assert!(!c.cinematic_caption.is_empty());
    }
}

#[test]
fn take_manual_control_syncs_orbit_state_without_nan() {
    let mut c = CameraController::new();
    c.cam_rel_planet = DVec3::new(3.0, 4.0, 0.0);
    c.cam_forward = DVec3::NEG_Z;
    c.take_manual_control();
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.warp.is_none());
    assert!((c.alt_radii - 4.0).abs() < 1e-9);
    assert!((c.target_alt_radii - c.alt_radii).abs() < 1e-12);
    assert!((c.pitch - 0.8_f64.asin()).abs() < 1e-9);
    assert!(c.yaw.abs() < 1e-9);
    assert!((c.horizon_pitch - c.target_horizon_pitch).abs() < 1e-12);
    assert!(c.horizon_pitch.is_finite());
    assert!(c.horizon_pitch >= 0.0 && c.horizon_pitch <= 1.38);
    assert!(c.roll.abs() < 1e-12);

    // Calling again from manual mode must not overwrite user state.
    c.target_yaw = 0.123;
    c.take_manual_control();
    assert!((c.target_yaw - 0.123).abs() < 1e-12);

    // Degenerate/tiny camera vectors clamp to the near-surface minimum.
    let mut near = CameraController::new();
    near.cam_rel_planet = DVec3::new(0.4, 0.0, 0.0);
    near.take_manual_control();
    assert!(near.alt_radii >= scale::MIN_ALT_RADII - 1e-12);
    assert!(near.pitch.is_finite() && near.yaw.is_finite());
}

#[test]
fn zoom_presets_warp_to_expected_altitudes() {
    let universe = test_universe();
    let terran_alts = [
        scale::SURFACE_PRESET_ALT_RADII,
        scale::ORBIT_PRESET_ALT_RADII,
        scale::SYSTEM_PRESET_ALT_RADII,
        scale::GALAXY_PRESET_ALT_RADII,
    ];
    let gas_giant_alts = [
        scale::GAS_GIANT_SURFACE_PRESET_ALT_RADII,
        scale::ORBIT_PRESET_ALT_RADII,
        scale::SYSTEM_PRESET_ALT_RADII,
        scale::GALAXY_PRESET_ALT_RADII,
    ];
    for level in 0..=3u32 {
        for (planet_index, expected_alt) in [
            (1usize, terran_alts[level as usize]),
            (4usize, gas_giant_alts[level as usize]),
        ] {
            let mut c = CameraController::new();
            c.take_manual_control();
            c.system_index = 0;
            c.planet_index = planet_index;
            c.alt_radii = 10.0;
            c.zoom_to_preset(level, universe);
            assert_eq!(c.mode, CameraMode::Warp);
            let warp = c.warp.as_ref().expect("zoom preset should start a warp");
            assert_eq!(warp.from_system, 0);
            assert_eq!(warp.from_planet, planet_index);
            assert_eq!(warp.to_system, 0);
            assert_eq!(warp.to_planet, planet_index);
            assert!((warp.to_alt - expected_alt).abs() < 1e-9);
            assert!((warp.duration - 2.4).abs() < 1e-9);
            assert!((warp.peak_alt - 10.0_f64.max(expected_alt)).abs() < 1e-9);
        }
    }

    // Unknown levels fall back to the galaxy preset.
    let mut c = CameraController::new();
    c.take_manual_control();
    c.system_index = 0;
    c.planet_index = 1;
    c.zoom_to_preset(42, universe);
    let warp = c.warp.as_ref().expect("preset should start warp");
    assert!((warp.to_alt - scale::GALAXY_PRESET_ALT_RADII).abs() < 1e-9);

    // Targeted body presets use the same scale model and clamp indices.
    let mut targeted = CameraController::new();
    targeted.take_manual_control();
    targeted.warp_to_preset(99, 99, 0, universe);
    let warp = targeted.warp.as_ref().expect("targeted preset should warp");
    assert_eq!(warp.to_system, universe.systems.len() - 1);
    assert_eq!(
        warp.to_planet,
        universe.systems[universe.systems.len() - 1].planets.len() - 1
    );
}

#[test]
fn pointer_and_wheel_input_maps_to_camera_targets() {
    let mut c = CameraController::new();
    c.take_manual_control();
    c.alt_radii = 10.0;
    c.target_horizon_pitch = 0.4;
    c.target_yaw = 0.2;
    c.target_pitch = 0.1;
    c.on_pointer_drag(100.0, 50.0, false);
    assert_eq!(c.mode, CameraMode::Manual);
    let scale = 10.0 / (10.0 + 0.35);
    assert!((c.target_yaw - (0.2 + 100.0 * 0.0052 * scale)).abs() < 1e-12);
    assert!((c.target_pitch - (0.1 + 50.0 * 0.0048 * scale)).abs() < 1e-12);
    assert!((c.target_horizon_pitch - 0.4).abs() < 1e-12);

    // Right drag tilts the horizon instead of changing pitch.
    let pitch_before = c.target_pitch;
    let yaw_before = c.target_yaw;
    c.on_pointer_drag(100.0, 100.0, true);
    assert!((c.target_pitch - pitch_before).abs() < 1e-12);
    assert!((c.target_yaw - (yaw_before + 0.3)).abs() < 1e-12);
    assert!((c.target_horizon_pitch - (0.4 - 0.45)).abs() < 1e-12);
    c.on_pointer_drag(0.0, 100_000.0, true);
    assert!((c.target_horizon_pitch + 0.15).abs() < 1e-12);

    // Pitch clamps at the poles.
    c.target_pitch = 0.0;
    c.alt_radii = 10_000.0;
    c.on_pointer_drag(0.0, 100_000.0, false);
    assert!(c.target_pitch <= 1.48 + 1e-12);
    c.on_pointer_drag(0.0, -200_000.0, false);
    assert!(c.target_pitch >= -1.48 - 1e-12);

    // Logarithmic wheel zoom.
    let mut z = CameraController::new();
    z.take_manual_control();
    z.target_alt_radii = 10.0;
    z.on_wheel(100.0);
    assert!((z.target_alt_radii - 10.0 * (100.0_f64 * 0.00145).exp()).abs() < 1e-9);
    let zoomed_in = z.target_alt_radii;
    z.on_wheel(-100.0);
    assert!((z.target_alt_radii - zoomed_in * (-100.0_f64 * 0.00145).exp()).abs() < 1e-9);
    for _ in 0..20 {
        z.on_wheel(100_000.0);
    }
    assert!((z.target_alt_radii - scale::MAX_ALT_RADII).abs() < 1e-9);
    for _ in 0..40 {
        z.on_wheel(-100_000.0);
    }
    assert!((z.target_alt_radii - scale::MIN_ALT_RADII).abs() < 1e-12);
}

#[test]
fn key_bits_update_mask_and_leave_cinematic() {
    let mut c = CameraController::new();
    c.set_key(1, true);
    assert_eq!(c.mode, CameraMode::Manual);
    assert_eq!(c.key_mask, 1);
    c.set_key(64, true);
    assert_eq!(c.key_mask, 1 | 64);
    c.set_key(1, false);
    assert_eq!(c.key_mask, 64);
    c.set_key(64, false);
    assert_eq!(c.key_mask, 0);
    // Releasing an unpressed key is harmless.
    c.set_key(8, false);
    assert_eq!(c.key_mask, 0);
}

#[test]
fn manual_key_controls_adjust_targets_and_boost() {
    let universe = test_universe();
    let mut c = manual_camera(0, 1, 10.0);
    let dt = 0.05_f64;

    c.set_key(1, true); // W
    c.step(dt, universe);
    let expected_w = 10.0 * (-1.35 * dt).exp();
    assert!((c.target_alt_radii - expected_w).abs() < 1e-9);
    c.set_key(1, false);

    let mut c = manual_camera(0, 1, 10.0);
    c.set_key(2, true); // S
    c.step(dt, universe);
    assert!((c.target_alt_radii - 10.0 * (1.35 * dt).exp()).abs() < 1e-9);

    let mut c = manual_camera(0, 1, 10.0);
    c.set_key(1 | 64, true); // W + Shift
    c.step(dt, universe);
    let boosted = 10.0 * (-1.35 * 2.8 * dt).exp();
    assert!(c.target_alt_radii < boosted * 1.001);
    assert!((c.target_alt_radii - boosted).abs() < 1e-9);

    let mut c = manual_camera(0, 1, 10.0);
    let yaw0 = c.target_yaw;
    c.set_key(8, true); // D
    c.step(dt, universe);
    assert!(c.target_yaw > yaw0);
    let angular_step = (10.0_f64 * 0.55).clamp(0.008, 1.35) * dt;
    assert!((c.target_yaw - (yaw0 + angular_step)).abs() < 1e-9);

    let mut c = manual_camera(0, 1, 10.0);
    let yaw0 = c.target_yaw;
    c.set_key(4, true); // A
    c.step(dt, universe);
    assert!((c.target_yaw - (yaw0 - angular_step)).abs() < 1e-9);

    let mut c = manual_camera(0, 1, 10.0);
    let pitch0 = c.target_pitch;
    c.set_key(32, true); // E
    c.step(dt, universe);
    assert!(c.target_pitch > pitch0);
    assert!((c.target_pitch - (pitch0 + angular_step * 0.7)).abs() < 1e-9);

    let mut c = manual_camera(0, 1, 10.0);
    let pitch0 = c.target_pitch;
    c.set_key(16, true); // Q
    c.step(dt, universe);
    assert!((c.target_pitch - (pitch0 - angular_step * 0.7)).abs() < 1e-9);
}

#[test]
fn manual_flight_respects_terrain_clearance_and_auto_horizon() {
    let universe = test_universe();
    let planet = &universe.systems[0].planets[1];
    let mut c = manual_camera(0, 1, 100.0);
    c.sim_time = 12.0;
    c.yaw = 0.7;
    c.target_yaw = 0.7;
    c.pitch = 0.15;
    c.target_pitch = 0.15;
    c.alt_radii = 0.0001;
    c.target_alt_radii = 0.0001;

    let mut previous_alt = c.alt_radii;
    for _ in 0..60 {
        c.step(0.05, universe);
        assert!(c.cam_rel_planet.is_finite());
        assert_camera_basis(&c);
        let radius = c.cam_rel_planet.length();
        let dir = c.cam_rel_planet / radius;
        let rot = planet_rotation_mat3_d(planet, c.sim_time);
        let ground = surface_radius_norm(planet, rot.transpose() * dir);
        let min_clearance = compute_min_clearance(planet, c.sim_time, dir);
        assert!(
            c.alt_radii >= min_clearance - 0.0014 - 1e-9,
            "manual flight clipped below clearance: alt {} vs min {}",
            c.alt_radii,
            min_clearance
        );
        assert!(
            radius >= ground + 0.002,
            "camera radius {radius} should stay above ground {ground}"
        );
        assert!(c.alt_radii >= previous_alt - 1e-9);
        previous_alt = c.alt_radii;
    }
    assert!(
        c.horizon_pitch > 0.5,
        "descending near the surface should auto-tilt toward the horizon, got {}",
        c.horizon_pitch
    );
}

#[test]
fn clearance_rules_match_archetypes() {
    let universe = test_universe();
    let gas = &universe.systems[0].planets[4];
    assert!((compute_min_clearance(gas, 0.0, DVec3::X) - 0.25).abs() < 1e-12);
    let terran = &universe.systems[0].planets[1];
    let clearance = compute_min_clearance(terran, 4.0, spherical_dir(0.3, 0.2));
    assert!(clearance.is_finite());
    assert!(clearance > 0.0038 - 0.65 * terran.max_terrain_relief - 1e-9);
    assert!(clearance < 0.0038 + 1.45 * terran.max_terrain_relief + 1e-9);
}

#[test]
fn warp_transitions_through_midpoint_and_finishes_in_manual() {
    let universe = test_universe();
    let mut c = CameraController::new();
    c.warp_to(99, 99, 1_000.0, universe);
    assert_eq!(c.mode, CameraMode::Warp);
    let warp = c.warp.as_ref().expect("warp state");
    assert_eq!(warp.to_system, universe.systems.len() - 1);
    assert_eq!(warp.to_planet, universe.systems[4].planets.len() - 1);
    assert!((warp.to_alt - 1_000.0).abs() < 1e-9);
    assert!((warp.duration - 6.8).abs() < 1e-9);
    assert!((warp.peak_alt - scale::SYSTEM_WARP_PEAK_ALT_RADII).abs() < 1e-9);

    let mut saw_switch_at_midpoint = false;
    for _ in 0..80 {
        c.step(0.05, universe);
        assert_camera_basis(&c);
        assert!(c.cam_rel_planet.is_finite());
        let switched = c.system_index == 4;
        if !switched {
            assert!(c.warp.as_ref().is_some_and(|w| !w.switched));
        } else {
            saw_switch_at_midpoint = true;
        }
    }
    assert!(saw_switch_at_midpoint);
    assert_eq!(c.mode, CameraMode::Warp);
    assert_eq!(c.system_index, 4);

    for _ in 0..80 {
        c.step(0.05, universe);
        assert_camera_basis(&c);
    }
    assert_eq!(c.mode, CameraMode::Manual);
    assert!(c.warp.is_none());
    assert_eq!(c.system_index, 4);
    assert_eq!(c.planet_index, universe.systems[4].planets.len() - 1);
    assert!((c.alt_radii - 1_000.0).abs() < 1e-3);
    assert!((c.target_alt_radii - c.alt_radii).abs() < 1e-9);

    // Clamp extreme destination altitudes.
    let mut low = CameraController::new();
    low.warp_to(0, 1, -100.0, universe);
    assert!((low.warp.as_ref().unwrap().to_alt - scale::MIN_ALT_RADII).abs() < 1e-12);
    let mut high = CameraController::new();
    high.warp_to(0, 1, 1_000_000.0, universe);
    assert!((high.warp.as_ref().unwrap().to_alt - scale::MAX_ALT_RADII).abs() < 1e-9);
}

#[test]
fn cinematic_scenes_render_valid_poses_and_respect_clearance() {
    let universe = test_universe();
    let scenes = [
        (CinematicScene::AureliaCanyon, 0usize, 1usize, true),
        (CinematicScene::BorealisRings, 0, 3, true),
        (CinematicScene::PyrosMagma, 0, 0, true),
        (CinematicScene::TitanisMoonrise, 0, 5, true),
        (CinematicScene::VesperaBiolum, 1, 0, true),
        (CinematicScene::GalaxyPanorama, 0, 1, false),
    ];
    for (scene, system_index, planet_index, low_altitude) in scenes {
        let mut c = CameraController::new();
        c.start_cinematic(scene, universe);
        for step in 0..100 {
            c.step(0.05, universe);
            assert!(c.cam_rel_planet.is_finite());
            assert_camera_basis(&c);
            assert_eq!(c.mode, CameraMode::Cinematic);
            assert!(!c.cinematic_caption.is_empty());
            // Once the entry transition finishes, the scene must stay on its target body.
            if step >= 90 {
                assert_eq!(c.system_index, system_index, "scene {scene:?}");
                assert_eq!(c.planet_index, planet_index, "scene {scene:?}");
            }
        }
        let radius = c.cam_rel_planet.length();
        let dir = c.cam_rel_planet / radius;
        if low_altitude {
            let planet = &universe.systems[system_index].planets[planet_index];
            let rot = planet_rotation_mat3_d(planet, c.sim_time);
            let ground = surface_radius_norm(planet, rot.transpose() * dir);
            assert!(
                radius >= ground + 0.002,
                "scene {scene:?} clipped terrain: radius {radius} ground {ground}"
            );
            assert!(radius < ground + 0.25, "surface flyover should stay low");
        } else {
            assert!(radius > 1.05);
        }
    }
}

#[test]
fn titanis_moonrise_camera_and_orbit_clear_hyperion_visual_sphere() {
    let universe = test_universe();
    let system = &universe.systems[0];
    let hyperion = &system.planets[4];
    let titanis = &system.planets[5];
    let hyperion_visual = scale::planet_visual_radius_au(hyperion.radius_km);
    let titanis_visual = scale::planet_visual_radius_au(titanis.radius_km);

    let mut c = CameraController::new();
    c.start_cinematic(CinematicScene::TitanisMoonrise, universe);
    for step in 0..40 {
        c.sample_cinematic_at(5.0 + step as f64 * 0.05, universe);
        let physical_positions = system.body_positions_au(c.sim_time);
        let physical_separation = (physical_positions[5] - physical_positions[4]).length();
        assert!(
            physical_separation < hyperion_visual,
            "physical Titanis orbit should stay physically close to Hyperion"
        );

        let visual_positions = scale::visual_body_positions_au(system, c.sim_time);
        let moon_pos = visual_positions[5];
        let hyperion_pos = visual_positions[4];
        let separation = (moon_pos - hyperion_pos).length();
        assert!(
            separation > hyperion_visual + titanis_visual,
            "step {step}: rendered Titanis must clear Hyperion's visual sphere"
        );

        let sample = ScaleSample::derive(
            titanis.radius_km,
            moon_pos,
            system.galaxy_pos_ly,
            c.cam_rel_planet,
        );
        let to_hyperion = hyperion_pos - sample.cam_pos_au;
        assert!(
            to_hyperion.length() > hyperion_visual * 1.5,
            "step {step}: moonrise camera must stay outside Hyperion's visual volume"
        );
        let forward_dot = c.cam_forward.dot(to_hyperion.normalize());
        assert!(
            forward_dot > 0.5,
            "step {step}: moonrise camera should frame Hyperion, forward dot {forward_dot}"
        );
    }
}

#[test]
fn grand_odyssey_visits_all_chapters() {
    let universe = test_universe();
    let mut c = CameraController::new();
    let chapters = [
        (1.0, 0usize, 1usize, "Grand Odyssey"),
        (12.0, 0, 1, "Approaching Orion Spur"),
        (25.0, 0, 1, "Piercing upper atmosphere"),
        (40.0, 0, 1, "Low-altitude sunset ridge"),
        (60.0, 0, 3, "Borealis IX"),
        (80.0, 0, 0, "Pyros IV"),
        (100.0, 0, 5, "Titanis"),
        (120.0, 1, 0, "Vespera II"),
        (125.5, 0, 1, "Grand Odyssey"),
    ];
    for (time, system_index, planet_index, caption_fragment) in chapters {
        c.sample_cinematic_at(time, universe);
        assert_eq!(c.system_index, system_index, "at t={time}");
        assert_eq!(c.planet_index, planet_index, "at t={time}");
        assert!(
            c.cinematic_caption.contains(caption_fragment),
            "at t={time} caption was {:?}",
            c.cinematic_caption
        );
        assert!(c.cam_rel_planet.is_finite());
        assert_camera_basis(&c);
        assert!(c.cam_rel_planet.length() > 1.0);
    }
}

#[test]
fn telemetry_reports_regimes_altitudes_and_zoom_progress() {
    let universe = test_universe();

    let galactic = manual_camera(0, 1, 32_000.0);
    let t = galactic.telemetry(universe, 12, 3);
    assert_eq!(t.scale_regime, ScaleRegime::GalacticSector);
    assert_eq!(t.scale_regime_label, "Galactic Sector");
    assert!(t.altitude_display.ends_with("kly") || t.altitude_display.ends_with("ly"));
    assert_eq!(t.system_index, 0);
    assert_eq!(t.system_name, "Helios Prime");
    assert_eq!(t.sector_name, "Orion Spur");
    assert_eq!(t.planet_index, 1);
    assert_eq!(t.planet_name, "Aurelia Prime");
    assert_eq!(t.planet_archetype, PlanetArchetype::Terran);
    assert_eq!(t.planet_archetype_label, "Terran Archipelago");
    assert_eq!(t.mode, FlightMode::Manual);
    assert_eq!(t.cinematic_id, -1);
    assert!(
        t.cinematic_caption
            .starts_with("Free Flight · Aurelia Prime")
    );
    assert_eq!(t.active_patches, 12);
    assert_eq!(t.max_lod_depth, 3);
    let sample = scale_sample(&galactic, universe);
    assert!((t.zoom_progress - scale::zoom_progress(sample.alt_radii)).abs() < 1e-12);
    assert!(t.zoom_progress > 0.96 && t.zoom_progress <= 1.0);
    assert_eq!(t.speed_display, "0.0 km/s");

    let system = manual_camera(0, 1, 25.0);
    let t = system.telemetry(universe, 0, 0);
    assert_eq!(t.scale_regime, ScaleRegime::StarSystem);
    assert!(t.altitude_display.ends_with(" AU"));
    assert!(t.altitude_display.parse::<f64>().is_err());
    assert_eq!(t.speed_display, "0.0 km/s");

    let orbit = manual_camera(0, 1, 1.0);
    let t = orbit.telemetry(universe, 0, 0);
    assert_eq!(t.scale_regime, ScaleRegime::PlanetaryOrbit);
    assert_eq!(t.altitude_display, "6540 km");

    let low_orbit = manual_camera(0, 5, 0.2);
    let t = low_orbit.telemetry(universe, 0, 0);
    assert_eq!(t.scale_regime, ScaleRegime::PlanetaryOrbit);
    assert_eq!(t.altitude_display, "536.0 km");

    let surface = manual_camera(0, 1, 0.05);
    let t = surface.telemetry(universe, 7, 2);
    assert_eq!(t.scale_regime, ScaleRegime::AtmosphericSurface);
    assert!(t.altitude_display.ends_with("km AGL"));
    assert_eq!(t.active_patches, 7);
    assert_eq!(t.max_lod_depth, 2);

    // Very low above local ground should format in metres AGL.
    let dir = spherical_dir(0.35, 0.2);
    let planet = &universe.systems[0].planets[1];
    let rot = planet_rotation_mat3_d(planet, 0.0);
    let ground = surface_radius_norm(planet, rot.transpose() * dir);
    let mut meters = manual_camera(0, 1, 0.05);
    meters.cam_rel_planet = dir * (ground + 0.00005);
    let t = meters.telemetry(universe, 0, 0);
    assert_eq!(t.scale_regime, ScaleRegime::AtmosphericSurface);
    assert!(t.altitude_display.ends_with("m AGL"));

    // Speed unit thresholds.
    let mut speed = manual_camera(0, 1, 25.0);
    speed.camera_speed_km_s = 500.0;
    assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "500.0 km/s");
    speed.camera_speed_km_s = 2_500.0;
    assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "2.5 Mm/s");
    speed.camera_speed_km_s = 100.0;
    speed.alt_radii = 32_000.0;
    speed.cam_rel_planet = spherical_dir(0.35, 0.2) * 32_001.0;
    assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "0.0003 c");
    speed.camera_speed_km_s = 30.0;
    assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "0.0001 c");

    // Warp and cinematic captions/ids.
    let mut warp = CameraController::new();
    warp.take_manual_control();
    warp.system_index = 0;
    warp.planet_index = 1;
    warp.zoom_to_preset(3, universe);
    let warp = warp.telemetry(universe, 0, 0);
    assert_eq!(warp.mode, FlightMode::Warp);
    assert_eq!(warp.cinematic_id, -1);
    assert_eq!(warp.selected_scene_id, 0);
    assert_eq!(
        warp.cinematic_caption,
        "Warping to Helios Prime / Aurelia Prime"
    );
    let cinematic = CameraController::new();
    let t = cinematic.telemetry(universe, 0, 0);
    assert_eq!(t.mode, FlightMode::Cinematic);
    assert_eq!(t.cinematic_id, 0);
    assert_eq!(t.selected_scene_id, 0);
    assert_eq!(t.cinematic_caption, CinematicScene::GrandOdyssey.label());
    assert_eq!(t.show_orbits, DEFAULT_SHOW_ORBITS);
    assert_eq!(t.bloom_strength, f64::from(DEFAULT_BLOOM_STRENGTH as f32));

    // Pause / time scale / orbit / bloom controls are reflected.
    let mut controls = manual_camera(0, 1, 25.0);
    controls.paused = true;
    controls.time_scale = 12.5;
    controls.show_orbits = false;
    controls.bloom_strength = 0.75;
    controls.reduce_motion = true;
    let t = controls.telemetry(universe, 0, 0);
    assert!(t.paused);
    assert!((t.time_scale - 12.5).abs() < 1e-12);
    assert!(!t.show_orbits);
    assert!((t.bloom_strength - 0.75).abs() < 1e-6);
    assert!(t.reduce_motion);

    // Zoom progress follows the documented logarithmic scale and clamps.
    let mut progress = manual_camera(0, 1, scale::MIN_ALT_RADII);
    assert!(progress.telemetry(universe, 0, 0).zoom_progress.abs() < 1e-12);
    set_altitude(&mut progress, scale::MAX_ALT_RADII);
    assert!((progress.telemetry(universe, 0, 0).zoom_progress - 1.0).abs() < 1e-12);
    set_altitude(&mut progress, 0.0001);
    assert!(progress.telemetry(universe, 0, 0).zoom_progress.abs() < 1e-12);
    set_altitude(&mut progress, 1_000_000.0);
    assert!((progress.telemetry(universe, 0, 0).zoom_progress - 1.0).abs() < 1e-12);

    set_altitude(&mut progress, 1.0);
    let expected = scale::zoom_progress(1.0);
    assert!((progress.telemetry(universe, 0, 0).zoom_progress - expected).abs() < 1e-12);
    set_altitude(&mut progress, 25.0);
    let later = progress.telemetry(universe, 0, 0).zoom_progress;
    assert!(later > expected);
}

#[test]
fn zoom_presets_reach_claimed_regimes() {
    let universe = test_universe();
    let cases = [
        (0u32, ScaleRegime::AtmosphericSurface),
        (1, ScaleRegime::PlanetaryOrbit),
        (2, ScaleRegime::StarSystem),
        (3, ScaleRegime::GalacticSector),
    ];
    for (level, expected_regime) in cases {
        let mut c = manual_camera(0, 1, 10.0);
        c.zoom_to_preset(level, universe);
        assert_eq!(c.mode, CameraMode::Warp);
        for _ in 0..60 {
            c.step(0.1, universe);
        }
        assert_eq!(c.mode, CameraMode::Manual);
        let t = c.telemetry(universe, 0, 0);
        assert_eq!(t.scale_regime, expected_regime, "preset level {level}");
    }
}

#[test]
fn max_zoom_reaches_readme_galaxy_claim_for_every_body() {
    let universe = test_universe();
    for (sys_idx, sys) in universe.systems.iter().enumerate() {
        for (planet_idx, planet) in sys.planets.iter().enumerate() {
            let p_pos = sys.body_position_au(planet_idx, 0.0);
            let dir = if p_pos.length_squared() > 0.0 {
                -p_pos.normalize()
            } else {
                DVec3::X
            };
            let mut c = manual_camera(sys_idx, planet_idx, scale::MAX_ALT_RADII);
            c.apply_spherical_pose(dir, 1.0 + scale::MAX_ALT_RADII, 0.0, 0.0);
            let t = c.telemetry(universe, 0, 0);
            let sample = scale_sample(&c, universe);
            assert!(
                sample.galaxy_distance_ly >= scale::README_GALAXY_REACH_LY,
                "{} / {} only reaches {:.0} ly",
                sys.name,
                planet.name,
                sample.galaxy_distance_ly
            );
            assert_eq!(t.scale_regime, ScaleRegime::GalacticSector);
            assert!(t.altitude_display.ends_with("kly"));
            assert!((t.zoom_progress - 1.0).abs() < 1e-12);
        }
    }
}

#[test]
fn telemetry_matches_render_frame_scale_path() {
    let universe = test_universe();
    for alt in [0.05, 1.0, 25.0, 32_000.0] {
        let c = manual_camera(0, 1, alt);
        let frame = c.build_render_frame(1280, 720);
        let sys = &universe.systems[frame.system_index];
        let planet = &sys.planets[frame.planet_index];
        let p_pos = sys.body_position_au(frame.planet_index, frame.sim_time);
        let render_sample = ScaleSample::derive(
            planet.radius_km,
            p_pos,
            sys.galaxy_pos_ly,
            frame.cam_rel_planet_radii,
        );
        let t = c.telemetry(universe, 0, 0);

        assert_eq!(t.scale_regime, render_sample.regime);
        assert_eq!(t.scale_regime_label, render_sample.regime.label());
        assert!((t.zoom_progress - scale::zoom_progress(render_sample.alt_radii)).abs() < 1e-12);
        match render_sample.regime {
            ScaleRegime::GalacticSector => {
                let ly = render_sample.galaxy_distance_ly;
                let expected = if ly >= 1_000.0 {
                    format!("{:.1} kly", ly / 1_000.0)
                } else {
                    format!("{:.0} ly", ly)
                };
                assert_eq!(t.altitude_display, expected);
            }
            ScaleRegime::StarSystem => {
                assert_eq!(
                    t.altitude_display,
                    format!("{:.2} AU", render_sample.dist_from_star_au)
                );
            }
            ScaleRegime::PlanetaryOrbit => {
                let km = render_sample.alt_radii * planet.radius_km;
                let expected = if km >= 1_000.0 {
                    format!("{:.0} km", km)
                } else {
                    format!("{:.1} km", km)
                };
                assert_eq!(t.altitude_display, expected);
            }
            ScaleRegime::AtmosphericSurface => {
                assert!(t.altitude_display.ends_with("AGL"));
            }
        }
    }
}

#[test]
fn spherical_pose_is_orthonormal_at_all_horizon_and_roll_angles() {
    let mut c = CameraController::new();
    for &(yaw, pitch) in &[
        (0.0, 0.0),
        (0.5, 0.3),
        (-1.2, -0.7),
        (std::f64::consts::PI, 1.4),
        (0.0, std::f64::consts::FRAC_PI_2),
    ] {
        let dir = spherical_dir(yaw, pitch);
        assert_unit(dir, "spherical dir");
        for &horizon in &[0.0, 0.2, 0.5, 1.2] {
            for &roll in &[0.0, 0.3, -0.5] {
                c.apply_spherical_pose(dir, 2.5, horizon, roll);
                assert!(c.cam_rel_planet.is_finite());
                assert!((c.cam_rel_planet - dir * 2.5).length() < 1e-12);
                assert_camera_basis(&c);
            }
        }
    }
}

#[test]
fn velocity_conversions_and_formatting_are_physical() {
    assert_eq!(scale::KM_PER_AU, 149_597_870.7);
    assert_eq!(LIGHT_SPEED_KM_S, 299_792.458);
    assert_eq!(au_per_second_to_km_s(1.0), scale::KM_PER_AU);
    assert!((speed_km_s_to_c(30.0) - 30.0 / 299_792.458).abs() < 1e-15);

    // 30 km/s is ~0.0001 c and must never be fabricated into 1 c.
    let thirty_km_s = format_speed_display(30.0, true);
    assert_eq!(thirty_km_s, "0.0001 c");
    assert_ne!(thirty_km_s, "1 c");

    assert_eq!(format_speed_display(0.0, true), "0.0 km/s");
    assert_eq!(format_speed_display(0.0, false), "0.0 km/s");
    assert_eq!(format_speed_display(-10.0, true), "0.0 km/s");
    assert_eq!(format_speed_display(f64::NAN, true), "0.0 km/s");
    assert_eq!(format_speed_display(f64::INFINITY, false), "0.0 km/s");
    assert_eq!(format_speed_display(LIGHT_SPEED_KM_S, true), "1.00 c");
    assert_eq!(format_speed_display(2.0 * LIGHT_SPEED_KM_S, true), "2.00 c");
    assert_eq!(
        format_speed_display(10.0 * LIGHT_SPEED_KM_S, true),
        "10.0 c"
    );
    assert_eq!(
        format_speed_display(100.0 * LIGHT_SPEED_KM_S, true),
        "100 c"
    );
    assert_eq!(format_speed_display(500.0, false), "500.0 km/s");
    assert_eq!(format_speed_display(2_500.0, false), "2.5 Mm/s");
}

#[test]
fn velocity_smoothing_is_time_based_and_frame_rate_independent() {
    let dt = 1.0 / 60.0;
    let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt).exp();
    let stepped = smooth_speed(10.0, 100.0, dt);
    assert!((stepped - (10.0 + 90.0 * alpha)).abs() < 1e-12);

    let mut at_60_hz = 0.0;
    for _ in 0..60 {
        at_60_hz = smooth_speed(at_60_hz, 100.0, 1.0 / 60.0);
    }
    let mut at_120_hz = 0.0;
    for _ in 0..120 {
        at_120_hz = smooth_speed(at_120_hz, 100.0, 1.0 / 120.0);
    }
    let mut at_30_hz = 0.0;
    for _ in 0..30 {
        at_30_hz = smooth_speed(at_30_hz, 100.0, 1.0 / 30.0);
    }
    assert!((at_60_hz - at_120_hz).abs() < 1e-9);
    assert!((at_60_hz - at_30_hz).abs() < 1e-9);
    let expected_one_second = 100.0 * (1.0 - (-VELOCITY_SMOOTHING_RATE).exp());
    assert!((at_60_hz - expected_one_second).abs() < 1e-9);
}

#[test]
fn velocity_uses_world_displacement_and_resets_on_reference_change() {
    let universe = test_universe();
    let system = &universe.systems[0];
    let planet = &system.planets[1];

    let mut position_cam = manual_camera(0, 1, 2.0);
    position_cam.sim_time = 10.0;
    position_cam.cam_rel_planet = DVec3::new(0.0, 2.0, 0.0);
    let body_positions = scale::visual_body_positions_au(system, 10.0);
    let visual_radius_au = scale::planet_visual_radius_au(planet.radius_km);
    let expected_pos = body_positions[1] + DVec3::new(0.0, 2.0, 0.0) * visual_radius_au;
    assert!((position_cam.camera_world_position_au(universe) - expected_pos).length() < 1e-12);

    // The camera world position matches the renderer's shared ScaleSample trajectory, including
    // stylized visual radii and visual-orbit framing for tight moons such as Titanis.
    for planet_index in [1usize, 5usize] {
        let system = &universe.systems[0];
        let planet = &system.planets[planet_index];
        let mut render_pose = manual_camera(0, planet_index, 2.0);
        render_pose.sim_time = 12.0;
        render_pose.cam_rel_planet = spherical_dir(0.6, -0.25) * 2.75;
        let visual_positions = scale::visual_body_positions_au(system, render_pose.sim_time);
        let renderer_sample = ScaleSample::derive(
            planet.radius_km,
            visual_positions[planet_index],
            system.galaxy_pos_ly,
            render_pose.cam_rel_planet,
        );
        assert!(
            (render_pose.camera_world_position_au(universe) - renderer_sample.cam_pos_au).length()
                < 1e-12,
            "velocity sample frame must match renderer camera position for body {planet_index}"
        );
        if planet_index == 5 {
            assert!(
                (visual_positions[5] - system.body_position_au(5, render_pose.sim_time)).length()
                    > 1e-6,
                "Titanis uses the documented moon visual-orbit framing"
            );
        }
    }

    // With a frozen orbit, local camera motion still produces real speed from consecutive samples.
    let mut c = manual_camera(0, 1, 25.0);
    c.time_scale = 0.0;
    c.target_yaw = c.yaw + 0.4;
    c.step(0.05, universe);
    assert_eq!(c.camera_speed_km_s, 0.0, "first sample primes estimator");
    c.step(0.05, universe);
    assert!(c.camera_speed_km_s > 0.0);

    // Switching the focused body (warp midpoint / cinematic cut) discards cross-reference displacement.
    c.planet_index = 3;
    c.alt_radii = 25.0;
    c.target_alt_radii = 25.0;
    c.cam_rel_planet = spherical_dir(0.35, 0.2) * 26.0;
    c.apply_spherical_pose(spherical_dir(0.35, 0.2), 26.0, 0.0, 0.0);
    c.step(0.05, universe);
    assert_eq!(
        c.camera_speed_km_s, 0.0,
        "reference switch must reset the estimator instead of spiking"
    );
    assert_eq!(c.telemetry(universe, 0, 0).speed_display, "0.0 km/s");
    c.step(0.05, universe);
    assert!(c.camera_speed_km_s.is_finite());
}

#[test]
fn velocity_includes_orbital_motion_in_world_space() {
    let universe = test_universe();
    let mut c = manual_camera(0, 1, 2.0);
    c.time_scale = 1.0;
    c.step(0.05, universe);
    let pos_a = c.camera_world_position_au(universe);
    let dt = 0.05;
    c.step(dt, universe);
    let pos_b = c.camera_world_position_au(universe);
    let instant_km_s = au_per_second_to_km_s((pos_b - pos_a).length() / dt);
    let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt).exp();
    assert!(instant_km_s > 0.0);
    assert!(
        (c.camera_speed_km_s - instant_km_s * alpha).abs() <= instant_km_s * alpha * 1e-6 + 1e-6
    );
}

#[test]
fn warp_midpoint_resets_speed_without_spike() {
    let universe = test_universe();
    let mut c = manual_camera(0, 1, 50.0);
    c.time_scale = 0.0;
    c.warp_to(1, 0, 10.0, universe);
    assert_eq!(c.camera_speed_km_s, 0.0);
    assert!(c.last_speed_sample.is_none());

    let mut switched_speed = None;
    for _ in 0..120 {
        let before = (c.system_index, c.planet_index);
        c.step(0.05, universe);
        let after = (c.system_index, c.planet_index);
        assert!(c.camera_speed_km_s.is_finite());
        if after != before {
            switched_speed = Some(c.camera_speed_km_s);
        }
    }
    assert_eq!(
        switched_speed,
        Some(0.0),
        "warp midpoint reference switch must reset instead of spiking"
    );
}

#[test]
fn paused_camera_reports_zero_speed_and_resets_on_resume() {
    let universe = test_universe();
    let mut c = manual_camera(0, 1, 25.0);
    c.time_scale = 1.0;
    c.target_yaw = c.yaw + 0.5;
    c.step(0.05, universe);
    c.step(0.05, universe);
    assert!(c.camera_speed_km_s > 0.0);

    c.set_paused(true);
    assert_eq!(c.camera_speed_km_s, 0.0, "pausing clears speed immediately");
    for _ in 0..3 {
        c.step(0.05, universe);
        assert_eq!(c.camera_speed_km_s, 0.0);
        assert_eq!(c.telemetry(universe, 0, 0).speed_display, "0.0 km/s");
    }

    // Resume: discard the paused gap, then resume measuring real displacement.
    c.set_paused(false);
    c.step(0.05, universe);
    assert_eq!(c.camera_speed_km_s, 0.0);
    c.step(0.05, universe);
    assert!(c.camera_speed_km_s > 0.0);
    assert!(c.camera_speed_km_s.is_finite());
}

#[test]
fn build_render_frame_copies_camera_state() {
    let mut c = manual_camera(0, 1, 2.0);
    c.show_orbits = false;
    c.bloom_strength = 0.75;
    let frame = c.build_render_frame(1280, 720);
    assert_eq!(frame.width, 1280);
    assert_eq!(frame.height, 720);
    assert_eq!(frame.system_index, 0);
    assert_eq!(frame.planet_index, 1);
    assert!((frame.sim_time - c.sim_time).abs() < 1e-12);
    assert!((frame.visual_time - c.visual_time).abs() < 1e-12);
    assert_eq!(frame.cam_rel_planet_radii, c.cam_rel_planet);
    assert_eq!(frame.cam_forward, c.cam_forward);
    assert_eq!(frame.cam_up, c.cam_up);
    assert_eq!(frame.cam_right, c.cam_right);
    assert!((frame.fov_y_rad - c.fov_y_rad).abs() < 1e-12);
    assert!(!frame.show_orbits);
    assert!((frame.bloom_strength - 0.75).abs() < 1e-6);
    assert!(scale::planet_visual_radius_au(85_000.0) > 0.0);
}

#[test]
fn pause_freezes_world_clock_only() {
    let universe = test_universe();
    let mut c = CameraController::new();
    let sim0 = c.sim_time;
    let pose0 = c.cam_rel_planet;
    c.paused = true;

    c.step(0.05, universe);
    assert!(
        (c.sim_time - sim0).abs() < 1e-12,
        "paused world time must not advance"
    );
    assert!((c.real_time - 0.05).abs() < 1e-12);
    assert!((c.visual_time - 0.05).abs() < 1e-12);
    assert!((c.cinematic_time - 0.05).abs() < 1e-9);
    assert!(
        (c.cam_rel_planet - pose0).length() > 1e-6,
        "cinematic director should continue while world time is paused"
    );
    assert_eq!(c.camera_speed_km_s, 0.0, "paused world velocity is zero");

    let frame = c.build_render_frame(640, 360);
    assert!(
        (frame.sim_time - sim0).abs() < 1e-12,
        "world shaders freeze on pause"
    );
    assert!(
        (frame.visual_time - 0.05).abs() < 1e-12,
        "ornament clock keeps running"
    );

    c.paused = false;
    c.step(0.05, universe);
    assert!((c.sim_time - (sim0 + 0.05)).abs() < 1e-9);
}

#[test]
fn time_scale_scales_only_world_clock() {
    let universe = test_universe();
    let mut c = CameraController::new();
    let sim0 = c.sim_time;
    c.time_scale = 10.0;

    c.step(0.04, universe);
    assert!((c.sim_time - wrap_sim_time(sim0 + 0.4)).abs() < 1e-9);
    assert!((c.real_time - 0.04).abs() < 1e-12);
    assert!((c.visual_time - 0.04).abs() < 1e-12);
    assert!((c.cinematic_time - 0.04).abs() < 1e-9);

    let sim_after = c.sim_time;
    c.time_scale = 0.0;
    c.step(0.04, universe);
    assert!(
        (c.sim_time - sim_after).abs() < 1e-12,
        "zero scale freezes world time"
    );
    assert!((c.real_time - 0.08).abs() < 1e-12);
    assert!((c.visual_time - 0.08).abs() < 1e-12);
    assert!((c.cinematic_time - 0.08).abs() < 1e-9);
}

#[test]
fn large_frame_gaps_are_clamped_and_zero_dt_has_no_minimum_step() {
    let universe = test_universe();
    assert_eq!(sanitize_frame_dt(0.0), 0.0);
    assert_eq!(sanitize_frame_dt(-1.0), 0.0);
    assert_eq!(sanitize_frame_dt(f64::NAN), 0.0);
    assert_eq!(sanitize_frame_dt(f64::INFINITY), 0.0);
    assert_eq!(sanitize_frame_dt(10.0), MAX_FRAME_DT_SECONDS);
    assert_eq!(sanitize_frame_dt(0.01), 0.01);

    let mut zero = manual_camera(0, 1, 10.0);
    zero.set_key(1, true);
    let target0 = zero.target_alt_radii;
    zero.step(0.0, universe);
    zero.step(-2.0, universe);
    zero.step(f64::NAN, universe);
    zero.step(f64::INFINITY, universe);
    assert_eq!(zero.sim_time, 0.0);
    assert_eq!(zero.real_time, 0.0);
    assert_eq!(zero.visual_time, 0.0);
    assert_eq!(zero.target_alt_radii, target0, "no synthetic minimum delta");

    zero.camera_speed_km_s = 123.0;
    zero.paused = true;
    zero.step(0.0, universe);
    assert_eq!(
        zero.camera_speed_km_s, 0.0,
        "zero-dt pause clears stale speed"
    );

    let mut gap = manual_camera(0, 1, 10.0);
    gap.set_key(1, true);
    gap.step(10.0, universe);
    let mut bounded = manual_camera(0, 1, 10.0);
    bounded.set_key(1, true);
    bounded.step(MAX_FRAME_DT_SECONDS, universe);

    assert!((gap.real_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
    assert!((gap.sim_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
    assert!((gap.visual_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
    assert!((gap.target_alt_radii - bounded.target_alt_radii).abs() < 1e-12);
    assert!((gap.sim_time - bounded.sim_time).abs() < 1e-12);
}

#[test]
fn deterministic_stepping_and_cinematic_sampler_are_frame_rate_independent() {
    let universe = test_universe();
    let mut coarse = CameraController::new();
    let mut fine = CameraController::new();

    for _ in 0..20 {
        fine.step(0.01, universe);
    }
    for _ in 0..10 {
        coarse.step(0.02, universe);
    }

    assert!((coarse.sim_time - fine.sim_time).abs() < 1e-9);
    assert!((coarse.real_time - fine.real_time).abs() < 1e-12);
    assert!((coarse.visual_time - fine.visual_time).abs() < 1e-12);
    assert!((coarse.cinematic_time - fine.cinematic_time).abs() < 1e-9);
    assert!((coarse.cam_rel_planet - fine.cam_rel_planet).length() < 1e-7);
    assert!((coarse.cam_forward - fine.cam_forward).length() < 1e-7);
    assert!((coarse.alt_radii - fine.alt_radii).abs() < 1e-7);

    let mut sampled = CameraController::new();
    sampled.sim_time = fine.sim_time;
    sampled.sample_cinematic_at(fine.cinematic_time, universe);
    assert!((sampled.cam_rel_planet - fine.cam_rel_planet).length() < 1e-9);
    assert!((sampled.cam_forward - fine.cam_forward).length() < 1e-9);
}

#[test]
fn world_time_wraps_preserving_orbit_rotation_and_bounds() {
    let universe = test_universe();
    let mut c = manual_camera(0, 1, 10.0);
    let start = SIM_TIME_WRAP_SECONDS - 0.05;
    c.sim_time = start;
    c.time_scale = 2.0;
    c.step(0.05, universe);
    assert!(c.sim_time >= 0.0 && c.sim_time < SIM_TIME_WRAP_SECONDS);
    assert!((c.sim_time - wrap_sim_time(start + 0.1)).abs() < 1e-9);

    let system = &universe.systems[0];
    let expected = system.body_position_au(1, start + 0.1);
    let actual = system.body_position_au(1, c.sim_time);
    assert!((expected - actual).length() < 1e-9);
    let expected_visual = scale::visual_body_position_au(system, 1, start + 0.1);
    let actual_visual = scale::visual_body_position_au(system, 1, c.sim_time);
    assert!((expected_visual - actual_visual).length() < 1e-9);

    c.time_scale = 200.0;
    for _ in 0..100 {
        c.step(MAX_FRAME_DT_SECONDS, universe);
    }
    assert!(c.sim_time.is_finite());
    assert!((0.0..SIM_TIME_WRAP_SECONDS).contains(&c.sim_time));
}

#[test]
fn visual_clock_wraps_without_twinkle_phase_jump() {
    let universe = test_universe();
    let eps = 1e-6;
    let t0 = VISUAL_TIME_WRAP_SECONDS - eps;
    let t1 = eps;
    for rate in [2.4_f64, 3.1_f64] {
        assert!(((t1 * rate).sin() - (t0 * rate).sin()).abs() < 1e-5);
    }

    let mut c = manual_camera(0, 1, 10.0);
    c.real_time = VISUAL_TIME_WRAP_SECONDS - 0.01;
    c.visual_time = c.real_time;
    c.step(0.02, universe);
    assert!((0.0..VISUAL_TIME_WRAP_SECONDS).contains(&c.visual_time));
    assert!((c.visual_time - 0.01).abs() < 1e-9);
}

#[test]
fn velocity_remains_continuous_across_wrap_and_pause_zero_dt() {
    let universe = test_universe();
    let mut baseline = manual_camera(0, 1, 2.0);
    baseline.sim_time = 12.0;
    baseline.step(0.05, universe);
    baseline.step(0.05, universe);
    let baseline_speed = baseline.camera_speed_km_s;
    assert!(baseline_speed.is_finite() && baseline_speed > 0.0);

    let mut crossing = manual_camera(0, 1, 2.0);
    crossing.sim_time = SIM_TIME_WRAP_SECONDS - 0.04;
    crossing.step(0.05, universe);
    assert_eq!(
        crossing.camera_speed_km_s, 0.0,
        "first sample primes after wrap"
    );
    crossing.step(0.05, universe);
    crossing.step(0.05, universe);
    assert!(crossing.camera_speed_km_s.is_finite());
    assert!(
        crossing.camera_speed_km_s > baseline_speed * 0.5
            && crossing.camera_speed_km_s < baseline_speed * 2.0,
        "wrap crossing must not spike velocity: {} vs baseline {}",
        crossing.camera_speed_km_s,
        baseline_speed
    );
}

fn angle_between(a: DVec3, b: DVec3) -> f64 {
    a.normalize_or_zero()
        .dot(b.normalize_or_zero())
        .clamp(-1.0, 1.0)
        .acos()
}

fn frustum_half_extents(c: &CameraController, aspect: f64) -> (f64, f64) {
    let tan_y = (c.fov_y_rad * 0.5).tan();
    (tan_y * aspect, tan_y)
}

fn direction_in_frustum(c: &CameraController, direction: DVec3, aspect: f64) -> bool {
    let dir = direction.normalize_or_zero();
    if dir.length_squared() < 0.5 {
        return false;
    }
    let z = dir.dot(c.cam_forward);
    if z <= 0.0 {
        return false;
    }
    let (tan_x, tan_y) = frustum_half_extents(c, aspect);
    let x = dir.dot(c.cam_right);
    let y = dir.dot(c.cam_up);
    x.abs() <= z * tan_x && y.abs() <= z * tan_y
}

fn local_ground_radius(c: &CameraController, universe: &GalaxyUniverse) -> f64 {
    let planet = &universe.systems[c.system_index].planets[c.planet_index];
    let dir = c.cam_rel_planet.normalize_or_zero();
    let rot = planet_rotation_mat3_d(planet, c.sim_time);
    surface_radius_norm(planet, rot.transpose() * dir)
}

fn visible_ring_samples(
    c: &CameraController,
    universe: &GalaxyUniverse,
    system_index: usize,
    planet_index: usize,
    aspect: f64,
) -> usize {
    let planet = &universe.systems[system_index].planets[planet_index];
    if !planet.has_rings {
        return 0;
    }
    let rot = planet_rotation_mat3_d(planet, c.sim_time);
    let inner = planet.ring_inner as f64;
    let outer = planet.ring_outer as f64;
    let samples = 192usize;
    let mut visible = 0usize;
    for i in 0..samples {
        let theta = std::f64::consts::TAU * (i as f64) / (samples as f64);
        for frac in [0.12, 0.42, 0.72, 0.95] {
            let radius = inner + (outer - inner) * frac;
            let world_point = rot * DVec3::new(radius * theta.cos(), 0.0, radius * theta.sin());
            let to_point = world_point - c.cam_rel_planet;
            if direction_in_frustum(c, to_point, aspect) {
                visible += 1;
            }
        }
    }
    visible
}

#[test]
fn grand_odyssey_timeline_stays_continuous_clearance_safe_and_loops() {
    let universe = test_universe();
    let mut c = CameraController::new();
    let cycle = scale::GRAND_ODYSSEY_CYCLE_SECONDS;

    // Exact loop closure: t = cycle is the same pose/body/caption as t = 0.
    c.sample_cinematic_at(0.0, universe);
    let start_pose = c.capture_pose();
    let start_body = (c.system_index, c.planet_index);
    let start_caption = c.cinematic_caption.clone();
    c.sample_cinematic_at(cycle, universe);
    assert_eq!((c.system_index, c.planet_index), start_body);
    assert_eq!(c.cinematic_caption, start_caption);
    assert!((c.cam_rel_planet - start_pose.cam_rel_planet).length() < 1e-9);
    assert!(angle_between(c.cam_forward, start_pose.cam_forward) < 1e-9);
    assert!(angle_between(c.cam_up, start_pose.cam_up) < 1e-9);

    // Sample the full cycle plus the wrap at fixed dt and bound every step.
    let dt = 1.0 / 60.0;
    let steps = (cycle / dt).ceil() as usize;
    c.sample_cinematic_at(0.0, universe);
    let mut prev = c.capture_pose();
    let mut prev_body = (c.system_index, c.planet_index);
    let mut max_angle = 0.0_f64;
    let mut max_log_alt_delta = 0.0_f64;
    let mut max_orientation = 0.0_f64;
    let mut max_surface_distance = 0.0_f64;
    let mut max_log_time = 0.0_f64;
    let mut max_angle_time = 0.0_f64;
    let mut max_orientation_time = 0.0_f64;
    let mut min_clearance = f64::INFINITY;
    let mut body_switches = 0usize;
    for step in 1..=steps {
        let time = step as f64 * dt;
        c.sample_cinematic_at(time, universe);
        let cur = c.capture_pose();
        assert!(cur.cam_rel_planet.is_finite());
        assert!(
            cur.radius() <= 1.0 + scale::MAX_ALT_RADII + 1e-6,
            "step {step}: radius {} exceeded the shared max altitude",
            cur.radius()
        );
        assert_camera_basis(&c);
        let dir_angle = angle_between(prev.cam_rel_planet, cur.cam_rel_planet);
        let log_alt_delta = ((cur.radius().max(1e-9)).ln() - (prev.radius().max(1e-9)).ln()).abs();
        let orientation = angle_between(prev.cam_forward, cur.cam_forward)
            .max(angle_between(prev.cam_up, cur.cam_up));
        if dir_angle > max_angle {
            max_angle = dir_angle;
            max_angle_time = time;
        }
        if log_alt_delta > max_log_alt_delta {
            max_log_alt_delta = log_alt_delta;
            max_log_time = time;
        }
        if orientation > max_orientation {
            max_orientation = orientation;
            max_orientation_time = time;
        }
        let ground = local_ground_radius(&c, universe);
        let clearance = cur.radius() - ground;
        min_clearance = min_clearance.min(clearance);
        assert!(
            clearance > 0.0018,
            "step {step} t={time:.3}: terrain penetration clearance={clearance}"
        );
        if cur.radius() < 1.05 && prev.radius() < 1.05 {
            max_surface_distance =
                max_surface_distance.max((cur.cam_rel_planet - prev.cam_rel_planet).length());
        }
        if (c.system_index, c.planet_index) != prev_body {
            body_switches += 1;
            // Body switches occur high in the transfer arc, never in the terrain frame.
            assert!(
                cur.radius() > 100.0,
                "body switch should happen in the transfer arc, radius={}",
                cur.radius()
            );
        }
        prev = cur;
        prev_body = (c.system_index, c.planet_index);
    }
    // Loop boundary is included in the final step (step == steps wraps to t == cycle).
    assert_eq!(prev_body, start_body);
    assert!(
        (prev.cam_rel_planet - start_pose.cam_rel_planet).length() < 1e-6,
        "loop should return to the exact opening pose"
    );
    assert!(
        body_switches >= 5,
        "expected 4 chapter transfers plus loop transfer, saw {body_switches}"
    );
    assert!(
        max_angle < 0.12,
        "per-step direction angular change too large: {max_angle}"
    );
    assert!(
        max_log_alt_delta < 0.09,
        "per-step log-altitude change too large: {max_log_alt_delta} at t={max_log_time} (angle max {max_angle} at {max_angle_time}, orient max {max_orientation} at {max_orientation_time})"
    );
    assert!(
        max_orientation < 0.10,
        "per-step orientation change too large: {max_orientation} at {max_orientation_time}"
    );
    assert!(
        max_surface_distance < 0.02,
        "surface per-step position jump too large: {max_surface_distance}"
    );
    assert!(
        min_clearance > 0.0018,
        "minimum terrain clearance {min_clearance}"
    );

    // Every internal segment transition is locally continuous around its midpoint switch.
    let transition_midpoints = [
        (director::GO_AURELIA_FLYOVER_END + director::GO_BOREALIS_START) * 0.5,
        (director::GO_BOREALIS_END + director::GO_PYROS_START) * 0.5,
        (director::GO_PYROS_END + director::GO_TITANIS_START) * 0.5,
        (director::GO_TITANIS_END + director::GO_VESPERA_START) * 0.5,
        (director::GO_LOOP_START + cycle) * 0.5,
    ];
    for mid in transition_midpoints {
        c.sample_cinematic_at(mid - 1e-5, universe);
        let before = c.capture_pose();
        c.sample_cinematic_at(mid + 1e-5, universe);
        let after = c.capture_pose();
        assert_camera_basis(&c);
        assert!(angle_between(before.cam_rel_planet, after.cam_rel_planet) < 1e-3);
        assert!(
            (before.radius().ln() - after.radius().ln()).abs() < 1e-3,
            "radius jump at transition midpoint {mid}"
        );
        assert!(angle_between(before.cam_forward, after.cam_forward) < 1e-3);
        assert!(angle_between(before.cam_up, after.cam_up) < 1e-3);
    }
}

#[test]
fn grand_odyssey_timeline_is_deterministic_across_frame_rates_and_substeps() {
    let universe = test_universe();
    let boundaries = [
        (48.0, 56.0),
        (68.0, 76.0),
        (86.0, 94.0),
        (104.0, 112.0),
        (117.0, 127.0),
    ];
    for (start, end) in boundaries {
        let mut fine = CameraController::new();
        let mut coarse = CameraController::new();
        fine.sample_cinematic_at(start, universe);
        coarse.sample_cinematic_at(start, universe);
        let fine_dt = 1.0 / 120.0;
        let coarse_dt = 1.0 / 30.0;
        let elapsed = end - start;
        let fine_steps = (elapsed / fine_dt).round() as usize;
        let coarse_steps = (elapsed / coarse_dt).round() as usize;
        for _ in 0..fine_steps {
            fine.step(fine_dt, universe);
        }
        for _ in 0..coarse_steps {
            coarse.step(coarse_dt, universe);
        }
        assert!(
            (fine.cinematic_time - coarse.cinematic_time).abs() < 1e-9,
            "director clocks diverged"
        );
        assert_eq!(fine.system_index, coarse.system_index);
        assert_eq!(fine.planet_index, coarse.planet_index);
        assert!(
            (fine.cam_rel_planet - coarse.cam_rel_planet).length() < 1e-5,
            "position diverged at [{start}, {end}]: fine={:?} coarse={:?}",
            fine.cam_rel_planet,
            coarse.cam_rel_planet
        );
        assert!(angle_between(fine.cam_forward, coarse.cam_forward) < 1e-5);
        assert!(angle_between(fine.cam_up, coarse.cam_up) < 1e-5);
    }
}

#[test]
fn scene_entry_blends_from_current_pose_without_jumping_or_clipping() {
    let universe = test_universe();
    let cases = [
        (CinematicScene::AureliaCanyon, 0usize, 1usize),
        (CinematicScene::BorealisRings, 0, 3),
        (CinematicScene::TitanisMoonrise, 0, 5),
        (CinematicScene::VesperaBiolum, 1, 0),
        (CinematicScene::GalaxyPanorama, 0, 1),
    ];
    for (scene, target_system, target_planet) in cases {
        // Start from a manual surface/close-orbit pose on a different body.
        let mut c = manual_camera(0, 2, 0.09);
        c.sim_time = 17.0;
        set_altitude(&mut c, 0.09);
        let before = c.capture_pose();
        c.start_cinematic(scene, universe);
        assert_eq!(c.mode, CameraMode::Cinematic);
        assert_eq!(c.cinematic_scene, scene);
        // Immediate takeover must not mutate the rendered pose.
        assert!((c.cam_rel_planet - before.cam_rel_planet).length() < 1e-12);
        assert!((c.cam_forward - before.cam_forward).length() < 1e-12);
        assert!((c.cam_up - before.cam_up).length() < 1e-12);
        assert!((c.cam_right - before.cam_right).length() < 1e-12);

        let dt = 1.0 / 60.0;
        let mut prev = c.capture_pose();
        let mut max_angle = 0.0_f64;
        let mut max_log_alt = 0.0_f64;
        let mut max_orientation = 0.0_f64;
        let mut settled = false;
        for step in 0..360 {
            c.step(dt, universe);
            let cur = c.capture_pose();
            assert_camera_basis(&c);
            assert!(cur.cam_rel_planet.is_finite());
            max_angle = max_angle.max(angle_between(prev.cam_rel_planet, cur.cam_rel_planet));
            max_log_alt =
                max_log_alt.max((cur.radius().max(1e-9).ln() - prev.radius().max(1e-9).ln()).abs());
            max_orientation = max_orientation.max(
                angle_between(prev.cam_forward, cur.cam_forward)
                    .max(angle_between(prev.cam_up, cur.cam_up)),
            );
            let ground = local_ground_radius(&c, universe);
            assert!(
                cur.radius() > ground + 0.0018,
                "scene {scene:?} step {step} clipped terrain: radius={} ground={ground}",
                cur.radius()
            );
            if step == 0 {
                // First frame must ease out of the captured pose, not jump to scene start.
                assert!(angle_between(prev.cam_forward, cur.cam_forward) < 0.02);
                assert!(
                    (cur.radius().ln() - prev.radius().ln()).abs() < 0.02,
                    "first-frame radius jump {} -> {}",
                    prev.radius(),
                    cur.radius()
                );
            }
            if step >= 300 {
                if (c.system_index, c.planet_index) == (target_system, target_planet) {
                    settled = true;
                }
                assert_eq!(c.system_index, target_system, "scene {scene:?}");
                assert_eq!(c.planet_index, target_planet, "scene {scene:?}");
            }
            prev = cur;
        }
        assert!(settled, "scene {scene:?} did not settle on target body");
        assert!(
            max_angle < 0.12,
            "scene {scene:?} per-step direction change {max_angle}"
        );
        assert!(
            max_log_alt < 0.11,
            "scene {scene:?} per-step log-altitude change {max_log_alt}"
        );
        assert!(
            max_orientation < 0.15,
            "scene {scene:?} per-step orientation change {max_orientation}"
        );
    }
}

#[test]
fn cinematic_scene_switch_from_manual_and_from_cinematic_is_seamless() {
    let universe = test_universe();
    let dt = 1.0 / 60.0;

    // Manual -> cinematic on the same body.
    let mut c = manual_camera(0, 1, 0.020);
    set_altitude(&mut c, 0.020);
    let before = c.capture_pose();
    c.start_cinematic(CinematicScene::AureliaCanyon, universe);
    assert!((c.cam_rel_planet - before.cam_rel_planet).length() < 1e-12);
    c.step(dt, universe);
    assert!(angle_between(before.cam_forward, c.cam_forward) < 0.03);
    assert!((c.cam_rel_planet - before.cam_rel_planet).length() < 0.01);
    for _ in 0..360 {
        c.step(dt, universe);
    }
    assert_eq!(c.mode, CameraMode::Cinematic);
    assert_eq!(c.cinematic_scene, CinematicScene::AureliaCanyon);

    // Mid-cinematic shortcut switch between different bodies.
    let mut d = CameraController::new();
    d.sample_cinematic_at(40.0, universe);
    let before = d.capture_pose();
    d.start_cinematic(CinematicScene::BorealisRings, universe);
    assert_eq!(d.cinematic_scene, CinematicScene::BorealisRings);
    assert!((d.cam_rel_planet - before.cam_rel_planet).length() < 1e-12);
    assert!((d.cam_forward - before.cam_forward).length() < 1e-12);
    let mut prev = d.capture_pose();
    for step in 0..300 {
        d.step(dt, universe);
        let cur = d.capture_pose();
        assert_camera_basis(&d);
        let angle = angle_between(prev.cam_rel_planet, cur.cam_rel_planet);
        let log_alt = (cur.radius().max(1e-9).ln() - prev.radius().max(1e-9).ln()).abs();
        let orientation = angle_between(prev.cam_forward, cur.cam_forward)
            .max(angle_between(prev.cam_up, cur.cam_up));
        if step == 0 {
            assert!(orientation < 0.02);
            assert!(log_alt < 0.02);
        }
        assert!(angle < 0.12, "step {step} direction jump {angle}");
        assert!(log_alt < 0.11, "step {step} log-alt jump {log_alt}");
        assert!(
            orientation < 0.15,
            "step {step} orientation jump {orientation}"
        );
        let ground = local_ground_radius(&d, universe);
        assert!(cur.radius() > ground + 0.0018);
        prev = cur;
    }
    assert_eq!((d.system_index, d.planet_index), (0, 3));
    assert_eq!(d.cinematic_scene, CinematicScene::BorealisRings);
}

#[test]
fn manual_takeover_preserves_pose_and_orientation_without_snapping() {
    let universe = test_universe();
    let cases = [
        (CinematicScene::GrandOdyssey, 40.0f64, 0usize, 1usize),
        (CinematicScene::BorealisRings, 6.0, 0, 3),
        (CinematicScene::TitanisMoonrise, 6.0, 0, 5),
        (CinematicScene::VesperaBiolum, 6.0, 1, 0),
    ];
    let dt = 1.0 / 60.0;
    for (scene, sample_time, system_index, planet_index) in cases {
        let mut c = CameraController::new();
        c.start_cinematic(scene, universe);
        c.sample_cinematic_at(sample_time, universe);
        assert_eq!(
            (c.system_index, c.planet_index),
            (system_index, planet_index)
        );
        let captured = c.capture_pose();
        c.take_manual_control();
        assert_eq!(c.mode, CameraMode::Manual);
        // Takeover itself must not mutate any rendered pose field.
        assert!((c.cam_rel_planet - captured.cam_rel_planet).length() < 1e-12);
        assert!((c.cam_forward - captured.cam_forward).length() < 1e-12);
        assert!((c.cam_up - captured.cam_up).length() < 1e-12);
        assert!((c.cam_right - captured.cam_right).length() < 1e-12);

        let mut prev = c.capture_pose();
        let mut max_orientation = 0.0_f64;
        let mut max_orientation_step = 0usize;
        let mut max_angle = 0.0_f64;
        for step in 0..90 {
            c.step(dt, universe);
            let cur = c.capture_pose();
            assert_camera_basis(&c);
            let fa = angle_between(prev.cam_forward, cur.cam_forward);
            let ua = angle_between(prev.cam_up, cur.cam_up);
            let orientation = fa.max(ua);
            if orientation > max_orientation {
                max_orientation = orientation;
                max_orientation_step = step;
            }
            let angle = angle_between(prev.cam_rel_planet, cur.cam_rel_planet);
            if step == 0 {
                assert!(
                    orientation < 0.02,
                    "manual takeover snapped orientation: {orientation}"
                );
                assert!(angle < 0.01, "manual takeover snapped position: {angle}");
            }
            max_orientation = max_orientation.max(orientation);
            max_angle = max_angle.max(angle);
            let ground = local_ground_radius(&c, universe);
            assert!(
                cur.radius() > ground + 0.0018,
                "manual takeover clipped terrain at step {step}"
            );
            prev = cur;
        }
        assert!(
            max_orientation < 0.10,
            "scene {scene:?} takeover orientation step {max_orientation} at step {max_orientation_step} (horizon {} target_h {} roll {})",
            c.horizon_pitch,
            c.target_horizon_pitch,
            c.roll
        );
        assert!(
            max_angle < 0.03,
            "scene {scene:?} takeover position step {max_angle}"
        );
        // After the handoff blend, manual controls immediately govern the camera.
        let yaw_before = c.yaw;
        c.on_pointer_drag(80.0, 0.0, false);
        for _ in 0..30 {
            c.step(dt, universe);
        }
        assert!((c.yaw - yaw_before).abs() > 1e-3);
    }
}

#[test]
fn ringed_scenes_keep_planetary_rings_in_frame() {
    let universe = test_universe();
    let aspect = 16.0 / 9.0;
    let mut c = CameraController::new();
    c.start_cinematic(CinematicScene::BorealisRings, universe);
    // Sample steady flyover after the entry blend.
    for step in 0..120 {
        c.sample_cinematic_at(6.0 + step as f64 * 0.1, universe);
        assert_eq!((c.system_index, c.planet_index), (0, 3));
        let visible = visible_ring_samples(&c, universe, 0, 3, aspect);
        assert!(
            visible >= 24,
            "BorealisRings step {step}: only {visible} ring samples fell inside the frustum"
        );
    }
    // Grand Odyssey Borealis chapter and its transfer endpoints.
    let mut odyssey = CameraController::new();
    for t in [54.5, 55.0, 58.0, 62.0, 66.0, 69.0, 69.5] {
        odyssey.sample_cinematic_at(t, universe);
        if (55.0..=69.0).contains(&t) {
            assert_eq!((odyssey.system_index, odyssey.planet_index), (0, 3));
            let visible = visible_ring_samples(&odyssey, universe, 0, 3, aspect);
            assert!(
                visible >= 24,
                "GrandOdyssey t={t}: only {visible} ring samples in frustum"
            );
        }
    }
}

#[test]
fn moonrise_scenes_keep_hyperion_in_frame() {
    let universe = test_universe();
    let system = &universe.systems[0];
    let aspect = 16.0 / 9.0;
    let check_framed = |c: &CameraController, label: &str| {
        let visual_positions = scale::visual_body_positions_au(system, c.sim_time);
        let sample = ScaleSample::derive(
            system.planets[5].radius_km,
            visual_positions[5],
            system.galaxy_pos_ly,
            c.cam_rel_planet,
        );
        let to_hyperion = visual_positions[4] - sample.cam_pos_au;
        let dir = to_hyperion.normalize_or_zero();
        let forward_dot = c.cam_forward.dot(dir);
        assert!(
            forward_dot > 0.75,
            "{label}: Hyperion should be near screen center, forward dot {forward_dot}"
        );
        assert!(
            direction_in_frustum(c, dir, aspect),
            "{label}: Hyperion center left the camera frustum"
        );
        // At least one limb/sky point of the ringed giant also stays in frame.
        assert!(
            direction_in_frustum(
                c,
                (visual_positions[4] - sample.cam_pos_au
                    + scale::planet_visual_radius_au(system.planets[4].radius_km) * DVec3::Y)
                    .normalize_or_zero(),
                aspect
            ) || direction_in_frustum(
                c,
                (visual_positions[4]
                    - sample.cam_pos_au
                    - scale::planet_visual_radius_au(system.planets[4].radius_km) * DVec3::Y)
                    .normalize_or_zero(),
                aspect
            ),
            "{label}: no part of Hyperion's visual disk stayed in frame"
        );
    };

    let mut c = CameraController::new();
    c.start_cinematic(CinematicScene::TitanisMoonrise, universe);
    for step in 0..120 {
        c.sample_cinematic_at(6.0 + step as f64 * 0.1, universe);
        assert_eq!((c.system_index, c.planet_index), (0, 5));
        check_framed(&c, &format!("TitanisMoonrise step {step}"));
    }
    let mut odyssey = CameraController::new();
    for t in [93.0, 94.0, 97.0, 100.0, 103.0, 105.0] {
        odyssey.sample_cinematic_at(t, universe);
        assert_eq!((odyssey.system_index, odyssey.planet_index), (0, 5));
        check_framed(&odyssey, &format!("GrandOdyssey t={t}"));
    }
}

#[test]
fn scene_entry_and_manual_takeover_blends_are_frame_rate_independent() {
    let universe = test_universe();
    // Cross-body cinematic entry at 30 Hz vs 120 Hz.
    for scene in [CinematicScene::BorealisRings, CinematicScene::GrandOdyssey] {
        let make = || {
            let mut c = manual_camera(0, 2, 0.09);
            c.sim_time = 17.0;
            set_altitude(&mut c, 0.09);
            c.start_cinematic(scene, universe);
            c
        };
        let mut coarse = make();
        let mut fine = make();
        for _ in 0..150 {
            coarse.step(1.0 / 30.0, universe);
        }
        for _ in 0..600 {
            fine.step(1.0 / 120.0, universe);
        }
        assert_eq!(coarse.system_index, fine.system_index);
        assert_eq!(coarse.planet_index, fine.planet_index);
        assert!(
            (coarse.cam_rel_planet - fine.cam_rel_planet).length() < 1e-5,
            "scene {scene:?} entry position diverged across frame rates"
        );
        assert!(angle_between(coarse.cam_forward, fine.cam_forward) < 1e-5);
        assert!(angle_between(coarse.cam_up, fine.cam_up) < 1e-5);
    }

    // Manual takeover blend at 30 Hz vs 120 Hz.
    let make_manual = || {
        let mut c = CameraController::new();
        c.start_cinematic(CinematicScene::BorealisRings, universe);
        c.sample_cinematic_at(6.0, universe);
        c.take_manual_control();
        c
    };
    let mut coarse = make_manual();
    let mut fine = make_manual();
    for _ in 0..15 {
        coarse.step(1.0 / 30.0, universe);
    }
    for _ in 0..60 {
        fine.step(1.0 / 120.0, universe);
    }
    assert_eq!(coarse.mode, CameraMode::Manual);
    assert_eq!(fine.mode, CameraMode::Manual);
    assert!(
        (coarse.cam_rel_planet - fine.cam_rel_planet).length() < 1e-5,
        "manual takeover position diverged across frame rates"
    );
    assert!(angle_between(coarse.cam_forward, fine.cam_forward) < 1e-5);
    assert!(angle_between(coarse.cam_up, fine.cam_up) < 1e-5);
}
