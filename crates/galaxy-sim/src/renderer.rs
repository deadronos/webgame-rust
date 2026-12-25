use std::collections::HashMap;

use glam::{DMat3, DVec3, Mat3, Mat4, Vec3};
use web_sys::WebGl2RenderingContext as Gl;

use crate::gl::{self, ColorFbo, GlState, Mesh, Program, Renderbuffer, VertexArray};
use crate::math::smoothstep;
use crate::scale::{self, ScaleSample};
use crate::shaders;
use crate::terrain::PlanetQuadtree;
use crate::universe::{
    GalaxyNebula, GalaxyStar, GalaxyUniverse, PlanetArchetype, PlanetDef, StarSystem,
};

/// Camera pose & scale parameters passed into the multi-scale WebGL2 renderer each frame.
#[derive(Clone, Debug)]
pub struct RenderFrame {
    pub width: i32,
    pub height: i32,
    /// World/simulation clock (wrapped, pause/time-scale aware): world geometry and world shaders.
    pub sim_time: f64,
    /// Visual/ornament clock (wrapped wall time): decorative starfield/galaxy twinkle only.
    pub visual_time: f64,
    pub system_index: usize,
    pub planet_index: usize,
    /// Camera position in planet-local normalized radii (`1.0` = focused planet radius), in world (unrotated) axes.
    pub cam_rel_planet_radii: DVec3,
    /// Unit forward, up, right camera basis vectors in world space.
    pub cam_forward: DVec3,
    pub cam_up: DVec3,
    pub cam_right: DVec3,
    pub fov_y_rad: f64,
    pub show_orbits: bool,
    pub bloom_strength: f32,
}

const ORBIT_PATH_SAMPLES: usize = 160;

#[derive(Clone, Copy, Debug)]
struct OrbitPathRange {
    first: i32,
    count: i32,
}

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

struct RingMeshCache {
    entries: HashMap<(i32, i32), Mesh>,
}

impl RingMeshCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    fn ensure(&mut self, gl: &Gl, inner: f32, outer: f32) -> Result<(), String> {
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

    fn get(&self, inner: f32, outer: f32) -> Option<&Mesh> {
        self.entries.get(&ring_cache_key(inner, outer))
    }

