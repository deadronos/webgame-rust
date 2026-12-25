//! Cinematic scene director and deterministic choreography sampling.
//!
//! Every cinematic pose is a pure function of `(scene, director_time, sim_time)` so stepping at
//! different frame rates produces identical poses. Entries from manual/warp/other scenes use a
//! short deterministic blend from the captured current pose, and Grand Odyssey chapter switches
//! use bounded high-altitude transfer arcs with an explicit loop transition back to the opening
//! galaxy pose.

use glam::DVec3;

use crate::content::scenes::CinematicScene;
use crate::sim::math::smoothstep;
use crate::sim::scale;
use crate::sim::terrain::surface_radius_norm;
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::{GALAXY_STAR_COUNT, GalaxyUniverse};

use super::clearance::spherical_dir;
use super::{CameraController, CameraMode, LocalPose, interpolate_pose, spherical_pose};

/// Grand Odyssey act boundaries (seconds within the 126 s cycle).
pub(super) const GO_GALAXY_END: f64 = 9.0;
pub(super) const GO_APPROACH_END: f64 = 20.0;
pub(super) const GO_DIVE_SECONDS: f64 = 9.0;
pub(super) const GO_AURELIA_FLYOVER_END: f64 = 49.0;
pub(super) const GO_BOREALIS_START: f64 = 55.0;
pub(super) const GO_BOREALIS_END: f64 = 69.0;
pub(super) const GO_PYROS_START: f64 = 75.0;
pub(super) const GO_PYROS_END: f64 = 87.0;
pub(super) const GO_TITANIS_START: f64 = 93.0;
pub(super) const GO_TITANIS_END: f64 = 105.0;
pub(super) const GO_VESPERA_START: f64 = 111.0;
pub(super) const GO_LOOP_START: f64 = 118.0;
/// Minimum terrain clearance kept while blending between poses (radii above local ground).
const TRANSITION_CLEARANCE_FLOOR: f64 = 0.0025;

#[derive(Clone, Copy, Debug)]
pub(super) struct CinematicEntry {
    from_pose: LocalPose,
    from_system: usize,
    from_planet: usize,
    same_body: bool,
    duration: f64,
}

#[derive(Clone, Debug)]
struct ScenePose {
    system_index: usize,
    planet_index: usize,
    caption: String,
    pose: LocalPose,
}

