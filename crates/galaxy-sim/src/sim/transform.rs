//! Neutral planet transform math shared by simulation, camera, and rendering.
//!
//! Keeping axial tilt + spin rotation here (rather than in `render`) prevents camera,
//! clearance, and simulation code from depending on WebGL details.

use glam::{DMat3, Mat3};

use crate::sim::universe::PlanetDef;

/// Planet axial tilt + spin rotation matrix in `f64`.
pub fn planet_rotation_mat3_d(planet: &PlanetDef, sim_time: f64) -> DMat3 {
    let tilt = DMat3::from_rotation_z(planet.axial_tilt);
    let spin = DMat3::from_rotation_y(planet.rotation_angle(sim_time));
    tilt * spin
}

/// Planet rotation in both simulation `f64` space and render `f32` space.
pub(crate) fn planet_rotation_pair(planet: &PlanetDef, sim_time: f64) -> (DMat3, Mat3) {
    let rot_d = planet_rotation_mat3_d(planet, sim_time);
    let rot_f = Mat3::from_cols(
        rot_d.x_axis.as_vec3(),
        rot_d.y_axis.as_vec3(),
        rot_d.z_axis.as_vec3(),
    );
    (rot_d, rot_f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::scale;
    use crate::test_universe;
    use glam::DVec3;

    fn max_abs(m: DMat3) -> f64 {
        m.to_cols_array()
            .iter()
            .map(|v| v.abs())
            .fold(0.0_f64, f64::max)
    }

    fn assert_orthonormal(m: DMat3) {
        let identity = m * m.transpose();
        let expected = DMat3::IDENTITY;
        for col in 0..3 {
            for row in 0..3 {
                assert!(
                    (identity.col(col)[row] - expected.col(col)[row]).abs() < 1e-10,
                    "matrix is not orthonormal: {identity:?}"
                );
            }
        }
        assert!(
            (m.determinant() - 1.0).abs() < 1e-10,
            "rotation matrix determinant should be +1, got {}",
            m.determinant()
        );
    }

    #[test]
    fn planet_visual_radius_scales_with_body_size() {
        let universe = test_universe();
        let moon = &universe.systems[0].planets[5];
        let terran = &universe.systems[0].planets[1];
        let gas_giant = &universe.systems[0].planets[4];

        let r_moon = scale::planet_visual_radius_au(moon.radius_km);
        let r_terran = scale::planet_visual_radius_au(terran.radius_km);
        let r_gas = scale::planet_visual_radius_au(gas_giant.radius_km);
        assert!(r_moon.is_finite() && r_moon > 0.0);
        assert!(r_terran.is_finite() && r_terran > 0.0);
        assert!(r_gas.is_finite() && r_gas > 0.0);
        assert!(r_moon < r_terran, "moon should render smaller than terran");
        assert!(
            r_terran < r_gas,
            "terran should render smaller than gas giant"
        );

        let expected_terran = (terran.radius_km / 6_371.0_f64).powf(0.45) * 0.022;
        assert!((r_terran - expected_terran).abs() < 1e-12);
    }

    #[test]
    fn planet_rotation_matrix_is_orthonormal_and_deterministic() {
        let mut planet = test_universe().systems[0].planets[1].clone();
        planet.seed = 0;
        planet.axial_tilt = 0.0;
        planet.rotation_speed = 1.0;

        let at_zero = planet_rotation_mat3_d(&planet, 0.0);
        assert!(max_abs(at_zero - DMat3::IDENTITY) < 1e-12);
        assert_orthonormal(at_zero);

        let quarter_turn = planet_rotation_mat3_d(&planet, std::f64::consts::FRAC_PI_2);
        assert_orthonormal(quarter_turn);
        let rotated_x = quarter_turn * DVec3::X;
        assert!((rotated_x.length() - 1.0).abs() < 1e-12);
        assert!((rotated_x - DVec3::X).length() > 0.5);

        let tilted: PlanetDef = {
            let mut p = planet.clone();
            p.axial_tilt = 0.4;
            p
        };
        let m_tilted = planet_rotation_mat3_d(&tilted, 2.5);
        assert_orthonormal(m_tilted);
        assert!(max_abs(m_tilted - planet_rotation_mat3_d(&tilted, 2.5)) < 1e-15);
        assert!(max_abs(m_tilted - planet_rotation_mat3_d(&planet, 2.5)) > 1e-3);
    }
}