    fn destroy(&mut self) {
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

struct PostProcessTargets {
    width: i32,
    height: i32,
    scene_fbo: ColorFbo,
    _scene_depth: Renderbuffer,
    bloom_fbo_a: ColorFbo,
    bloom_fbo_b: ColorFbo,
    bloom_w: i32,
    bloom_h: i32,
}

pub struct Renderer {
    gl: Gl,
    state: GlState,
    use_hdr_float: bool,

    prog_galaxy_star: Program,
    prog_galaxy_nebula: Program,
    prog_sky_dome: Program,
    prog_sky_star: Program,
    prog_star_surface: Program,
    prog_corona: Program,
    prog_orbit_line: Program,
    prog_terrain: Program,
    prog_distant_planet: Program,
    prog_cloud: Program,
    prog_atmo_halo: Program,
    prog_ring: Program,
    prog_bloom_bright: Program,
    prog_bloom_blur: Program,
    prog_composite: Program,

    galaxy_star_mesh: Mesh,
    galaxy_nebula_mesh: Mesh,
    sky_star_mesh: Mesh,
    unit_sphere: Mesh,
    orbit_path_mesh: Mesh,
    orbit_path_ranges: Vec<Vec<OrbitPathRange>>,
    ring_mesh_cache: RingMeshCache,
    empty_vao: VertexArray,

    targets: Option<PostProcessTargets>,
    quadtree: Option<PlanetQuadtree>,
    body_positions_scratch: Vec<DVec3>,
    planet_order_scratch: Vec<(usize, f64)>,
    destroyed: bool,
    pub active_patches: usize,
    pub max_lod_depth: u8,
}

impl Renderer {
    pub fn new(gl: Gl, universe: &GalaxyUniverse) -> Result<Self, String> {
        // Enable RGBA16F render targets if supported
        let use_hdr_float = gl
            .get_extension("EXT_color_buffer_float")
            .ok()
            .flatten()
            .is_some();

        let prog_galaxy_star =
            Program::compile(&gl, shaders::GALAXY_STAR_VS, shaders::GALAXY_STAR_FS)?;
        let prog_galaxy_nebula =
            Program::compile(&gl, shaders::GALAXY_NEBULA_VS, shaders::GALAXY_NEBULA_FS)?;
        let prog_sky_dome = Program::compile(&gl, shaders::SKY_DOME_VS, shaders::SKY_DOME_FS)?;
        let prog_sky_star = Program::compile(&gl, shaders::SKY_STAR_VS, shaders::SKY_STAR_FS)?;
        let prog_star_surface =
            Program::compile(&gl, shaders::STAR_SURFACE_VS, shaders::STAR_SURFACE_FS)?;
        let prog_corona = Program::compile(&gl, shaders::CORONA_VS, shaders::CORONA_FS)?;
        let prog_orbit_line =
            Program::compile(&gl, shaders::ORBIT_LINE_VS, shaders::ORBIT_LINE_FS)?;
        let prog_terrain = Program::compile(&gl, shaders::TERRAIN_VS, shaders::TERRAIN_FS)?;
        let prog_distant_planet =
            Program::compile(&gl, shaders::DISTANT_PLANET_VS, shaders::DISTANT_PLANET_FS)?;
        let prog_cloud = Program::compile(&gl, shaders::CLOUD_VS, shaders::CLOUD_FS)?;
        let prog_atmo_halo = Program::compile(&gl, shaders::ATMO_HALO_VS, shaders::ATMO_HALO_FS)?;
        let prog_ring = Program::compile(&gl, shaders::RING_VS, shaders::RING_FS)?;
        let prog_bloom_bright =
            Program::compile(&gl, shaders::SKY_DOME_VS, shaders::BLOOM_BRIGHT_FS)?;
        let prog_bloom_blur = Program::compile(&gl, shaders::SKY_DOME_VS, shaders::BLOOM_BLUR_FS)?;
        let prog_composite = Program::compile(&gl, shaders::SKY_DOME_VS, shaders::COMPOSITE_FS)?;

        let galaxy_star_mesh = upload_stars(&gl, &universe.stars)?;
        let galaxy_nebula_mesh = upload_nebulae(&gl, &universe.nebulae)?;
        let sky_star_mesh = upload_stars(&gl, &universe.background_stars)?;
        let unit_sphere = build_uv_sphere(&gl, 96, 64)?;
        let (orbit_vertices, orbit_path_ranges) =
            collect_orbit_path_vertices(universe, ORBIT_PATH_SAMPLES);
        let orbit_path_mesh = build_orbit_path_mesh(&gl, &orbit_vertices)?;
        let empty_vao = VertexArray::new(&gl, "empty VAO")?;

        Ok(Self {
            gl: gl.clone(),
            state: GlState::new(&gl),
            use_hdr_float,
            prog_galaxy_star,
            prog_galaxy_nebula,
            prog_sky_dome,
            prog_sky_star,
            prog_star_surface,
            prog_corona,
            prog_orbit_line,
            prog_terrain,
            prog_distant_planet,
            prog_cloud,
            prog_atmo_halo,
            prog_ring,
            prog_bloom_bright,
            prog_bloom_blur,
            prog_composite,
            galaxy_star_mesh,
            galaxy_nebula_mesh,
            sky_star_mesh,
            unit_sphere,
            orbit_path_mesh,
            orbit_path_ranges,
            ring_mesh_cache: RingMeshCache::new(),
            empty_vao,
            targets: None,
            quadtree: None,
            body_positions_scratch: Vec::new(),
            planet_order_scratch: Vec::new(),
            destroyed: false,
            active_patches: 0,
            max_lod_depth: 0,
        })
    }

    /// Release every GPU object owned by the renderer. Idempotent; also called from `Drop`.
    pub fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;

        self.prog_galaxy_star.destroy();
        self.prog_galaxy_nebula.destroy();
        self.prog_sky_dome.destroy();
        self.prog_sky_star.destroy();
        self.prog_star_surface.destroy();
        self.prog_corona.destroy();
        self.prog_orbit_line.destroy();
        self.prog_terrain.destroy();
        self.prog_distant_planet.destroy();
        self.prog_cloud.destroy();
        self.prog_atmo_halo.destroy();
        self.prog_ring.destroy();
        self.prog_bloom_bright.destroy();
        self.prog_bloom_blur.destroy();
        self.prog_composite.destroy();

        self.galaxy_star_mesh.destroy();
        self.galaxy_nebula_mesh.destroy();
        self.sky_star_mesh.destroy();
        self.unit_sphere.destroy();
        self.orbit_path_mesh.destroy();
        self.ring_mesh_cache.destroy();
        self.targets = None;
        if let Some(mut quadtree) = self.quadtree.take() {
            quadtree.destroy();
        }
        self.empty_vao.destroy();
    }

    fn ensure_targets(&mut self, width: i32, height: i32) -> Result<(), String> {
        let w = width.max(2);
        let h = height.max(2);
        if let Some(t) = &self.targets
            && t.width == w
            && t.height == h
        {
            return Ok(());
        }
        // Dropping the previous targets releases their framebuffers, textures, and renderbuffer.
        self.targets = None;

        let (internal_fmt, pixel_type) = if self.use_hdr_float {
            (Gl::RGBA16F as i32, Gl::HALF_FLOAT)
        } else {
            (Gl::RGBA8 as i32, Gl::UNSIGNED_BYTE)
        };

        let scene_fbo = ColorFbo::new(&self.gl, w, h, internal_fmt, pixel_type, "Scene HDR color")?;
        let scene_depth = Renderbuffer::new_depth(&self.gl, w, h)?;
        scene_fbo
            .framebuffer
            .attach_depth_renderbuffer(&scene_depth);
        let complete = scene_fbo
            .framebuffer
            .check_complete("Scene HDR color+depth");
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        complete?;

        let bloom_w = (w / 2).max(2);
        let bloom_h = (h / 2).max(2);
        let bloom_fbo_a = ColorFbo::new(
            &self.gl,
            bloom_w,
            bloom_h,
            internal_fmt,
            pixel_type,
            "Bloom A",
        )?;
        let bloom_fbo_b = ColorFbo::new(
            &self.gl,
            bloom_w,
            bloom_h,
            internal_fmt,
            pixel_type,
            "Bloom B",
        )?;

        self.targets = Some(PostProcessTargets {
            width: w,
            height: h,
            scene_fbo,
            _scene_depth: scene_depth,
            bloom_fbo_a,
            bloom_fbo_b,
            bloom_w,
            bloom_h,
        });
        Ok(())
    }

    fn ensure_ring_mesh(&mut self, inner: f32, outer: f32) -> Result<(), String> {
        self.ring_mesh_cache.ensure(&self.gl, inner, outer)
    }

    pub fn render(&mut self, universe: &GalaxyUniverse, frame: &RenderFrame) -> Result<(), String> {
        let mut body_positions = std::mem::take(&mut self.body_positions_scratch);
        let mut planet_order = std::mem::take(&mut self.planet_order_scratch);
        let result = self.render_frame(universe, frame, &mut body_positions, &mut planet_order);
        body_positions.clear();
        planet_order.clear();
        self.body_positions_scratch = body_positions;
        self.planet_order_scratch = planet_order;
        result
    }

    fn render_frame(
        &mut self,
        universe: &GalaxyUniverse,
        frame: &RenderFrame,
        body_positions: &mut Vec<DVec3>,
        planet_order: &mut Vec<(usize, f64)>,
    ) -> Result<(), String> {
        self.ensure_targets(frame.width, frame.height)?;

        let system = &universe.systems[frame.system_index];
        let focused_planet = &system.planets[frame.planet_index];
        scale::visual_body_positions_au_into(system, frame.sim_time, body_positions);
        let focused_planet_pos_au = body_positions[frame.planet_index];

        // One shared conversion path for camera, render passes, and telemetry.
        let scale_sample = ScaleSample::derive(
            focused_planet.radius_km,
            focused_planet_pos_au,
            system.galaxy_pos_ly,
            frame.cam_rel_planet_radii,
        );
        let dist_radii = frame.cam_rel_planet_radii.length().max(1.0002);
        let alt_radii = scale_sample.alt_radii.max(0.0001);
        let cam_pos_au = scale_sample.cam_pos_au;
        let dist_from_star_au = scale_sample.dist_from_star_au;

        // Smooth scale crossfade envelopes:
        // - Atmosphere sky blend: 1.0 at surface, fades out cleanly above 2.4 * atmo_height
        let atmo_blend = if focused_planet.has_atmosphere {
            let h = focused_planet.atmo_height_ratio as f64;
            (1.0 - smoothstep(h * 0.25, h * 3.4, alt_radii)) as f32
        } else {
            0.0
        };

        // - System/galaxy handoff: shared crossfade weights from the scale model.
        let galaxy_alpha = scale_sample.galaxy_alpha as f32;
        let system_alpha = scale_sample.system_alpha as f32;
        // - Focused planet uses the ultra-LOD f64 Quadtree when within 18 planet radii (except Gas Giants)
        let use_quadtree =
            focused_planet.archetype != PlanetArchetype::GasGiant && dist_radii <= 20.0;

        // Sun direction from focused planet
        let sun_dir_from_planet = (-focused_planet_pos_au).normalize_or_zero();
        let planet_up_at_cam = frame.cam_rel_planet_radii.normalize_or_zero();

        // Camera view matrix (rotation only — all positions are camera-relative for zero jitter!)
        let view_rot = Mat4::look_to_rh(
            Vec3::ZERO,
            frame.cam_forward.as_vec3(),
            frame.cam_up.as_vec3(),
        );
        let aspect = (frame.width.max(1) as f32) / (frame.height.max(1) as f32);
        let fov = frame.fov_y_rad as f32;

        // Bind offscreen HDR scene framebuffer
        {
            let scene_fbo = self
                .targets
                .as_ref()
                .expect("targets ensured")
                .scene_fbo
                .framebuffer
                .raw();
            self.gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(scene_fbo));
        }
        self.gl.viewport(0, 0, frame.width, frame.height);
        self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
        self.gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);