impl CameraController {
    pub fn start_cinematic(&mut self, scene: CinematicScene, universe: &GalaxyUniverse) {
        let from_pose = self.capture_pose();
        let from_system = self.system_index;
        let from_planet = self.planet_index;
        let base = evaluate_scene(scene, 0.0, self.sim_time, universe);
        if self.reduce_motion {
            // Reduced motion skips the continuous flyover and its entry transfer: land directly
            // on the scene's exact opening composition, then use the normal deterministic manual
            // handoff blend to settle into a calm, input-ready manual pose (with auto-horizon
            // tilt disabled while reduced motion is active).
            self.mode = CameraMode::Cinematic;
            self.warp = None;
            self.manual_blend = None;
            self.cinematic_scene = scene;
            self.cinematic_time = 0.0;
            self.cinematic_caption = base.caption.clone();
            self.cinematic_entry = None;
            self.system_index = base.system_index;
            self.planet_index = base.planet_index;
            self.set_cinematic_pose(base.pose);
            self.take_manual_control();
            return;
        }
        let same_body = base.system_index == from_system && base.planet_index == from_planet;
        let from_log = (1.0 + (from_pose.radius() - 1.0).max(0.0)).ln();
        let dest_log = (1.0 + (base.pose.radius() - 1.0).max(0.0)).ln();
        let span = (from_log - dest_log).abs();
        let duration = if same_body {
            (1.1 + 0.20 * span).clamp(1.1, 3.5)
        } else {
            let transfer_log = (1.0 + scale::CINEMATIC_ENTRY_TRANSFER_ALT_RADII).ln();
            let peak = transfer_log.max(from_log).max(dest_log);
            let travel = (peak - from_log.min(dest_log)).max(span);
            (2.2 + 0.28 * travel).clamp(2.2, 4.7)
        };
        self.mode = CameraMode::Cinematic;
        self.warp = None;
        self.manual_blend = None;
        self.reset_velocity_estimator();
        self.cinematic_scene = scene;
        self.cinematic_time = 0.0;
        self.cinematic_caption = scene.label().to_string();
        self.cinematic_entry = Some(CinematicEntry {
            from_pose,
            from_system,
            from_planet,
            same_body,
            duration,
        });
    }
    pub(super) fn update_cinematic(&mut self, dt: f64, universe: &GalaxyUniverse) {
        self.sample_cinematic_at(self.cinematic_time + dt, universe);
    }
    /// Deterministically sample the active cinematic scene at director time `time` (seconds).
    ///
    /// The pose is a pure function of `(scene, time, world sim_time)` plus the deterministic
    /// entry transition captured by [`Self::start_cinematic`] — no frame-history state or
    /// delta-dependent filters — so different frame rates/substep divisions produce the same
    /// pose for the same elapsed director time. Useful for deterministic tests and replay
    /// verification.
    pub fn sample_cinematic_at(&mut self, time: f64, universe: &GalaxyUniverse) {
        self.cinematic_time = time;
        self.sample_cinematic_pose(universe);
    }
    fn sample_cinematic_pose(&mut self, universe: &GalaxyUniverse) {
        let base = evaluate_scene(
            self.cinematic_scene,
            self.cinematic_time,
            self.sim_time,
            universe,
        );
        if let Some(entry) = self.cinematic_entry {
            let progress = (self.cinematic_time / entry.duration.max(1e-9)).clamp(0.0, 1.0);
            if progress <= 0.0 {
                self.system_index = entry.from_system;
                self.planet_index = entry.from_planet;
                self.set_cinematic_pose(entry.from_pose);
            } else if progress >= 1.0 {
                self.system_index = base.system_index;
                self.planet_index = base.planet_index;
                self.set_cinematic_pose(base.pose);
            } else if entry.same_body {
                let pose = clamp_pose_clearance(
                    interpolate_pose(entry.from_pose, base.pose, progress, None),
                    universe,
                    self.sim_time,
                    base.system_index,
                    base.planet_index,
                    TRANSITION_CLEARANCE_FLOOR,
                );
                self.system_index = base.system_index;
                self.planet_index = base.planet_index;
                self.set_cinematic_pose(pose);
            } else {
                let dest_active = progress >= 0.5;
                let (system_index, planet_index) = if dest_active {
                    (base.system_index, base.planet_index)
                } else {
                    (entry.from_system, entry.from_planet)
                };
                let pose = clamp_pose_clearance(
                    interpolate_pose(
                        entry.from_pose,
                        base.pose,
                        progress,
                        Some(scale::CINEMATIC_ENTRY_TRANSFER_ALT_RADII),
                    ),
                    universe,
                    self.sim_time,
                    system_index,
                    planet_index,
                    TRANSITION_CLEARANCE_FLOOR,
                );
                self.system_index = system_index;
                self.planet_index = planet_index;
                self.set_cinematic_pose(pose);
            }
        } else {
            self.system_index = base.system_index;
            self.planet_index = base.planet_index;
            self.set_cinematic_pose(base.pose);
        }
        self.cinematic_caption = base.caption;
    }
}

/// Pure opening pose of Grand Odyssey (galaxy sweep at t = 0); needs no universe sample.
pub(super) fn grand_odyssey_start_pose() -> LocalPose {
    galaxy_sweep_pose(0.0)
}

fn galaxy_sweep_pose(t: f64) -> LocalPose {
    let u = smoothstep(0.0, 1.0, (t / GO_GALAXY_END).clamp(0.0, 1.0));
    let alt = (scale::GRAND_ODYSSEY_GALAXY_HIGH_ALT_RADII.ln() * (1.0 - u)
        + scale::GRAND_ODYSSEY_GALAXY_LOW_ALT_RADII.ln() * u)
        .exp();
    let yaw = 0.4 + u * 0.55;
    let pitch = 0.62 - u * 0.12;
    spherical_pose(spherical_dir(yaw, pitch), 1.0 + alt, 0.0, 0.0)
}

