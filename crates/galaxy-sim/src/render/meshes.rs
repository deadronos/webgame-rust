//! CPU mesh builders and WebGL2 static mesh uploads for sky/galaxy/system geometry.

use web_sys::WebGl2RenderingContext as Gl;

use super::gl::{self, Mesh};
use crate::sim::scale;
use crate::sim::universe::{GalaxyNebula, GalaxyStar, GalaxyUniverse};

pub(super) const ORBIT_PATH_SAMPLES: usize = 160;

#[derive(Clone, Copy, Debug)]
pub(super) struct OrbitPathRange {
    pub(super) first: i32,
    pub(super) count: i32,
}

pub(super) fn upload_stars(gl: &Gl, stars: &[GalaxyStar]) -> Result<Mesh, String> {
    let mut data = Vec::with_capacity(stars.len() * gl::STAR_LAYOUT.floats_per_vertex);
    for s in stars {
        data.extend_from_slice(&s.pos_ly);
        data.extend_from_slice(&s.color);
        data.push(s.size);
        data.push(s.brightness);
    }
    Mesh::upload(gl, &data, &gl::STAR_LAYOUT, None, "stars")
}

pub(super) fn upload_nebulae(gl: &Gl, nebulae: &[GalaxyNebula]) -> Result<Mesh, String> {
    let mut data = Vec::with_capacity(nebulae.len() * gl::NEBULA_LAYOUT.floats_per_vertex);
    for n in nebulae {
        data.extend_from_slice(&n.pos_ly);
        data.extend_from_slice(&n.color);
        data.push(n.radius_ly);
        data.push(n.opacity);
        data.push(n.seed);
    }
    Mesh::upload(gl, &data, &gl::NEBULA_LAYOUT, None, "nebulae")
}

pub(super) fn build_uv_sphere(gl: &Gl, segs: usize, rings: usize) -> Result<Mesh, String> {
    let mut verts: Vec<f32> = Vec::with_capacity((segs + 1) * (rings + 1) * 6);
    let mut indices: Vec<u16> = Vec::with_capacity(segs * rings * 6);

    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let sp = phi.sin();
        let cp = phi.cos();
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * std::f32::consts::TAU;
            let x = sp * theta.cos();
            let y = cp;
            let z = sp * theta.sin();
            verts.extend_from_slice(&[x, y, z, x, y, z]);
        }
    }

    let stride = segs + 1;
    for r in 0..rings {
        for s in 0..segs {
            let i0 = (r * stride + s) as u16;
            let i1 = i0 + 1;
            let i2 = ((r + 1) * stride + s) as u16;
            let i3 = i2 + 1;
            // Outward CCW winding
            indices.push(i0);
            indices.push(i1);
            indices.push(i2);
            indices.push(i1);
            indices.push(i3);
            indices.push(i2);
        }
    }

    Mesh::upload(
        gl,
        &verts,
        &gl::SPHERE_LAYOUT,
        Some(&indices),
        "unit sphere",
    )
}

pub(super) fn collect_orbit_path_vertices(
    universe: &GalaxyUniverse,
    samples: usize,
) -> (Vec<[f32; 3]>, Vec<Vec<OrbitPathRange>>) {
    let mut vertices = Vec::new();
    let mut ranges = Vec::with_capacity(universe.systems.len());
    for system in &universe.systems {
        let mut system_ranges = Vec::with_capacity(system.planets.len());
        for body_idx in 0..system.planets.len() {
            let path = scale::visual_orbit_path_au(system, body_idx, samples);
            let first = vertices.len() as i32;
            for point in &path {
                vertices.push([point.x as f32, point.y as f32, point.z as f32]);
            }
            system_ranges.push(OrbitPathRange {
                first,
                count: path.len() as i32,
            });
        }
        ranges.push(system_ranges);
    }
    (vertices, ranges)
}