        // =========================================================================
        // PASS 1: SKY DOME + DEEP SPACE STARS + SPIRAL GALAXY
        // =========================================================================
        let proj_sky = Mat4::perspective_rh(fov, aspect, 0.1, 300_000.0);
        let vp_sky = proj_sky * view_rot;

        self.state.set_depth_test(false);
        self.state.set_depth_mask(false);
        self.state.set_cull_face(false);
        self.state.set_blend(false);

        // 1A: Sky Dome (Milky Way backdrop + Planetary Rayleigh/Mie Sky)
        self.prog_sky_dome.bind(&mut self.state);
        self.prog_sky_dome
            .set_mat4(&self.gl, "uInvViewProj", &vp_sky.inverse());
        self.prog_sky_dome
            .set_vec3(&self.gl, "uSunDir", sun_dir_from_planet.as_vec3());
        self.prog_sky_dome
            .set_vec3(&self.gl, "uPlanetUp", planet_up_at_cam.as_vec3());
        self.prog_sky_dome.set_vec3(
            &self.gl,
            "uAtmoColor",
            Vec3::from_array(focused_planet.atmo_color),
        );
        self.prog_sky_dome.set_vec3(
            &self.gl,
            "uSunsetColor",
            Vec3::from_array(focused_planet.atmo_sunset_color),
        );
        self.prog_sky_dome
            .set_f32(&self.gl, "uAtmoBlend", atmo_blend);
        self.prog_sky_dome
            .set_f32(&self.gl, "uAtmoDensity", focused_planet.atmo_density);
        self.prog_sky_dome.set_f32(
            &self.gl,
            "uGalaxyBgFade",
            (1.0 - galaxy_alpha * 0.85).max(0.1),
        );
        self.empty_vao.bind();
        self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        // 1B: Background parallax sky stars (dim during planetary daytime, bright at night & in space)
        let sun_elev = planet_up_at_cam.dot(sun_dir_from_planet) as f32;
        let day_dim = 1.0 - atmo_blend * smoothstep(-0.18, 0.25, sun_elev as f64) as f32 * 0.96;
        let sky_star_alpha = day_dim * (1.0 - galaxy_alpha * 0.72);
        if sky_star_alpha > 0.02 {
            self.state.set_blend(true);
            self.state.set_blend_func(Gl::SRC_ALPHA, Gl::ONE);
            self.prog_sky_star.bind(&mut self.state);
            self.prog_sky_star
                .set_mat4(&self.gl, "uViewProjNoTrans", &vp_sky);
            self.prog_sky_star
                .set_f32(&self.gl, "uAlpha", sky_star_alpha);
            // Ornament clock: decorative sky-star twinkle continues while world time is paused.
            self.prog_sky_star
                .set_f32(&self.gl, "uTime", frame.visual_time as f32);
            self.sky_star_mesh.draw_arrays(Gl::POINTS, 0);
        }