fn galaxy_panorama_pose(t: f64) -> LocalPose {
    let alt = scale::GALAXY_PANORAMA_BASE_ALT_RADII
        + (t * 0.12).sin() * scale::GALAXY_PANORAMA_SWING_ALT_RADII;
    let yaw = t * 0.065 + 0.5;
    let pitch = 0.52 + (t * 0.18).sin() * 0.22;
    let dir = spherical_dir(yaw, pitch);
    spherical_pose(dir, 1.0 + alt, 0.0, 0.0)
}

fn evaluate_scene(
    scene: CinematicScene,
    time: f64,
    sim_time: f64,
    universe: &GalaxyUniverse,
) -> ScenePose {
    match scene {
        CinematicScene::GrandOdyssey => grand_odyssey_pose(universe, sim_time, time),
        CinematicScene::AureliaCanyon => ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: "Aurelia Prime · Skimming sunlit Alpine ridges & coastal fjords".into(),
            pose: surface_flyover_pose(
                universe, sim_time, 0, 1, time, 0.0052, 0.16, 0.016, 0.032, -0.15,
            ),
        },
        CinematicScene::BorealisRings => ScenePose {
            system_index: 0,
            planet_index: 3,
            caption: "Borealis IX · Gliding over sapphire ice ridges beneath planetary rings"
                .into(),
            pose: ringed_flyover_pose(universe, sim_time, 0, 3, time),
        },
        CinematicScene::PyrosMagma => ScenePose {
            system_index: 0,
            planet_index: 0,
            caption: "Pyros IV · Banking through volcanic ash over glowing magma fissures".into(),
            pose: surface_flyover_pose(
                universe, sim_time, 0, 0, time, 0.0055, 0.06, 0.017, 0.035, -0.17,
            ),
        },
        CinematicScene::TitanisMoonrise => ScenePose {
            system_index: 0,
            planet_index: 5,
            caption: "Titanis · Cratered horizon skim with giant ringed Hyperion towering overhead"
                .into(),
            pose: moonrise_flyover_pose(universe, sim_time, 0, 5, time),
        },
        CinematicScene::VesperaBiolum => ScenePose {
            system_index: 1,
            planet_index: 0,
            caption: "Vespera II · Crossing the violet dusk terminator into glowing bio-valleys"
                .into(),
            pose: surface_flyover_pose(
                universe, sim_time, 1, 0, time, 0.0054, -0.05, 0.016, 0.030, -0.15,
            ),
        },
        CinematicScene::GalaxyPanorama => ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: format!(
                "Barred Spiral Galaxy · {GALAXY_STAR_COUNT} procedural stars & ionized H-II star-forming arms"
            ),
            pose: galaxy_panorama_pose(time),
        },
    }
}

fn gal_odyssey_aurelia_caption(cycle: f64) -> &'static str {
    if cycle < GO_DIVE_SECONDS + GO_APPROACH_END {
        "Aurelia Prime · Piercing upper atmosphere & descending through cloud deck"
    } else {
        "Aurelia Prime · Low-altitude sunset ridge & archipelago flyover"
    }
}

fn borealis_caption() -> &'static str {
    "Borealis IX · Skimming fractured sapphire glaciers under icy rings"
}

fn pyros_caption() -> &'static str {
    "Pyros IV · Banking across glowing molten lava calderas & obsidian peaks"
}

fn titanis_caption() -> &'static str {
    "Titanis · Horizon moonrise with giant ringed Hyperion filling the sky"
}

fn vespera_caption() -> &'static str {
    "Cygnus Vela / Vespera II · Twilight glide over bioluminescent alien canyons"
}

