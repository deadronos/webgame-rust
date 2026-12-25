//! WebGL2 renderer orchestration and frame passes.
//!
//! `Renderer` consumes a neutral `sim::frame::RenderFrame`, owns the renderer's GL state and
//! render targets through `render::gl`, and executes the sky/galaxy, star-system,
//! focused-planet, and HDR composite passes. It never reads camera controller input or
//! shortcut state. Low-level GL wrappers live in `render::gl`, mesh builders in
//! `render::meshes`, terrain LOD GPU upload in `render::terrain`, and composed shader
//! sources in `render::shaders`.

use glam::{DMat3, DVec3, Mat3, Mat4, Vec3};
use web_sys::WebGl2RenderingContext as Gl;

use self::gl::{ColorFbo, GlState, Mesh, Program, Renderbuffer, VertexArray};
use self::meshes::{
    ORBIT_PATH_SAMPLES, OrbitPathRange, build_orbit_path_mesh, build_uv_sphere,
    collect_orbit_path_vertices, upload_nebulae, upload_stars,
};
use self::resources::{PostProcessTargets, RingMeshCache};
use self::terrain::PlanetQuadtree;
use crate::sim::frame::RenderFrame;
use crate::sim::lod::{BodyKey, FOCUS_RETENTION_SECONDS, LodFrame, LodTracker};
use crate::sim::math::smoothstep;
use crate::sim::quality::{
    QualityProfile, QualitySettings, QualityTier, RenderCapabilities, RenderQualityStatus,
    scaled_draw_count,
};
use crate::sim::scale::{self, ScaleSample};
use crate::sim::transform::planet_rotation_pair;
use crate::sim::universe::{GalaxyUniverse, PlanetDef, StarSystem};

mod gl;
mod meshes;
mod resources;
mod shaders;
mod terrain;

pub struct Renderer {
    gl: Gl,
    state: GlState,
    capabilities: RenderCapabilities,
    quality: QualitySettings,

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
    /// Previous focus bodies kept alive briefly so focus bobbing does not rebuild patch GPU data.
    retired_quadtrees: Vec<(PlanetQuadtree, f64)>,
    lod_tracker: LodTracker,
    last_real_time: Option<f64>,
    body_positions_scratch: Vec<DVec3>,
    planet_order_scratch: Vec<(usize, f64)>,
    destroyed: bool,
    pub active_patches: usize,
    pub max_lod_depth: u8,
}

impl Renderer {
    pub fn new(gl: Gl, universe: &GalaxyUniverse) -> Result<Self, String> {
        // Detect device capabilities explicitly: float render targets enable the HDR path;
        // otherwise the renderer uses the RGBA8 LDR fallback. MAX_TEXTURE_SIZE bounds targets.
        let float_render_targets = gl
            .get_extension("EXT_color_buffer_float")
            .ok()
            .flatten()
            .is_some();
        let max_texture_size = gl
            .get_parameter(Gl::MAX_TEXTURE_SIZE)
            .ok()
            .and_then(|value| value.as_f64());
        let capabilities = RenderCapabilities::detect(max_texture_size, float_render_targets);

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
            capabilities,
            quality: QualitySettings::new(),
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
            retired_quadtrees: Vec::new(),
            lod_tracker: LodTracker::new(),
            last_real_time: None,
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
        for (mut quadtree, _) in self.retired_quadtrees.drain(..) {
            quadtree.destroy();
        }
        self.empty_vao.destroy();
    }

    /// Select a quality tier. Tier-dependent GPU caches (the focused and retained quadtrees) are
    /// destroyed so the next frame rebuilds them with the new patch grid resolution and budgets.
    pub fn set_quality_tier(&mut self, tier: QualityTier) {
        if self.quality.set_tier(tier) {
            if let Some(mut quadtree) = self.quadtree.take() {
                quadtree.destroy();
            }
            for (mut quadtree, _) in self.retired_quadtrees.drain(..) {
                quadtree.destroy();
            }
            self.active_patches = 0;
            self.max_lod_depth = 0;
        }
    }

    /// Feed one sanitized wall-clock frame interval into the adaptive quality controller.
    pub fn record_frame_time_ms(&mut self, frame_ms: f64) {
        self.quality.record_frame_ms(frame_ms);
    }