        // 1C: Full 3D Spiral Galaxy (110,000 stars + 820 nebulae) when zooming out of a star system!
        if galaxy_alpha > 0.004 {
            // Deliberate stylized scale handoff from the system AU frame to the
            // galaxy light-year frame (see `scale` module); both passes share the
            // same viewing direction and crossfade over the handoff band.
            let galaxy_cam_ly = scale_sample.galaxy_cam_ly;

            self.state.set_blend(true);
            self.state.set_blend_func(Gl::ONE, Gl::ONE);

            // Nebulae glow clouds first
            self.prog_galaxy_nebula.bind(&mut self.state);
            self.prog_galaxy_nebula
                .set_mat4(&self.gl, "uViewProj", &vp_sky);
            self.prog_galaxy_nebula
                .set_vec3(&self.gl, "uCamPos", galaxy_cam_ly.as_vec3());
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uViewportHeight", frame.height as f32);
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uAlpha", galaxy_alpha);
            self.galaxy_nebula_mesh.draw_arrays(Gl::POINTS, 0);

            // 110,000 Spiral galaxy stars
            self.prog_galaxy_star.bind(&mut self.state);
            self.prog_galaxy_star
                .set_mat4(&self.gl, "uViewProj", &vp_sky);
            self.prog_galaxy_star
                .set_vec3(&self.gl, "uCamPos", galaxy_cam_ly.as_vec3());
            self.prog_galaxy_star.set_f32(
                &self.gl,
                "uPointScale",
                (frame.height as f32 / 900.0).clamp(0.7, 2.2) * 3.1,
            );
            self.prog_galaxy_star
                .set_f32(&self.gl, "uAlpha", galaxy_alpha);
            // Ornament clock: decorative galaxy-star twinkle continues while world time is paused.
            self.prog_galaxy_star
                .set_f32(&self.gl, "uTime", frame.visual_time as f32);
            self.galaxy_star_mesh.draw_arrays(Gl::POINTS, 0);
        }