/// Choreographed flagship sequence with bounded transfer arcs at every chapter cut and a loop
/// transition that lands exactly on the opening galaxy pose at `cycle == 0`:
/// 0–9s galaxy sweep -> 9–20s approach -> 20–29s dive -> 29–49s Aurelia flyover ->
/// 49–55s transfer -> 55–69s Borealis -> 69–75s transfer -> 75–87s Pyros ->
/// 87–93s transfer -> 93–105s Titanis -> 105–111s transfer -> 111–118s Vespera ->
/// 118–126s galaxy loop transition -> 0s galaxy sweep.
fn grand_odyssey_pose(universe: &GalaxyUniverse, sim_time: f64, t_total: f64) -> ScenePose {
    let cycle = t_total.rem_euclid(scale::GRAND_ODYSSEY_CYCLE_SECONDS);
    if cycle < GO_GALAXY_END {
        ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: "Grand Odyssey · Sweeping across the Spiral Galaxy".into(),
            pose: galaxy_sweep_pose(cycle),
        }
    } else if cycle < GO_APPROACH_END {
        let progress =
            ((cycle - GO_GALAXY_END) / (GO_APPROACH_END - GO_GALAXY_END)).clamp(0.0, 1.0);
        let alpha = smoothstep(0.0, 1.0, progress);
        let source = galaxy_sweep_pose(cycle);
        let target = aurelia_surface_pose(universe, sim_time, 0.0);
        let pose = clamp_pose_clearance(
            interpolate_pose(source, target, progress, None),
            universe,
            sim_time,
            0,
            1,
            TRANSITION_CLEARANCE_FLOOR,
        );
        let caption = if alpha < 0.5 {
            "Approaching Orion Spur · Entering Helios Prime star system"
        } else {
            "Helios Prime · Closing on Aurelia Prime orbital horizon"
        };
        ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: caption.into(),
            pose,
        }
    } else if cycle < GO_AURELIA_FLYOVER_END {
        let s = cycle - GO_APPROACH_END;
        ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: gal_odyssey_aurelia_caption(cycle).into(),
            pose: aurelia_surface_pose(universe, sim_time, s),
        }
    } else if cycle < GO_BOREALIS_START {
        let src = ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: gal_odyssey_aurelia_caption(cycle).into(),
            pose: aurelia_surface_pose(universe, sim_time, cycle - GO_APPROACH_END),
        };
        let dst = ScenePose {
            system_index: 0,
            planet_index: 3,
            caption: borealis_caption().into(),
            pose: ringed_flyover_pose(universe, sim_time, 0, 3, cycle - GO_BOREALIS_START),
        };
        transition_between(
            universe,
            sim_time,
            cycle,
            GO_AURELIA_FLYOVER_END,
            GO_BOREALIS_START,
            src,
            dst,
            Some(scale::GRAND_ODYSSEY_TRANSFER_ALT_RADII),
        )
    } else if cycle < GO_BOREALIS_END {
        ScenePose {
            system_index: 0,
            planet_index: 3,
            caption: borealis_caption().into(),
            pose: ringed_flyover_pose(universe, sim_time, 0, 3, cycle - GO_BOREALIS_START),
        }
    } else if cycle < GO_PYROS_START {
        let src = ScenePose {
            system_index: 0,
            planet_index: 3,
            caption: borealis_caption().into(),
            pose: ringed_flyover_pose(universe, sim_time, 0, 3, cycle - GO_BOREALIS_START),
        };
        let dst = ScenePose {
            system_index: 0,
            planet_index: 0,
            caption: pyros_caption().into(),
            pose: pyros_pose(universe, sim_time, cycle - GO_PYROS_START),
        };
        transition_between(
            universe,
            sim_time,
            cycle,
            GO_BOREALIS_END,
            GO_PYROS_START,
            src,
            dst,
            Some(scale::GRAND_ODYSSEY_TRANSFER_ALT_RADII),
        )
    } else if cycle < GO_PYROS_END {
        ScenePose {
            system_index: 0,
            planet_index: 0,
            caption: pyros_caption().into(),
            pose: pyros_pose(universe, sim_time, cycle - GO_PYROS_START),
        }
    } else if cycle < GO_TITANIS_START {
        let src = ScenePose {
            system_index: 0,
            planet_index: 0,
            caption: pyros_caption().into(),
            pose: pyros_pose(universe, sim_time, cycle - GO_PYROS_START),
        };
        let dst = ScenePose {
            system_index: 0,
            planet_index: 5,
            caption: titanis_caption().into(),
            pose: moonrise_flyover_pose(universe, sim_time, 0, 5, cycle - GO_TITANIS_START),
        };
        transition_between(
            universe,
            sim_time,
            cycle,
            GO_PYROS_END,
            GO_TITANIS_START,
            src,
            dst,
            Some(scale::GRAND_ODYSSEY_TRANSFER_ALT_RADII),
        )
    } else if cycle < GO_TITANIS_END {
        ScenePose {
            system_index: 0,
            planet_index: 5,
            caption: titanis_caption().into(),
            pose: moonrise_flyover_pose(universe, sim_time, 0, 5, cycle - GO_TITANIS_START),
        }
    } else if cycle < GO_VESPERA_START {
        let src = ScenePose {
            system_index: 0,
            planet_index: 5,
            caption: titanis_caption().into(),
            pose: moonrise_flyover_pose(universe, sim_time, 0, 5, cycle - GO_TITANIS_START),
        };
        let dst = ScenePose {
            system_index: 1,
            planet_index: 0,
            caption: vespera_caption().into(),
            pose: vespera_pose(universe, sim_time, cycle - GO_VESPERA_START),
        };
        transition_between(
            universe,
            sim_time,
            cycle,
            GO_TITANIS_END,
            GO_VESPERA_START,
            src,
            dst,
            Some(scale::GRAND_ODYSSEY_TRANSFER_ALT_RADII),
        )
    } else if cycle < GO_LOOP_START {
        ScenePose {
            system_index: 1,
            planet_index: 0,
            caption: vespera_caption().into(),
            pose: vespera_pose(universe, sim_time, cycle - GO_VESPERA_START),
        }
    } else {
        let src = ScenePose {
            system_index: 1,
            planet_index: 0,
            caption: vespera_caption().into(),
            pose: vespera_pose(universe, sim_time, cycle - GO_VESPERA_START),
        };
        let dst = ScenePose {
            system_index: 0,
            planet_index: 1,
            caption: "Grand Odyssey · Sweeping across the Spiral Galaxy".into(),
            pose: galaxy_sweep_pose(cycle - scale::GRAND_ODYSSEY_CYCLE_SECONDS),
        };
        transition_between(
            universe,
            sim_time,
            cycle,
            GO_LOOP_START,
            scale::GRAND_ODYSSEY_CYCLE_SECONDS,
            src,
            dst,
            Some(scale::GRAND_ODYSSEY_TRANSFER_ALT_RADII),
        )
    }
}