pub(super) fn build_orbit_path_mesh(gl: &Gl, vertices: &[[f32; 3]]) -> Result<Mesh, String> {
    let mut data = Vec::with_capacity(vertices.len() * gl::ORBIT_LAYOUT.floats_per_vertex);
    for vertex in vertices {
        data.extend_from_slice(vertex);
    }
    Mesh::upload(gl, &data, &gl::ORBIT_LAYOUT, None, "orbit paths")
}

pub(super) fn ring_indices(segs: usize) -> Vec<u16> {
    let mut indices = Vec::with_capacity(segs * 6);
    for s in 0..segs {
        let i0 = (s * 2) as u16;
        let i1 = i0 + 1;
        let i2 = i0 + 2;
        let i3 = i0 + 3;
        indices.push(i0);
        indices.push(i1);
        indices.push(i2);
        indices.push(i1);
        indices.push(i3);
        indices.push(i2);
    }
    indices
}

pub(super) fn build_ring_mesh(
    gl: &Gl,
    inner: f32,
    outer: f32,
    segs: usize,
) -> Result<Mesh, String> {
    let mut verts = Vec::with_capacity((segs + 1) * 2 * gl::RING_LAYOUT.floats_per_vertex);

    for s in 0..=segs {
        let u = s as f32 / segs as f32;
        let a = u * std::f32::consts::TAU;
        let c = a.cos();
        let sn = a.sin();
        verts.extend_from_slice(&[c * inner, 0.0, sn * inner, u, 0.0]);
        verts.extend_from_slice(&[c * outer, 0.0, sn * outer, u, 1.0]);
    }
    let indices = ring_indices(segs);

    Mesh::upload(gl, &verts, &gl::RING_LAYOUT, Some(&indices), "ring")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_universe;
    use glam::{DVec3, Vec3};

    #[test]
    fn rendered_orbit_paths_match_shared_orbital_evaluator() {
        let universe = test_universe();
        let (vertices, ranges) = collect_orbit_path_vertices(universe, ORBIT_PATH_SAMPLES);
        assert_eq!(ranges.len(), universe.systems.len());
        assert!(vertices.iter().flatten().all(|c| c.is_finite()));

        for (sys_idx, system) in universe.systems.iter().enumerate() {
            let system_ranges = &ranges[sys_idx];
            assert_eq!(system_ranges.len(), system.planets.len());
            for (body_idx, body) in system.planets.iter().enumerate() {
                let range = system_ranges[body_idx];
                let expected_path =
                    scale::visual_orbit_path_au(system, body_idx, ORBIT_PATH_SAMPLES);
                assert_eq!(range.count as usize, expected_path.len());
                for (sample_idx, expected) in expected_path.iter().enumerate() {
                    let vertex = vertices[range.first as usize + sample_idx];
                    let rendered = Vec3::new(vertex[0], vertex[1], vertex[2]);
                    assert!(
                        (rendered - expected.as_vec3()).length() < 1e-4,
                        "{} render path diverged from evaluator at sample {sample_idx}",
                        body.name
                    );
                }

                let sample_idx = ORBIT_PATH_SAMPLES / 4;
                let mean_anomaly =
                    (sample_idx as f64 / ORBIT_PATH_SAMPLES as f64) * std::f64::consts::TAU;
                let t = (mean_anomaly - body.orbit.mean_anomaly_epoch_rad)
                    / body.orbit.mean_motion_rad_per_s;
                let positions = scale::visual_body_positions_au(system, t);
                let parent_pos = body
                    .parent_index
                    .map(|parent_idx| positions[parent_idx])
                    .unwrap_or(DVec3::ZERO);
                let local_position = positions[body_idx] - parent_pos;
                let vertex = vertices[range.first as usize + sample_idx];
                let rendered_vertex = Vec3::new(vertex[0], vertex[1], vertex[2]);
                assert!(
                    (rendered_vertex - local_position.as_vec3()).length() < 1e-4,
                    "{} evaluated position should lie on its rendered orbit arc",
                    body.name
                );
                if local_position.y.abs() > 1e-6 {
                    assert!(
                        rendered_vertex.y * local_position.y as f32 > 0.0,
                        "{} rendered inclination sign should match position sign",
                        body.name
                    );
                }
            }
        }
    }
}
