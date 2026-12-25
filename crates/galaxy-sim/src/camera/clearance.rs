//! Terrain clearance policy and spherical orbit direction helpers.

use glam::DVec3;

use crate::sim::terrain::surface_radius_norm;
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::{PlanetArchetype, PlanetDef};

pub(super) fn spherical_dir(yaw: f64, pitch: f64) -> DVec3 {
    let cp = pitch.cos();
    DVec3::new(cp * yaw.cos(), pitch.sin(), cp * yaw.sin()).normalize()
}

pub(super) fn compute_min_clearance(planet: &PlanetDef, sim_time: f64, world_dir: DVec3) -> f64 {
    if planet.archetype == PlanetArchetype::GasGiant {
        return 0.25;
    }
    let rot_d = planet_rotation_mat3_d(planet, sim_time);
    let ground_r = surface_radius_norm(planet, rot_d.transpose() * world_dir);
    (ground_r - 1.0) + 0.0038
}