fn pyros_pose(universe: &GalaxyUniverse, sim_time: f64, t: f64) -> LocalPose {
    surface_flyover_pose(
        universe, sim_time, 0, 0, t, 0.0055, 0.06, 0.017, 0.035, -0.17,
    )
}

fn vespera_pose(universe: &GalaxyUniverse, sim_time: f64, t: f64) -> LocalPose {
    surface_flyover_pose(
        universe, sim_time, 1, 0, t, 0.0054, -0.05, 0.016, 0.030, -0.15,
    )
}

fn clamp_pose_clearance(
    mut pose: LocalPose,
    universe: &GalaxyUniverse,
    sim_time: f64,
    system_index: usize,
    planet_index: usize,
    min_floor_clearance: f64,
) -> LocalPose {
    let planet = &universe.systems[system_index].planets[planet_index];
    let dir = pose.direction();
    if dir.length_squared() < 0.5 {
        return pose;
    }
    let rot_d = planet_rotation_mat3_d(planet, sim_time);
    let ground_r = surface_radius_norm(planet, rot_d.transpose() * dir);
    let min_radius = ground_r + min_floor_clearance;
    if pose.radius() < min_radius {
        pose.cam_rel_planet = dir * min_radius;
    }
    pose
}

#[allow(clippy::too_many_arguments)]
fn transition_between(
    universe: &GalaxyUniverse,
    sim_time: f64,
    t: f64,
    start: f64,
    end: f64,
    src: ScenePose,
    dst: ScenePose,
    arc_peak_alt_radii: Option<f64>,
) -> ScenePose {
    let progress = ((t - start) / (end - start)).clamp(0.0, 1.0);
    let dest_active = progress >= 0.5;
    let (system_index, planet_index) = if dest_active {
        (dst.system_index, dst.planet_index)
    } else {
        (src.system_index, src.planet_index)
    };
    let mut pose = interpolate_pose(src.pose, dst.pose, progress, arc_peak_alt_radii);
    if progress > 0.0 && progress < 1.0 {
        pose = clamp_pose_clearance(
            pose,
            universe,
            sim_time,
            system_index,
            planet_index,
            TRANSITION_CLEARANCE_FLOOR,
        );
    }
    let caption = if dest_active {
        dst.caption
    } else {
        src.caption
    };
    ScenePose {
        system_index,
        planet_index,
        caption,
        pose,
    }
}