        // =========================================================================
        // PASS 2: STAR SYSTEM (Star, Orbits, Distant Planets, Moons, Rings)
        // =========================================================================
        if system_alpha > 0.005 {
            self.gl.clear(Gl::DEPTH_BUFFER_BIT);
            self.state.set_depth_test(true);
            self.state.set_depth_mask(true);
            self.state.set_depth_func(Gl::LEQUAL);
            self.state.set_blend(false);

            let sys_near = (dist_from_star_au * 0.0012).clamp(0.001, 0.25) as f32;
            let sys_far = (dist_from_star_au * 4.0 + 35.0).max(60.0) as f32;
            let proj_sys = Mat4::perspective_rh(fov, aspect, sys_near, sys_far);
            let vp_sys = proj_sys * view_rot;

            // 2A: Orbital path arcs (fade smoothly as you approach a planet or leave the system)
            let orbit_alpha = (smoothstep(3.5, 16.0, dist_radii) as f32) * system_alpha * 0.28;
            if frame.show_orbits && orbit_alpha > 0.005 {
                self.state.set_blend(true);
                self.state
                    .set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                self.state.set_depth_mask(false);
                self.prog_orbit_line.bind(&mut self.state);
                self.orbit_path_mesh.bind();

                for (body_idx, p) in system.planets.iter().enumerate() {
                    let Some(range) = self
                        .orbit_path_ranges
                        .get(frame.system_index)
                        .and_then(|ranges| ranges.get(body_idx))
                        .copied()
                    else {
                        continue;
                    };
                    let center_au = p
                        .parent_index
                        .and_then(|parent_idx| body_positions.get(parent_idx).copied())
                        .unwrap_or(DVec3::ZERO);
                    let center_rel = (center_au - cam_pos_au).as_vec3();
                    let mvp = vp_sys * Mat4::from_translation(center_rel);
                    self.prog_orbit_line.set_mat4(&self.gl, "uViewProj", &mvp);
                    self.prog_orbit_line
                        .set_vec3(&self.gl, "uCenterOffset", Vec3::ZERO);
                    let is_focused = p.id == focused_planet.id;
                    let col = if is_focused {
                        Vec3::from_array(p.accent_color) * 1.1
                    } else {
                        Vec3::new(0.45, 0.56, 0.72)
                    };
                    self.prog_orbit_line.set_vec3(&self.gl, "uColor", col);
                    self.prog_orbit_line.set_f32(
                        &self.gl,
                        "uAlpha",
                        if is_focused {
                            orbit_alpha * 1.6
                        } else {
                            orbit_alpha * 0.7
                        },
                    );
                    self.gl.draw_arrays(Gl::LINE_LOOP, range.first, range.count);
                }
                self.state.set_depth_mask(true);
                self.state.set_blend(false);
            }

            // 2B: Blazing Star photosphere
            let star_rel = (-cam_pos_au).as_vec3();
            self.state.set_cull_face(true);
            self.state.set_cull_mode(Gl::BACK);
            self.prog_star_surface.bind(&mut self.state);
            self.prog_star_surface
                .set_mat4(&self.gl, "uViewProj", &vp_sys);
            self.prog_star_surface
                .set_vec3(&self.gl, "uOffset", star_rel);
            self.prog_star_surface
                .set_f32(&self.gl, "uRadius", system.star_radius_au as f32);
            self.prog_star_surface.set_vec3(
                &self.gl,
                "uStarColor",
                Vec3::from_array(system.star_color),
            );
            // World clock: stellar plasma is part of the simulated world (freezes on pause/scales).
            self.prog_star_surface
                .set_f32(&self.gl, "uTime", frame.sim_time as f32);
            self.unit_sphere.draw_elements_u16(Gl::TRIANGLES);

            // 2C: Non-focused planets (and focused planet if in system view or Gas Giant)
            // Sort planets back-to-front so transparent rings & atmospheres blend cleanly
            planet_order.clear();
            planet_order.extend(
                body_positions
                    .iter()
                    .enumerate()
                    .map(|(i, pos)| (i, (*pos - cam_pos_au).length_squared())),
            );
            planet_order.sort_by(|a, b| b.1.total_cmp(&a.1));

            for &(idx, _) in planet_order.iter() {
                // Skip focused solid planet if Pass 3 will draw its ultra-LOD quadtree
                if use_quadtree && idx == frame.planet_index {
                    continue;
                }
                let p = &system.planets[idx];
                self.draw_distant_planet(
                    system,
                    p,
                    body_positions[idx],
                    cam_pos_au,
                    &vp_sys,
                    frame,
                )?;
            }

            // 2D: Additive solar corona billboard (blended over star with depth test so planets can eclipse the sun!)
            self.state.set_cull_face(false);
            self.state.set_blend(true);
            self.state.set_blend_func(Gl::ONE, Gl::ONE);
            self.state.set_depth_mask(false);
            self.prog_corona.bind(&mut self.state);
            self.prog_corona.set_mat4(&self.gl, "uViewProj", &vp_sys);
            self.prog_corona.set_vec3(&self.gl, "uOffset", star_rel);
            self.prog_corona
                .set_vec3(&self.gl, "uCamRight", frame.cam_right.as_vec3());
            self.prog_corona
                .set_vec3(&self.gl, "uCamUp", frame.cam_up.as_vec3());
            let corona_size =
                (system.star_radius_au as f32) * (5.8 + (dist_from_star_au as f32 * 0.14).min(6.0));
            self.prog_corona.set_f32(&self.gl, "uSize", corona_size);
            self.prog_corona
                .set_vec3(&self.gl, "uStarColor", Vec3::from_array(system.star_color));
            // World clock: solar corona is part of the simulated world (freezes on pause/scales).
            self.prog_corona
                .set_f32(&self.gl, "uTime", frame.sim_time as f32);
            self.prog_corona.set_f32(
                &self.gl,
                "uIntensity",
                system.luminosity * system_alpha * 1.15,
            );
            self.empty_vao.bind();
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 6);
            self.state.set_depth_mask(true);
            self.state.set_blend(false);
        }

        // =========================================================================
        // PASS 3: FOCUSED PLANET ULTRA-LOD f64 QUADTREE + CLOUDS + RINGS + ATMO HALO
        // =========================================================================
        if use_quadtree {
            // Ensure quadtree matches current focused planet
            let need_rebuild = match &self.quadtree {
                Some(qt) => {
                    qt.system_index != frame.system_index || qt.planet_id != focused_planet.id
                }
                None => true,
            };
            if need_rebuild {
                if let Some(mut old) = self.quadtree.take() {
                    old.destroy();
                }
                self.quadtree = Some(PlanetQuadtree::new(
                    &self.gl,
                    frame.system_index,
                    focused_planet,
                )?);
            }

            let (rot_d, rot_f) = planet_rotation_pair(focused_planet, frame.sim_time);
            // Camera position in planet-local (unrotated body-fixed) normalized coordinates
            let cam_body_local = rot_d.transpose() * frame.cam_rel_planet_radii;

            // Update quadtree subdivision (up to 16 new patches/frame for rapid crisp mountain refinement!)
            if let Some(qt) = &mut self.quadtree {
                qt.update(&self.gl, focused_planet, cam_body_local, 16)?;
            }

            // Ultra-tight depth buffer tuned to current altitude (zero z-fighting at 10m or 100,000km!)
            let near_p = (alt_radii * 0.08).clamp(0.00004, 0.08) as f32;
            let far_p = (dist_radii + 8.5) as f32;
            let proj_p = Mat4::perspective_rh(fov, aspect, near_p, far_p);
            let vp_p = proj_p * view_rot;

            self.gl.clear(Gl::DEPTH_BUFFER_BIT);
            self.state.set_depth_test(true);
            self.state.set_depth_mask(true);
            self.state.set_depth_func(Gl::LEQUAL);
            self.state.set_cull_face(true);
            self.state.set_cull_mode(Gl::BACK);
            self.state.set_blend(false);

            // 3A: Draw all visible Quadtree terrain patches
            self.prog_terrain.bind(&mut self.state);
            self.prog_terrain.set_mat4(&self.gl, "uViewProj", &vp_p);
            self.prog_terrain.set_mat3(&self.gl, "uPlanetRot", &rot_f);
            self.prog_terrain
                .set_vec3(&self.gl, "uSunDir", sun_dir_from_planet.as_vec3());
            self.prog_terrain
                .set_vec3(&self.gl, "uSunColor", Vec3::from_array(system.star_color));
            self.prog_terrain.set_vec3(
                &self.gl,
                "uPlanetCenterRelCam",
                (-frame.cam_rel_planet_radii).as_vec3(),
            );
            self.prog_terrain.set_i32(
                &self.gl,
                "uArchetype",
                focused_planet.archetype.code() as i32,
            );
            // World clock: ocean waves, lava pulses and bioluminescence freeze on pause/scales.
            self.prog_terrain
                .set_f32(&self.gl, "uTime", frame.sim_time as f32);
            self.prog_terrain.set_f32(
                &self.gl,
                "uHasOcean",
                if focused_planet.has_ocean { 1.0 } else { 0.0 },
            );
            self.prog_terrain.set_vec3(
                &self.gl,
                "uOceanDeep",
                Vec3::from_array(focused_planet.ocean_deep_color),
            );
            self.prog_terrain.set_vec3(
                &self.gl,
                "uOceanShallow",
                Vec3::from_array(focused_planet.ocean_shallow_color),
            );
            self.prog_terrain.set_vec3(
                &self.gl,
                "uAtmoColor",
                Vec3::from_array(focused_planet.atmo_color),
            );
            self.prog_terrain.set_vec3(
                &self.gl,
                "uSunsetColor",
                Vec3::from_array(focused_planet.atmo_sunset_color),
            );
            self.prog_terrain.set_f32(
                &self.gl,
                "uAtmoDensity",
                if focused_planet.has_atmosphere {
                    focused_planet.atmo_density
                } else {
                    0.0
                },
            );
            self.prog_terrain
                .set_f32(&self.gl, "uAtmoBlend", atmo_blend);
            self.prog_terrain.set_f32(
                &self.gl,
                "uHasCityLights",
                if focused_planet.has_city_lights {
                    1.0
                } else {
                    0.0
                },
            );
            self.prog_terrain.set_f32(
                &self.gl,
                "uHasLava",
                if focused_planet.has_lava { 1.0 } else { 0.0 },
            );
            self.prog_terrain.set_f32(
                &self.gl,
                "uHasBiolum",
                if focused_planet.has_biolum { 1.0 } else { 0.0 },
            );
            self.prog_terrain.set_f32(
                &self.gl,
                "uHasRings",
                if focused_planet.has_rings { 1.0 } else { 0.0 },
            );
            self.prog_terrain
                .set_f32(&self.gl, "uRingInner", focused_planet.ring_inner);
            self.prog_terrain
                .set_f32(&self.gl, "uRingOuter", focused_planet.ring_outer);
            self.prog_terrain
                .set_f32(&self.gl, "uSeed", (focused_planet.seed % 10000) as f32);

            if let Some(qt) = &mut self.quadtree {
                let idx_count = qt.index_count();
                let prog_terrain = &self.prog_terrain;
                let gl = &self.gl;
                qt.for_each_visible(cam_body_local, |patch_mesh, center_local| {
                    // EXACT f64 subtraction before converting to f32 -> ZERO jitter at 10m altitude!
                    let patch_world = rot_d * center_local;
                    let offset_cam = (patch_world - frame.cam_rel_planet_radii).as_vec3();
                    prog_terrain.set_vec3(gl, "uPatchOffsetCam", offset_cam);
                    patch_mesh.draw_elements_u16_count(Gl::TRIANGLES, idx_count);
                });
                self.active_patches = qt.active_patch_count;
                self.max_lod_depth = qt.max_active_depth;
            }

            let planet_offset_f = (-frame.cam_rel_planet_radii).as_vec3();
            let pass_state = self.state.snapshot();

            // 3B: Animated Orbital Cloud Layer (sits high above mountain peaks and parts smoothly as you descend beneath the cloud deck!)
            if focused_planet.has_clouds {
                self.draw_cloud_layer(
                    focused_planet,
                    &vp_p,
                    &rot_f,
                    planet_offset_f,
                    alt_radii,
                    frame.sim_time,
                    sun_dir_from_planet.as_vec3(),
                    system.star_color,
                );
            }

            // 3C: Planetary Rings (visible both from orbit AND arching overhead from the planet's surface!)
            if focused_planet.has_rings {
                self.draw_planetary_rings(
                    focused_planet,
                    rot_d,
                    &rot_f,
                    &vp_p,
                    planet_offset_f,
                    1.0,
                    sun_dir_from_planet,
                    system.star_color,
                )?;
            }

            // 3D: Outer Atmospheric Limb Halo (rendered when outside the atmosphere shell)
            let halo_fade = smoothstep(
                focused_planet.atmo_height_ratio as f64 * 0.7,
                focused_planet.atmo_height_ratio as f64 * 2.5,
                alt_radii,
            ) as f32;
            if focused_planet.has_atmosphere && halo_fade > 0.01 {
                self.draw_atmosphere_halo(
                    focused_planet,
                    &vp_p,
                    planet_offset_f,
                    1.0,
                    sun_dir_from_planet.as_vec3(),
                    halo_fade,
                );
            }
            self.state.restore(pass_state);
        } else {
            self.active_patches = 0;
            self.max_lod_depth = 0;
        }

        // =========================================================================
        // PASS 4: HDR BLOOM + ACES FILMIC COMPOSITE TO DEFAULT SCREEN FRAMEBUFFER
        // =========================================================================
        self.render_post_process(
            frame.width,
            frame.height,
            frame.bloom_strength,
            galaxy_alpha,
        );
        Ok(())
    }

    fn draw_distant_planet(
        &mut self,
        system: &StarSystem,
        p: &PlanetDef,
        pos_au: DVec3,
        cam_pos_au: DVec3,
        vp_sys: &Mat4,
        frame: &RenderFrame,
    ) -> Result<(), String> {
        let offset = (pos_au - cam_pos_au).as_vec3();
        let radius = scale::planet_visual_radius_au(p.radius_km) as f32;
        let sun_dir_d = (-pos_au).normalize_or_zero();
        let sun_dir = sun_dir_d.as_vec3();
        let (rot_d, rot_f) = planet_rotation_pair(p, frame.sim_time);

        self.state.set_cull_face(true);
        self.state.set_cull_mode(Gl::BACK);
        self.state.set_blend(false);
        self.state.set_depth_mask(true);

        self.prog_distant_planet.bind(&mut self.state);
        self.prog_distant_planet
            .set_mat4(&self.gl, "uViewProj", vp_sys);
        self.prog_distant_planet
            .set_mat3(&self.gl, "uPlanetRot", &rot_f);
        self.prog_distant_planet
            .set_vec3(&self.gl, "uOffset", offset);
        self.prog_distant_planet
            .set_f32(&self.gl, "uRadius", radius);
        self.prog_distant_planet
            .set_vec3(&self.gl, "uSunDir", sun_dir);
        self.prog_distant_planet.set_vec3(
            &self.gl,
            "uSunColor",
            Vec3::from_array(system.star_color),
        );
        self.prog_distant_planet.set_vec3(
            &self.gl,
            "uAccentColor",
            Vec3::from_array(p.accent_color),
        );
        self.prog_distant_planet
            .set_vec3(&self.gl, "uAtmoColor", Vec3::from_array(p.atmo_color));
        self.prog_distant_planet.set_vec3(
            &self.gl,
            "uSunsetColor",
            Vec3::from_array(p.atmo_sunset_color),
        );
        self.prog_distant_planet.set_f32(
            &self.gl,
            "uAtmoDensity",
            if p.has_atmosphere {
                p.atmo_density
            } else {
                0.0
            },
        );
        self.prog_distant_planet
            .set_i32(&self.gl, "uArchetype", p.archetype.code() as i32);
        // World clock: gas-giant band drift freezes on pause/scales.
        self.prog_distant_planet
            .set_f32(&self.gl, "uTime", frame.sim_time as f32);
        self.prog_distant_planet
            .set_f32(&self.gl, "uSeed", (p.seed % 10000) as f32);

        self.draw_unit_sphere();

        let solid_state = self.state.snapshot();
        if p.has_rings {
            self.draw_planetary_rings(
                p,
                rot_d,
                &rot_f,
                vp_sys,
                offset,
                radius,
                sun_dir_d,
                system.star_color,
            )?;
        }

        if p.has_atmosphere {
            self.draw_atmosphere_halo(p, vp_sys, offset, radius, sun_dir, 1.0);
        }
        self.state.restore(solid_state);

        Ok(())
    }

    #[inline]
    fn draw_unit_sphere(&self) {
        self.unit_sphere.draw_elements_u16(Gl::TRIANGLES);
    }

    /// Shared animated cloud-deck pass used by the focused ultra-LOD planet path.
    #[allow(clippy::too_many_arguments)]
    fn draw_cloud_layer(
        &mut self,
        planet: &PlanetDef,
        view_proj: &Mat4,
        rot_f: &Mat3,
        offset: Vec3,
        alt_radii: f64,
        sim_time: f64,
        sun_dir: Vec3,
        star_color: [f32; 3],
    ) -> bool {
        let cloud_fade = smoothstep(
            planet.max_terrain_relief * 1.65,
            planet.max_terrain_relief * 3.8,
            alt_radii,
        ) as f32;
        if cloud_fade <= 0.015 {
            return false;
        }
        let cloud_r = 1.0 + (planet.max_terrain_relief * 2.25) as f32;

        self.state.set_blend(true);
        self.state
            .set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
        self.state.set_depth_mask(false);
        self.state.set_cull_face(true);
        self.state.set_cull_mode(Gl::BACK);

        self.prog_cloud.bind(&mut self.state);
        self.prog_cloud.set_mat4(&self.gl, "uViewProj", view_proj);
        self.prog_cloud.set_mat3(&self.gl, "uPlanetRot", rot_f);
        self.prog_cloud.set_vec3(&self.gl, "uOffset", offset);
        self.prog_cloud.set_f32(&self.gl, "uRadius", cloud_r);
        self.prog_cloud.set_vec3(&self.gl, "uSunDir", sun_dir);
        self.prog_cloud
            .set_vec3(&self.gl, "uSunColor", Vec3::from_array(star_color));
        self.prog_cloud.set_vec3(
            &self.gl,
            "uCloudColor",
            Vec3::from_array(planet.cloud_color),
        );
        self.prog_cloud.set_vec3(
            &self.gl,
            "uSunsetColor",
            Vec3::from_array(planet.atmo_sunset_color),
        );
        self.prog_cloud
            .set_f32(&self.gl, "uCoverage", planet.cloud_coverage);
        self.prog_cloud
            .set_f32(&self.gl, "uOpacityScale", cloud_fade);
        // World clock: cloud deck rotation freezes on pause/scales.
        self.prog_cloud.set_f32(&self.gl, "uTime", sim_time as f32);
        self.prog_cloud
            .set_f32(&self.gl, "uSeed", (planet.seed % 10000) as f32);
        self.draw_unit_sphere();
        true
    }

    /// Shared planetary ring pass used by both near (quadtree) and distant planet paths.
    #[allow(clippy::too_many_arguments)]
    fn draw_planetary_rings(
        &mut self,
        planet: &PlanetDef,
        rot_d: DMat3,
        rot_f: &Mat3,
        view_proj: &Mat4,
        offset: Vec3,
        scale: f32,
        sun_dir: DVec3,
        star_color: [f32; 3],
    ) -> Result<(), String> {
        self.ensure_ring_mesh(planet.ring_inner, planet.ring_outer)?;
        let local_sun = (rot_d.transpose() * sun_dir).as_vec3();

        self.state.set_blend(true);
        self.state
            .set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
        self.state.set_depth_mask(false);
        self.state.set_cull_face(false);

        self.prog_ring.bind(&mut self.state);
        self.prog_ring.set_mat4(&self.gl, "uViewProj", view_proj);
        self.prog_ring.set_mat3(&self.gl, "uPlanetRot", rot_f);
        self.prog_ring.set_vec3(&self.gl, "uOffset", offset);
        self.prog_ring.set_f32(&self.gl, "uScale", scale);
        self.prog_ring.set_vec3(&self.gl, "uLocalSunDir", local_sun);
        self.prog_ring
            .set_vec3(&self.gl, "uSunColor", Vec3::from_array(star_color));
        self.prog_ring
            .set_vec3(&self.gl, "uRingColor", Vec3::from_array(planet.ring_color));
        self.prog_ring
            .set_f32(&self.gl, "uInner", planet.ring_inner);
        self.prog_ring
            .set_f32(&self.gl, "uOuter", planet.ring_outer);
        if let Some(ring_mesh) = self
            .ring_mesh_cache
            .get(planet.ring_inner, planet.ring_outer)
        {
            ring_mesh.draw_elements_u16(Gl::TRIANGLES);
        }
        Ok(())
    }

    /// Shared atmospheric limb halo pass used by both near and distant planet paths.
    #[allow(clippy::too_many_arguments)]
    fn draw_atmosphere_halo(
        &mut self,
        planet: &PlanetDef,
        view_proj: &Mat4,
        offset: Vec3,
        base_radius: f32,
        sun_dir: Vec3,
        fade: f32,
    ) {
        self.state.set_blend(true);
        self.state.set_blend_func(Gl::ONE, Gl::ONE);
        self.state.set_depth_mask(false);
        self.state.set_cull_face(true);
        self.state.set_cull_mode(Gl::FRONT);

        self.prog_atmo_halo.bind(&mut self.state);
        self.prog_atmo_halo
            .set_mat4(&self.gl, "uViewProj", view_proj);
        self.prog_atmo_halo.set_vec3(&self.gl, "uOffset", offset);
        self.prog_atmo_halo.set_f32(
            &self.gl,
            "uRadius",
            base_radius * (1.0 + planet.atmo_height_ratio * 1.15),
        );
        self.prog_atmo_halo.set_vec3(&self.gl, "uSunDir", sun_dir);
        self.prog_atmo_halo
            .set_vec3(&self.gl, "uAtmoColor", Vec3::from_array(planet.atmo_color));
        self.prog_atmo_halo.set_vec3(
            &self.gl,
            "uSunsetColor",
            Vec3::from_array(planet.atmo_sunset_color),
        );
        self.prog_atmo_halo
            .set_f32(&self.gl, "uDensity", planet.atmo_density);
        self.prog_atmo_halo.set_f32(&self.gl, "uFade", fade);
        self.draw_unit_sphere();
    }

    fn render_post_process(
        &mut self,
        width: i32,
        height: i32,
        bloom_strength: f32,
        galaxy_alpha: f32,
    ) {
        let Some(t) = &self.targets else {
            return;
        };
        self.state.set_depth_test(false);
        self.state.set_depth_mask(false);
        self.state.set_cull_face(false);
        self.state.set_blend(false);
        self.empty_vao.bind();

        // 1. Bright-pass into bloom_fbo_a
        self.gl
            .bind_framebuffer(Gl::FRAMEBUFFER, Some(t.bloom_fbo_a.framebuffer.raw()));
        self.gl.viewport(0, 0, t.bloom_w, t.bloom_h);
        self.prog_bloom_bright.bind(&mut self.state);
        self.gl.active_texture(Gl::TEXTURE0);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(t.scene_fbo.texture.raw()));
        self.prog_bloom_bright.set_i32(&self.gl, "uScene", 0);
        self.prog_bloom_bright
            .set_f32(&self.gl, "uThreshold", 0.72 - galaxy_alpha * 0.25);
        self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        // 2. Separable Gaussian blur (2 ping-pong passes)
        self.prog_bloom_blur.bind(&mut self.state);
        self.prog_bloom_blur.set_i32(&self.gl, "uTex", 0);
        for _ in 0..2 {
            // Horizontal: A -> B
            self.gl
                .bind_framebuffer(Gl::FRAMEBUFFER, Some(t.bloom_fbo_b.framebuffer.raw()));
            self.gl
                .bind_texture(Gl::TEXTURE_2D, Some(t.bloom_fbo_a.texture.raw()));
            self.prog_bloom_blur
                .set_vec2(&self.gl, "uDir", 1.0 / (t.bloom_w as f32), 0.0);
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

            // Vertical: B -> A
            self.gl
                .bind_framebuffer(Gl::FRAMEBUFFER, Some(t.bloom_fbo_a.framebuffer.raw()));
            self.gl
                .bind_texture(Gl::TEXTURE_2D, Some(t.bloom_fbo_b.texture.raw()));
            self.prog_bloom_blur
                .set_vec2(&self.gl, "uDir", 0.0, 1.0 / (t.bloom_h as f32));
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        }

        // 3. Final ACES Filmic Composite to default canvas framebuffer
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        self.gl.viewport(0, 0, width, height);
        self.prog_composite.bind(&mut self.state);
        self.gl.active_texture(Gl::TEXTURE0);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(t.scene_fbo.texture.raw()));
        self.gl.active_texture(Gl::TEXTURE1);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(t.bloom_fbo_a.texture.raw()));
        self.prog_composite.set_i32(&self.gl, "uScene", 0);
        self.prog_composite.set_i32(&self.gl, "uBloom", 1);
        self.prog_composite
            .set_f32(&self.gl, "uExposure", 1.08 + galaxy_alpha * 0.28);
        self.prog_composite
            .set_f32(&self.gl, "uBloomStrength", bloom_strength);
        self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Planet axial tilt + spin rotation matrix in `f64`.