    /// Current quality tier, effective render scale, adaptive state, and detected capabilities.
    pub fn quality_status(&self) -> RenderQualityStatus {
        let effective = self.quality.effective_profile();
        RenderQualityStatus {
            tier: self.quality.tier(),
            render_scale: effective.render_scale,
            adaptive_scale: self.quality.adaptive_scale(),
            adaptive_state: self.quality.adaptive_state(),
            frame_time_ms: self.quality.smoothed_frame_ms(),
            hdr_enabled: self.capabilities.hdr_enabled(),
            max_texture_size: self.capabilities.max_texture_size,
        }
    }

    fn ensure_targets(&mut self, width: i32, height: i32, bloom_scale: f64) -> Result<(), String> {
        let w = width.max(2);
        let h = height.max(2);
        let bloom_scale = if bloom_scale.is_finite() {
            bloom_scale.clamp(0.05, 1.0)
        } else {
            0.5
        };
        let (bloom_w, bloom_h) = self.capabilities.clamp_target_size(
            ((w as f64) * bloom_scale).round() as i32,
            ((h as f64) * bloom_scale).round() as i32,
        );
        if let Some(t) = &self.targets
            && t.width == w
            && t.height == h
            && t.bloom_w == bloom_w
            && t.bloom_h == bloom_h
        {
            return Ok(());
        }
        // Dropping the previous targets releases their framebuffers, textures, and renderbuffer.
        self.targets = None;

        let (internal_fmt, pixel_type) = if self.capabilities.float_render_targets {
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
        let effective = self.quality.effective_profile();
        let (render_w, render_h) =
            self.capabilities
                .scene_size(frame.width, frame.height, effective.render_scale);
        self.ensure_targets(render_w, render_h, effective.bloom_scale)?;

        let dt = match self.last_real_time {
            Some(previous) if frame.real_time >= previous && frame.real_time - previous < 1.0 => {
                frame.real_time - previous
            }
            _ => 0.0,
        };
        self.last_real_time = Some(frame.real_time);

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

        // - Near/far planet LOD handoff: continuous distance blend plus focus-change fade and
        //   quadtree residency hysteresis (see `sim::lod`). Gas giants stay on the distant path.
        let lod = self.lod_tracker.update(
            BodyKey {
                system_index: frame.system_index,
                planet_index: frame.planet_index,
            },
            dist_radii,
            focused_planet.archetype,
            dt,
        );
        let near_alpha = lod.near_alpha as f32;
        let near_active = near_alpha > 0.0005;
        self.prepare_quadtree(frame, focused_planet, &lod, dt, &effective)?;

        // Sun direction from focused planet
        let sun_dir_from_planet = (-focused_planet_pos_au).normalize_or_zero();
        let planet_up_at_cam = frame.cam_rel_planet_radii.normalize_or_zero();

        // Camera view matrix (rotation only — all positions are camera-relative for zero jitter!)
        let view_rot = Mat4::look_to_rh(
            Vec3::ZERO,
            frame.cam_forward.as_vec3(),
            frame.cam_up.as_vec3(),
        );
        let aspect = (render_w.max(1) as f32) / (render_h.max(1) as f32);
        let fov = frame.fov_y_rad as f32;

        // Bind offscreen HDR/LDR scene framebuffer at the effective internal render size.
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
        self.gl.viewport(0, 0, render_w, render_h);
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
        self.prog_sky_dome
            .set_f32(&self.gl, "uSkyDetail", effective.sky_detail as f32);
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
            self.prog_sky_star
                .set_f32(&self.gl, "uPointClamp", effective.sky_point_clamp);
            let sky_star_count = scaled_draw_count(
                self.sky_star_mesh.vertex_count(),
                effective.sky_star_fraction,
            );
            self.sky_star_mesh
                .draw_arrays_count(Gl::POINTS, 0, sky_star_count);
        }

        // 1C: Full 3D Spiral Galaxy (procedural stars + hero landmarks + nebulae) when zooming out of a star system!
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
                .set_f32(&self.gl, "uViewportHeight", render_h as f32);
            self.prog_galaxy_nebula.set_f32(
                &self.gl,
                "uPointScale",
                effective.nebula_point_scale as f32,
            );
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uPointClamp", effective.nebula_point_clamp);
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uAlpha", galaxy_alpha);
            let nebula_count = scaled_draw_count(
                self.galaxy_nebula_mesh.vertex_count(),
                effective.nebula_fraction,
            );
            self.galaxy_nebula_mesh
                .draw_arrays_count(Gl::POINTS, 0, nebula_count);

            // Procedural spiral galaxy stars plus hero-system landmark stars
            self.prog_galaxy_star.bind(&mut self.state);
            self.prog_galaxy_star
                .set_mat4(&self.gl, "uViewProj", &vp_sky);
            self.prog_galaxy_star
                .set_vec3(&self.gl, "uCamPos", galaxy_cam_ly.as_vec3());
            self.prog_galaxy_star.set_f32(
                &self.gl,
                "uPointScale",
                (render_h as f32 / 900.0).clamp(0.7, 2.2) * 3.1 * effective.point_scale as f32,
            );
            self.prog_galaxy_star
                .set_f32(&self.gl, "uPointClamp", effective.point_clamp);
            self.prog_galaxy_star
                .set_f32(&self.gl, "uAlpha", galaxy_alpha);
            // Ornament clock: decorative galaxy-star twinkle continues while world time is paused.
            self.prog_galaxy_star
                .set_f32(&self.gl, "uTime", frame.visual_time as f32);
            let star_count = scaled_draw_count(
                self.galaxy_star_mesh.vertex_count(),
                effective.star_fraction,
            );
            self.galaxy_star_mesh
                .draw_arrays_count(Gl::POINTS, 0, star_count);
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
                    let is_focused = body_idx == frame.planet_index;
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
                // Once Pass 3 owns the focused planet (including the far-sphere base during the
                // handoff band), skip it here so it is never drawn twice.
                if near_active && idx == frame.planet_index {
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
        // PASS 3: FOCUSED PLANET LOD HANDOFF + QUADTREE + CLOUDS + RINGS + ATMO HALO
        // =========================================================================
        if near_active {
            let (rot_d, rot_f) = planet_rotation_pair(focused_planet, frame.sim_time);
            // Camera position in planet-local (unrotated body-fixed) normalized coordinates
            let cam_body_local = rot_d.transpose() * frame.cam_rel_planet_radii;

            // Ultra-tight depth buffer tuned to current altitude (zero z-fighting at 10m or 100,000km!)
            let near_p = (alt_radii * 0.08).clamp(0.00004, 0.08) as f32;
            let far_p = (dist_radii + 8.5) as f32;
            let proj_p = Mat4::perspective_rh(fov, aspect, near_p, far_p);
            let vp_p = proj_p * view_rot;
            let planet_offset_f = (-frame.cam_rel_planet_radii).as_vec3();

            self.gl.clear(Gl::DEPTH_BUFFER_BIT);
            self.state.set_depth_test(true);
            self.state.set_depth_mask(true);
            self.state.set_depth_func(Gl::LEQUAL);
            self.state.set_cull_face(true);
            self.state.set_cull_mode(Gl::BACK);
            self.state.set_blend(false);

            // 3A: Distant-sphere base while the near terrain fades in. The far sphere is opaque
            // and the quadtree is then blended over it with `near_alpha`; clearing the base
            // sphere depth lets terrain below the smooth proxy show through while preserving the
            // proxy color underneath for an exact crossfade.
            if near_alpha < 0.999 {
                self.draw_planet_sphere(
                    focused_planet,
                    &vp_p,
                    &rot_f,
                    planet_offset_f,
                    1.0,
                    sun_dir_from_planet.as_vec3(),
                    system.star_color,
                    frame.sim_time,
                );
                self.gl.clear(Gl::DEPTH_BUFFER_BIT);
            }

            // 3B: Draw all visible Quadtree terrain patches (crossfading with near_alpha)
            self.state.set_depth_test(true);
            self.state.set_depth_mask(true);
            self.state.set_depth_func(Gl::LEQUAL);
            self.state.set_cull_face(true);
            self.state.set_cull_mode(Gl::BACK);
            let blend_terrain = near_alpha < 0.999;
            self.state.set_blend(blend_terrain);
            if blend_terrain {
                self.state
                    .set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
            }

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
            self.prog_terrain
                .set_f32(&self.gl, "uTerrainDetail", effective.terrain_detail as f32);
            self.prog_terrain.set_f32(
                &self.gl,
                "uTerrainBump",
                if effective.terrain_bump { 1.0 } else { 0.0 },
            );
            self.prog_terrain.set_f32(&self.gl, "uAlpha", near_alpha);

            let gl = &self.gl;
            let prog_terrain = &self.prog_terrain;
            let state = &mut self.state;
            if let Some(qt) = &mut self.quadtree {
                let idx_count = qt.index_count();
                qt.for_each_visible(cam_body_local, |patch_mesh, center_local, visual| {
                    // EXACT f64 subtraction before converting to f32 -> ZERO jitter at 10m altitude!
                    let patch_world = rot_d * center_local;
                    let offset_cam = (patch_world - frame.cam_rel_planet_radii).as_vec3();
                    let final_alpha = near_alpha * visual.alpha;
                    if visual.overlay {
                        // Fading parent patch blends over its children without depth writes.
                        state.set_depth_test(false);
                        state.set_depth_mask(false);
                        state.set_blend(true);
                        state.set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                    } else if final_alpha >= 0.999 {
                        state.set_depth_test(true);
                        state.set_depth_mask(true);
                        state.set_blend(false);
                    } else {
                        state.set_depth_test(true);
                        state.set_depth_mask(true);
                        state.set_blend(true);
                        state.set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                    }
                    prog_terrain.set_f32(gl, "uAlpha", final_alpha);
                    prog_terrain.set_vec3(gl, "uPatchOffsetCam", offset_cam);
                    patch_mesh.draw_elements_u16_count(Gl::TRIANGLES, idx_count);
                });
                self.active_patches = qt.active_patch_count;
                self.max_lod_depth = qt.max_active_depth;
            } else {
                self.active_patches = 0;
                self.max_lod_depth = 0;
            }

            // Restore the opaque terrain baseline for cloud/ring/halo passes.
            self.state.set_depth_test(true);
            self.state.set_depth_mask(true);
            self.state.set_depth_func(Gl::LEQUAL);
            self.state.set_cull_face(true);
            self.state.set_cull_mode(Gl::BACK);
            self.state.set_blend(false);

            let pass_state = self.state.snapshot();

            // 3C: Animated Orbital Cloud Layer (present on both near and far paths; parts
            // smoothly as you descend beneath the cloud deck!)
            if focused_planet.has_clouds {
                self.draw_cloud_layer(
                    focused_planet,
                    &vp_p,
                    &rot_f,
                    planet_offset_f,
                    1.0,
                    alt_radii,
                    frame.sim_time,
                    sun_dir_from_planet.as_vec3(),
                    system.star_color,
                );
            }

            // 3D: Planetary Rings (visible both from orbit AND arching overhead from the planet's surface!)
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

            // 3E: Outer Atmospheric Limb Halo (rendered when outside the atmosphere shell)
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
            effective.bloom_iterations,
            frame.bloom_strength,
            galaxy_alpha,
        );
        Ok(())
    }

    /// Reconcile quadtree GPU resources with the LOD tracker: preload ahead of the blend band,
    /// keep resources through the eviction hysteresis gap, retain previous focus bodies for a
    /// short reversal window, and advance terrain patch crossfades with wall-clock `dt`.
    fn prepare_quadtree(
        &mut self,
        frame: &RenderFrame,
        focused_planet: &PlanetDef,
        lod: &LodFrame,
        dt: f64,
        quality: &QualityProfile,
    ) -> Result<(), String> {
        let key = lod.key;
        let patch_grid_res = quality.patch_grid_res;
        if dt > 0.0 {
            for (_, remaining) in &mut self.retired_quadtrees {
                *remaining = (*remaining - dt).max(0.0);
            }
        }
        self.retired_quadtrees.retain_mut(|(qt, remaining)| {
            if *remaining <= 0.0 || qt.grid_res() != patch_grid_res {
                qt.destroy();
                false
            } else {
                true
            }
        });

        let current_matches = self.quadtree.as_ref().is_some_and(|qt| {
            qt.system_index == key.system_index
                && qt.planet_index == key.planet_index
                && qt.grid_res() == patch_grid_res
        });

        if lod.quadtree_resident {
            if !current_matches {
                let retired_pos = self.retired_quadtrees.iter().position(|(qt, _)| {
                    qt.system_index == key.system_index && qt.planet_index == key.planet_index
                });
                if let Some(pos) = retired_pos {
                    let (reused, _) = self.retired_quadtrees.remove(pos);
                    if let Some(old) = self.quadtree.take() {
                        if old.grid_res() == patch_grid_res {
                            self.retired_quadtrees.push((old, FOCUS_RETENTION_SECONDS));
                        } else {
                            drop(old);
                        }
                    }
                    self.quadtree = Some(reused);
                } else {
                    if let Some(old) = self.quadtree.take() {
                        if old.grid_res() == patch_grid_res {
                            self.retired_quadtrees.push((old, FOCUS_RETENTION_SECONDS));
                        } else {
                            drop(old);
                        }
                    }
                    let gl = self.gl.clone();
                    self.quadtree = Some(PlanetQuadtree::new(
                        &gl,
                        key.system_index,
                        key.planet_index,
                        focused_planet,
                        patch_grid_res,
                    )?);
                }
            }
        } else if let Some(old) = self.quadtree.take() {
            let old_key = BodyKey {
                system_index: old.system_index,
                planet_index: old.planet_index,
            };
            if lod.previous_focus == Some(old_key)
                && lod.previous_retention > 0.0
                && old.grid_res() == patch_grid_res
            {
                self.retired_quadtrees.push((old, lod.previous_retention));
            } else {
                // Outside the retention window / eviction hysteresis: drop frees every GPU mesh.
                drop(old);
            }
        }

        while self.retired_quadtrees.len() > 2 {
            let (mut oldest, _) = self.retired_quadtrees.remove(0);
            oldest.destroy();
        }

        let near_active = lod.near_alpha > 0.0005;
        if let Some(qt) = &mut self.quadtree
            && qt.system_index == frame.system_index
            && qt.planet_index == frame.planet_index
            && (lod.quadtree_resident || near_active)
        {
            let (rot_d, _) = planet_rotation_pair(focused_planet, frame.sim_time);
            let cam_body_local = rot_d.transpose() * frame.cam_rel_planet_radii;
            let gl = self.gl.clone();
            qt.update(
                &gl,
                focused_planet,
                cam_body_local,
                dt,
                quality.max_patch_builds,
                quality.max_quadtree_depth,
            )?;
        }
        Ok(())
    }

    /// Draw the procedural distant-planet sphere with the supplied projection and pose.
    /// Shared by non-focused bodies and the focused far-sphere base during LOD handoff.
    #[allow(clippy::too_many_arguments)]
    fn draw_planet_sphere(
        &mut self,
        p: &PlanetDef,
        view_proj: &Mat4,
        rot_f: &Mat3,
        offset: Vec3,
        radius: f32,
        sun_dir: Vec3,
        star_color: [f32; 3],
        sim_time: f64,
    ) {
        self.state.set_cull_face(true);
        self.state.set_cull_mode(Gl::BACK);
        self.state.set_blend(false);
        self.state.set_depth_mask(true);

        self.prog_distant_planet.bind(&mut self.state);
        self.prog_distant_planet
            .set_mat4(&self.gl, "uViewProj", view_proj);
        self.prog_distant_planet
            .set_mat3(&self.gl, "uPlanetRot", rot_f);
        self.prog_distant_planet
            .set_vec3(&self.gl, "uOffset", offset);
        self.prog_distant_planet
            .set_f32(&self.gl, "uRadius", radius);
        self.prog_distant_planet
            .set_vec3(&self.gl, "uSunDir", sun_dir);
        self.prog_distant_planet
            .set_vec3(&self.gl, "uSunColor", Vec3::from_array(star_color));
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
            .set_f32(&self.gl, "uTime", sim_time as f32);
        self.prog_distant_planet
            .set_f32(&self.gl, "uSeed", (p.seed % 10000) as f32);

        self.draw_unit_sphere();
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

        self.draw_planet_sphere(
            p,
            vp_sys,
            &rot_f,
            offset,
            radius,
            sun_dir,
            system.star_color,
            frame.sim_time,
        );

        let solid_state = self.state.snapshot();
        if p.has_clouds {
            let local_alt = ((offset.length() / radius.max(1e-9)) as f64 - 1.0).max(0.0);
            self.draw_cloud_layer(
                p,
                vp_sys,
                &rot_f,
                offset,
                radius,
                local_alt,
                frame.sim_time,
                sun_dir,
                system.star_color,
            );
        }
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

    /// Shared animated cloud-deck pass used by both the focused near/far handoff path and
    /// non-focused distant planets so clouds never disappear at a LOD or focus boundary.
    #[allow(clippy::too_many_arguments)]
    fn draw_cloud_layer(
        &mut self,
        planet: &PlanetDef,
        view_proj: &Mat4,
        rot_f: &Mat3,
        offset: Vec3,
        base_radius: f32,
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
        let cloud_r = base_radius * (1.0 + (planet.max_terrain_relief * 2.25) as f32);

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

    /// Shared planetary ring pass used by both near/far handoff and distant planet paths.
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
        blur_iterations: u8,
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

        // 2. Separable Gaussian blur (quality-controlled ping-pong iterations)
        self.prog_bloom_blur.bind(&mut self.state);
        self.prog_bloom_blur.set_i32(&self.gl, "uTex", 0);
        for _ in 0..blur_iterations.clamp(1, 3) {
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