fn stabilized_pose(
    dir_now: DVec3,
    raw_ground_r: f64,
    desired_r: f64,
    desired_forward: DVec3,
    desired_up: DVec3,
    min_floor_clearance: f64,
) -> LocalPose {
    let radius = desired_r.max(raw_ground_r + min_floor_clearance);
    let mut forward = desired_forward.normalize_or_zero();
    if forward.length_squared() < 0.5 {
        forward = dir_now;
    }
    let mut right = forward.cross(desired_up).normalize_or_zero();
    if right.length_squared() < 0.5 {
        let fallback_up = if dir_now.y.abs() > 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        right = forward.cross(fallback_up).normalize_or_zero();
    }
    let up = right.cross(forward).normalize_or_zero();
    LocalPose {
        cam_rel_planet: dir_now * radius,
        cam_forward: forward,
        cam_up: up,
        cam_right: forward.cross(up).normalize_or_zero(),
    }
}

/// Stabilized, horizon-locked cinematic flyover tracking along the golden terminator.
#[allow(clippy::too_many_arguments)]
fn surface_flyover_pose(
    universe: &GalaxyUniverse,
    sim_time: f64,
    system_index: usize,
    planet_index: usize,
    t: f64,
    clearance: f64,
    sun_bias: f64,
    angular_speed: f64,
    bank_amp: f64,
    pitch_down_rad: f64,
) -> LocalPose {
    let sys = &universe.systems[system_index];
    let planet = &sys.planets[planet_index];
    let p_pos = sys.body_position_au(planet_index, sim_time);
    let sun_world = (-p_pos).normalize_or_zero();
    let rot_d = planet_rotation_mat3_d(planet, sim_time);

    let ref_up = if sun_world.y.abs() > 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let e1 = sun_world.cross(ref_up).normalize();
    let e2 = e1.cross(sun_world).normalize();

    let track_dir = |s: f64| -> DVec3 {
        let theta = s * angular_speed + 0.85;
        let meander = (s * 0.14).sin() * 0.06;
        (e1 * theta.cos() + e2 * theta.sin() + sun_world * (sun_bias + meander)).normalize()
    };

    let dir_now = track_dir(t);
    let dir_ahead = track_dir(t + 1.5);

    // Sample a 7-point wide corridor along the flight path so the ridge-clearance envelope is
    // smooth and clearance-safe across the whole flyover.
    let local_now = rot_d.transpose() * dir_now;
    let r_now = surface_radius_norm(planet, local_now);
    let mut envelope_r = r_now;
    for step_idx in 1..=6 {
        let probe = track_dir(t + (step_idx as f64) * 0.45);
        let r_probe = surface_radius_norm(planet, rot_d.transpose() * probe);
        envelope_r = envelope_r.max(r_probe);
    }
    let desired_r = envelope_r + clearance;

    let up_radial = dir_now;
    let tangent = (dir_ahead - up_radial * dir_ahead.dot(up_radial)).normalize();
    let desired_forward =
        (tangent * pitch_down_rad.cos() + up_radial * pitch_down_rad.sin()).normalize();

    let right_base = desired_forward.cross(up_radial).normalize();
    let up_base = right_base.cross(desired_forward).normalize();
    let bank = (t * 0.14).cos() * bank_amp;
    let desired_up = (up_base * bank.cos() + right_base * bank.sin()).normalize();

    stabilized_pose(
        dir_now,
        r_now,
        desired_r,
        desired_forward,
        desired_up,
        clearance * 0.55,
    )
}