pub fn planet_rotation_mat3_d(planet: &PlanetDef, sim_time: f64) -> DMat3 {
    let tilt = DMat3::from_rotation_z(planet.axial_tilt);
    let spin = DMat3::from_rotation_y(planet.rotation_angle(sim_time));
    tilt * spin
}

/// Planet rotation in both simulation `f64` space and render `f32` space.
fn planet_rotation_pair(planet: &PlanetDef, sim_time: f64) -> (DMat3, Mat3) {
    let rot_d = planet_rotation_mat3_d(planet, sim_time);
    let rot_f = Mat3::from_cols(
        rot_d.x_axis.as_vec3(),
        rot_d.y_axis.as_vec3(),
        rot_d.z_axis.as_vec3(),
    );
    (rot_d, rot_f)
}

fn upload_stars(gl: &Gl, stars: &[GalaxyStar]) -> Result<Mesh, String> {
    let mut data = Vec::with_capacity(stars.len() * gl::STAR_LAYOUT.floats_per_vertex);
    for s in stars {
        data.extend_from_slice(&s.pos_ly);
        data.extend_from_slice(&s.color);
        data.push(s.size);
        data.push(s.brightness);
    }
    Mesh::upload(gl, &data, &gl::STAR_LAYOUT, None, "stars")
}