/// Unified Aurelia chapter: atmospheric dive (0–9 s) blends seamlessly into the sunset
/// flyover (9 s onward) using the same track and terrain-clearance envelope.
fn aurelia_surface_pose(universe: &GalaxyUniverse, sim_time: f64, s: f64) -> LocalPose {
    let sys = &universe.systems[0];
    let planet = &sys.planets[1];
    let p_pos = sys.body_position_au(1, sim_time);
    let sun_world = (-p_pos).normalize_or_zero();
    let rot_d = planet_rotation_mat3_d(planet, sim_time);

    let ref_up = if sun_world.y.abs() > 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let e1 = sun_world.cross(ref_up).normalize();
    let e2 = e1.cross(sun_world).normalize();

    let track_dir = |sample: f64| -> DVec3 {
        let theta = sample * 0.016 + 0.85;
        let meander = (sample * 0.14).sin() * 0.06;
        (e1 * theta.cos() + e2 * theta.sin() + sun_world * (0.16 + meander)).normalize()
    };

    let dir_now = track_dir(s);
    let dir_ahead = track_dir(s + 1.5);
    let r_now = surface_radius_norm(planet, rot_d.transpose() * dir_now);
    let mut envelope_r = r_now;
    for step_idx in 1..=6 {
        let probe = track_dir(s + (step_idx as f64) * 0.45);
        let r_probe = surface_radius_norm(planet, rot_d.transpose() * probe);
        envelope_r = envelope_r.max(r_probe);
    }
    let clearance = 0.0052;
    let surface_r = envelope_r + clearance;
    let u = smoothstep(0.0, 1.0, (s / GO_DIVE_SECONDS).clamp(0.0, 1.0));
    let orbit_r = r_now + scale::GRAND_ODYSSEY_ORBIT_ALT_RADII;
    let desired_r = if u <= 0.0 {
        orbit_r
    } else if u >= 1.0 {
        surface_r
    } else {
        (orbit_r.ln() * (1.0 - u) + surface_r.ln() * u).exp()
    };

    let up_radial = dir_now;
    let tangent = (dir_ahead - up_radial * dir_ahead.dot(up_radial)).normalize();
    let pitch_down = -0.15_f64;
    let flyover_fwd = (tangent * pitch_down.cos() + up_radial * pitch_down.sin()).normalize();
    let look_horizon = smoothstep(0.25, 0.95, u);
    let orbital_fwd = -up_radial;
    let desired_forward =
        (orbital_fwd * (1.0 - look_horizon) + flyover_fwd * look_horizon).normalize();
    let up_hint = if look_horizon < 0.2 {
        DVec3::Y
    } else {
        (DVec3::Y * (1.0 - look_horizon) + up_radial * look_horizon).normalize()
    };
    let right_base = desired_forward.cross(up_hint).normalize_or_zero();
    let up_base = right_base.cross(desired_forward).normalize_or_zero();
    let bank = (s * 0.14).cos() * 0.032 * look_horizon;
    let desired_up = (up_base * bank.cos() + right_base * bank.sin()).normalize();

    stabilized_pose(
        dir_now,
        r_now,
        desired_r,
        desired_forward,
        desired_up,
        clearance * 0.55,
    )
}