fn upload_nebulae(gl: &Gl, nebulae: &[GalaxyNebula]) -> Result<Mesh, String> {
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

fn build_uv_sphere(gl: &Gl, segs: usize, rings: usize) -> Result<Mesh, String> {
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

fn collect_orbit_path_vertices(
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

fn build_orbit_path_mesh(gl: &Gl, vertices: &[[f32; 3]]) -> Result<Mesh, String> {
    let mut data = Vec::with_capacity(vertices.len() * gl::ORBIT_LAYOUT.floats_per_vertex);
    for vertex in vertices {
        data.extend_from_slice(vertex);
    }
    Mesh::upload(gl, &data, &gl::ORBIT_LAYOUT, None, "orbit paths")
}

fn ring_indices(segs: usize) -> Vec<u16> {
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

fn build_ring_mesh(gl: &Gl, inner: f32, outer: f32, segs: usize) -> Result<Mesh, String> {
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

    #[test]
    fn ring_cache_key_quantizes_bounds_stably() {
        assert_eq!(ring_cache_key(1.25, 2.5), (1250, 2500));
        assert_eq!(ring_cache_key(1.2504, 2.4996), ring_cache_key(1.25, 2.5));
        assert_ne!(ring_cache_key(1.25, 2.5), ring_cache_key(1.26, 2.5));
        assert_ne!(ring_cache_key(1.25, 2.5), ring_cache_key(1.25, 2.51));
    }
}