/// Dedicated flyover for ringed worlds (such as Borealis IX): flies smoothly at mid-latitude
/// gazing toward the equatorial plane so the sunlit ice rings arch across the sky above the
/// glaciers.
fn ringed_flyover_pose(
    universe: &GalaxyUniverse,
    sim_time: f64,
    system_index: usize,
    planet_index: usize,
    t: f64,
) -> LocalPose {
    let sys = &universe.systems[system_index];
    let planet = &sys.planets[planet_index];
    let rot_d = planet_rotation_mat3_d(planet, sim_time);

    let local_track = |s: f64| -> DVec3 {
        let lon = s * 0.018 + 1.1;
        let lat = 0.54 + (s * 0.12).sin() * 0.04;
        DVec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()).normalize()
    };

    let local_now = local_track(t);
    let r_now = surface_radius_norm(planet, local_now);
    let mut envelope_r = r_now;
    for step_idx in 1..=6 {
        let r_probe = surface_radius_norm(planet, local_track(t + (step_idx as f64) * 0.45));
        envelope_r = envelope_r.max(r_probe);
    }
    let clearance = 0.0052;
    let desired_r = envelope_r + clearance;

    let lon_ahead = t * 0.018 + 1.1 + 0.08;
    let lat_ahead: f64 = 0.34;
    let local_ahead = DVec3::new(
        lat_ahead.cos() * lon_ahead.cos(),
        lat_ahead.sin(),
        lat_ahead.cos() * lon_ahead.sin(),
    )
    .normalize();

    let dir_now = (rot_d * local_now).normalize();
    let dir_ahead = (rot_d * local_ahead).normalize();
    let tangent = (dir_ahead - dir_now * dir_ahead.dot(dir_now)).normalize();
    let pitch_rad = -0.04_f64;
    let desired_forward = (tangent * pitch_rad.cos() + dir_now * pitch_rad.sin()).normalize();

    let right_base = desired_forward.cross(dir_now).normalize();
    let up_base = right_base.cross(desired_forward).normalize();
    let bank = (t * 0.12).cos() * 0.028;
    let desired_up = (up_base * bank.cos() + right_base * bank.sin()).normalize();

    stabilized_pose(
        dir_now,
        r_now,
        desired_r,
        desired_forward,
        desired_up,
        clearance * 0.55,
    )
}

/// Special scene on moon Titanis: skims the cratered horizon while keeping giant ringed
/// Hyperion framed in the sky.
fn moonrise_flyover_pose(
    universe: &GalaxyUniverse,
    sim_time: f64,
    system_index: usize,
    planet_index: usize,
    t: f64,
) -> LocalPose {
    let sys = &universe.systems[system_index];
    let moon = &sys.planets[planet_index];
    let moon_pos = scale::visual_body_position_au(sys, planet_index, sim_time);
    let parent_pos = moon
        .parent_index
        .map(|idx| scale::visual_body_position_au(sys, idx, sim_time))
        .unwrap_or(DVec3::ZERO);

    let to_giant = (parent_pos - moon_pos).normalize_or_zero();
    let ref_up = if to_giant.y.abs() > 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let side = to_giant.cross(ref_up).normalize();
    let up_plane = side.cross(to_giant).normalize();

    let sweep = (t * 0.045).sin() * 0.24;
    let limb_dir = (up_plane * 0.92 + side * sweep - to_giant * 0.28).normalize();
    let rot_d = planet_rotation_mat3_d(moon, sim_time);
    let r_ground = surface_radius_norm(moon, rot_d.transpose() * limb_dir);
    let desired_r = r_ground + 0.014;

    let desired_forward = (to_giant * 0.94 + up_plane * 0.12 + side * (sweep * 0.18)).normalize();
    let right = desired_forward.cross(limb_dir).normalize();
    let desired_up = right.cross(desired_forward).normalize();

    stabilized_pose(
        limb_dir,
        r_ground,
        desired_r,
        desired_forward,
        desired_up,
        0.008,
    )
}
