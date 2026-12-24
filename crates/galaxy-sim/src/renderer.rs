use std::collections::HashMap;

use glam::{DMat3, DVec3, Mat3, Mat4, Vec3};
use web_sys::{
    WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer, WebGlProgram, WebGlRenderbuffer,
    WebGlTexture, WebGlUniformLocation, WebGlVertexArrayObject,
};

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

struct GlProgram {
    gl: Gl,
    program: WebGlProgram,
    destroyed: bool,
}

impl GlProgram {
    fn compile(gl: &Gl, vs_src: &str, fs_src: &str) -> Result<Self, String> {
        let vs = compile_shader(gl, Gl::VERTEX_SHADER, vs_src)?;
        let fs = match compile_shader(gl, Gl::FRAGMENT_SHADER, fs_src) {
            Ok(shader) => shader,
            Err(err) => {
                gl.delete_shader(Some(&vs));
                return Err(err);
            }
        };
        let program = match gl.create_program() {
            Some(program) => program,
            None => {
                gl.delete_shader(Some(&vs));
                gl.delete_shader(Some(&fs));
                return Err("Unable to create WebGLProgram".to_string());
            }
        };
        gl.attach_shader(&program, &vs);
        gl.attach_shader(&program, &fs);
        gl.link_program(&program);

        let linked = gl
            .get_program_parameter(&program, Gl::LINK_STATUS)
            .as_bool()
            .unwrap_or(false);
        gl.delete_shader(Some(&vs));
        gl.delete_shader(Some(&fs));
        if !linked {
            let log = gl.get_program_info_log(&program).unwrap_or_default();
            gl.delete_program(Some(&program));
            return Err(format!("Shader link error: {log}"));
        }
        Ok(Self {
            gl: gl.clone(),
            program,
            destroyed: false,
        })
    }

    fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_program(Some(&self.program));
    }

    #[inline]
    fn bind(&self, gl: &Gl) {
        gl.use_program(Some(&self.program));
    }

    #[inline]
    fn loc(&self, gl: &Gl, name: &str) -> Option<WebGlUniformLocation> {
        gl.get_uniform_location(&self.program, name)
    }

    fn set_mat4(&self, gl: &Gl, name: &str, m: &Mat4) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform_matrix4fv_with_f32_array(Some(&l), false, &m.to_cols_array());
        }
    }

    fn set_mat3(&self, gl: &Gl, name: &str, m: &Mat3) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform_matrix3fv_with_f32_array(Some(&l), false, &m.to_cols_array());
        }
    }

    fn set_vec3(&self, gl: &Gl, name: &str, v: Vec3) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform3f(Some(&l), v.x, v.y, v.z);
        }
    }

    fn set_vec2(&self, gl: &Gl, name: &str, x: f32, y: f32) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform2f(Some(&l), x, y);
        }
    }

    fn set_f32(&self, gl: &Gl, name: &str, v: f32) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform1f(Some(&l), v);
        }
    }

    fn set_i32(&self, gl: &Gl, name: &str, v: i32) {
        if let Some(l) = self.loc(gl, name) {
            gl.uniform1i(Some(&l), v);
        }
    }
}

fn compile_shader(gl: &Gl, shader_type: u32, source: &str) -> Result<web_sys::WebGlShader, String> {
    let shader = gl
        .create_shader(shader_type)
        .ok_or_else(|| "Unable to create shader".to_string())?;
    gl.shader_source(&shader, source);
    gl.compile_shader(&shader);
    if !gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        let log = gl.get_shader_info_log(&shader).unwrap_or_default();
        gl.delete_shader(Some(&shader));
        return Err(format!("Shader compile error: {log}"));
    }
    Ok(shader)
}

impl Drop for GlProgram {
    fn drop(&mut self) {
        self.destroy();
    }
}

struct MeshGpu {
    gl: Gl,
    vao: WebGlVertexArrayObject,
    _vbo: WebGlBuffer,
    _ibo: Option<WebGlBuffer>,
    count: i32,
    destroyed: bool,
}

impl MeshGpu {
    fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_vertex_array(Some(&self.vao));
        self.gl.delete_buffer(Some(&self._vbo));
        if let Some(ibo) = &self._ibo {
            self.gl.delete_buffer(Some(ibo));
        }
    }
}

impl Drop for MeshGpu {
    fn drop(&mut self) {
        self.destroy();
    }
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
    entries: HashMap<(i32, i32), MeshGpu>,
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

    fn get(&self, inner: f32, outer: f32) -> Option<&MeshGpu> {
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

struct ColorFbo {
    gl: Gl,
    framebuffer: WebGlFramebuffer,
    texture: WebGlTexture,
}

impl ColorFbo {
    fn new(
        gl: &Gl,
        w: i32,
        h: i32,
        internal_fmt: i32,
        pixel_type: u32,
        label: &str,
    ) -> Result<Self, String> {
        let framebuffer = gl
            .create_framebuffer()
            .ok_or_else(|| format!("Failed to create {label} framebuffer"))?;
        let texture = match gl.create_texture() {
            Some(texture) => texture,
            None => {
                gl.delete_framebuffer(Some(&framebuffer));
                return Err(format!("Failed to create {label} texture"));
            }
        };

        let setup = (|| -> Result<(), String> {
            gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
            gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
                Gl::TEXTURE_2D,
                0,
                internal_fmt,
                w,
                h,
                0,
                Gl::RGBA,
                pixel_type,
                None,
            )
            .map_err(|e| format!("{label} tex_image_2d failed: {e:?}"))?;
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, Gl::LINEAR as i32);
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE as i32);
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE as i32);

            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&framebuffer));
            gl.framebuffer_texture_2d(
                Gl::FRAMEBUFFER,
                Gl::COLOR_ATTACHMENT0,
                Gl::TEXTURE_2D,
                Some(&texture),
                0,
            );
            check_framebuffer_complete(gl, &framebuffer, label)?;
            Ok(())
        })();

        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.bind_texture(Gl::TEXTURE_2D, None);
        if let Err(err) = setup {
            gl.delete_framebuffer(Some(&framebuffer));
            gl.delete_texture(Some(&texture));
            return Err(err);
        }
        Ok(Self {
            gl: gl.clone(),
            framebuffer,
            texture,
        })
    }
}

impl Drop for ColorFbo {
    fn drop(&mut self) {
        self.gl.delete_framebuffer(Some(&self.framebuffer));
        self.gl.delete_texture(Some(&self.texture));
    }
}

struct DepthRenderbuffer {
    gl: Gl,
    renderbuffer: WebGlRenderbuffer,
}

impl DepthRenderbuffer {
    fn new(gl: &Gl, w: i32, h: i32) -> Result<Self, String> {
        let renderbuffer = gl
            .create_renderbuffer()
            .ok_or_else(|| "Failed to create depth renderbuffer".to_string())?;
        gl.bind_renderbuffer(Gl::RENDERBUFFER, Some(&renderbuffer));
        gl.renderbuffer_storage(Gl::RENDERBUFFER, Gl::DEPTH_COMPONENT24, w, h);
        gl.bind_renderbuffer(Gl::RENDERBUFFER, None);
        Ok(Self {
            gl: gl.clone(),
            renderbuffer,
        })
    }
}

impl Drop for DepthRenderbuffer {
    fn drop(&mut self) {
        self.gl.delete_renderbuffer(Some(&self.renderbuffer));
    }
}

fn check_framebuffer_complete(
    gl: &Gl,
    framebuffer: &WebGlFramebuffer,
    label: &str,
) -> Result<(), String> {
    gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(framebuffer));
    let status = gl.check_framebuffer_status(Gl::FRAMEBUFFER);
    if status != Gl::FRAMEBUFFER_COMPLETE {
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        return Err(format!(
            "{label} framebuffer is incomplete (WebGL status 0x{status:04x})"
        ));
    }
    Ok(())
}

struct PostProcessTargets {
    width: i32,
    height: i32,
    scene_fbo: ColorFbo,
    _scene_depth: DepthRenderbuffer,
    bloom_fbo_a: ColorFbo,
    bloom_fbo_b: ColorFbo,
    bloom_w: i32,
    bloom_h: i32,
}

pub struct Renderer {
    gl: Gl,
    use_hdr_float: bool,

    prog_galaxy_star: GlProgram,
    prog_galaxy_nebula: GlProgram,
    prog_sky_dome: GlProgram,
    prog_sky_star: GlProgram,
    prog_star_surface: GlProgram,
    prog_corona: GlProgram,
    prog_orbit_line: GlProgram,
    prog_terrain: GlProgram,
    prog_distant_planet: GlProgram,
    prog_cloud: GlProgram,
    prog_atmo_halo: GlProgram,
    prog_ring: GlProgram,
    prog_bloom_bright: GlProgram,
    prog_bloom_blur: GlProgram,
    prog_composite: GlProgram,

    galaxy_star_mesh: MeshGpu,
    galaxy_nebula_mesh: MeshGpu,
    sky_star_mesh: MeshGpu,
    unit_sphere: MeshGpu,
    orbit_path_mesh: MeshGpu,
    orbit_path_ranges: Vec<Vec<OrbitPathRange>>,
    ring_mesh_cache: RingMeshCache,
    empty_vao: WebGlVertexArrayObject,

    targets: Option<PostProcessTargets>,
    quadtree: Option<PlanetQuadtree>,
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
            GlProgram::compile(&gl, shaders::GALAXY_STAR_VS, shaders::GALAXY_STAR_FS)?;
        let prog_galaxy_nebula =
            GlProgram::compile(&gl, shaders::GALAXY_NEBULA_VS, shaders::GALAXY_NEBULA_FS)?;
        let prog_sky_dome = GlProgram::compile(&gl, shaders::SKY_DOME_VS, shaders::SKY_DOME_FS)?;
        let prog_sky_star = GlProgram::compile(&gl, shaders::SKY_STAR_VS, shaders::SKY_STAR_FS)?;
        let prog_star_surface =
            GlProgram::compile(&gl, shaders::STAR_SURFACE_VS, shaders::STAR_SURFACE_FS)?;
        let prog_corona = GlProgram::compile(&gl, shaders::CORONA_VS, shaders::CORONA_FS)?;
        let prog_orbit_line =
            GlProgram::compile(&gl, shaders::ORBIT_LINE_VS, shaders::ORBIT_LINE_FS)?;
        let prog_terrain = GlProgram::compile(&gl, shaders::TERRAIN_VS, shaders::TERRAIN_FS)?;
        let prog_distant_planet =
            GlProgram::compile(&gl, shaders::DISTANT_PLANET_VS, shaders::DISTANT_PLANET_FS)?;
        let prog_cloud = GlProgram::compile(&gl, shaders::CLOUD_VS, shaders::CLOUD_FS)?;
        let prog_atmo_halo = GlProgram::compile(&gl, shaders::ATMO_HALO_VS, shaders::ATMO_HALO_FS)?;
        let prog_ring = GlProgram::compile(&gl, shaders::RING_VS, shaders::RING_FS)?;
        let prog_bloom_bright =
            GlProgram::compile(&gl, shaders::SKY_DOME_VS, shaders::BLOOM_BRIGHT_FS)?;
        let prog_bloom_blur =
            GlProgram::compile(&gl, shaders::SKY_DOME_VS, shaders::BLOOM_BLUR_FS)?;
        let prog_composite = GlProgram::compile(&gl, shaders::SKY_DOME_VS, shaders::COMPOSITE_FS)?;

        let galaxy_star_mesh = upload_stars(&gl, &universe.stars)?;
        let galaxy_nebula_mesh = upload_nebulae(&gl, &universe.nebulae)?;
        let sky_star_mesh = upload_stars(&gl, &universe.background_stars)?;
        let unit_sphere = build_uv_sphere(&gl, 96, 64)?;
        let (orbit_vertices, orbit_path_ranges) =
            collect_orbit_path_vertices(universe, ORBIT_PATH_SAMPLES);
        let orbit_path_mesh = build_orbit_path_mesh(&gl, &orbit_vertices)?;
        let empty_vao = gl
            .create_vertex_array()
            .ok_or_else(|| "Failed to create empty VAO".to_string())?;

        Ok(Self {
            gl,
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
        self.gl.delete_vertex_array(Some(&self.empty_vao));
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
        let scene_depth = DepthRenderbuffer::new(&self.gl, w, h)?;
        self.gl
            .bind_framebuffer(Gl::FRAMEBUFFER, Some(&scene_fbo.framebuffer));
        self.gl.framebuffer_renderbuffer(
            Gl::FRAMEBUFFER,
            Gl::DEPTH_ATTACHMENT,
            Gl::RENDERBUFFER,
            Some(&scene_depth.renderbuffer),
        );
        check_framebuffer_complete(&self.gl, &scene_fbo.framebuffer, "Scene HDR color+depth")?;
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);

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
        self.ensure_targets(frame.width, frame.height)?;

        let system = &universe.systems[frame.system_index];
        let focused_planet = &system.planets[frame.planet_index];
        let body_positions = scale::visual_body_positions_au(system, frame.sim_time);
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
        let scene_fbo = self.targets.as_ref().unwrap().scene_fbo.framebuffer.clone();
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&scene_fbo));
        self.gl.viewport(0, 0, frame.width, frame.height);
        self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
        self.gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);

        // =========================================================================
        // PASS 1: SKY DOME + DEEP SPACE STARS + SPIRAL GALAXY
        // =========================================================================
        let proj_sky = Mat4::perspective_rh(fov, aspect, 0.1, 300_000.0);
        let vp_sky = proj_sky * view_rot;

        self.gl.disable(Gl::DEPTH_TEST);
        self.gl.depth_mask(false);
        self.gl.disable(Gl::CULL_FACE);
        self.gl.disable(Gl::BLEND);

        // 1A: Sky Dome (Milky Way backdrop + Planetary Rayleigh/Mie Sky)
        self.prog_sky_dome.bind(&self.gl);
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
        self.gl.bind_vertex_array(Some(&self.empty_vao));
        self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        // 1B: Background parallax sky stars (dim during planetary daytime, bright at night & in space)
        let sun_elev = planet_up_at_cam.dot(sun_dir_from_planet) as f32;
        let day_dim = 1.0 - atmo_blend * smoothstep(-0.18, 0.25, sun_elev as f64) as f32 * 0.96;
        let sky_star_alpha = day_dim * (1.0 - galaxy_alpha * 0.72);
        if sky_star_alpha > 0.02 {
            self.gl.enable(Gl::BLEND);
            self.gl.blend_func(Gl::SRC_ALPHA, Gl::ONE);
            self.prog_sky_star.bind(&self.gl);
            self.prog_sky_star
                .set_mat4(&self.gl, "uViewProjNoTrans", &vp_sky);
            self.prog_sky_star
                .set_f32(&self.gl, "uAlpha", sky_star_alpha);
            // Ornament clock: decorative sky-star twinkle continues while world time is paused.
            self.prog_sky_star
                .set_f32(&self.gl, "uTime", frame.visual_time as f32);
            self.gl.bind_vertex_array(Some(&self.sky_star_mesh.vao));
            self.gl.draw_arrays(Gl::POINTS, 0, self.sky_star_mesh.count);
        }

        // 1C: Full 3D Spiral Galaxy (110,000 stars + 820 nebulae) when zooming out of a star system!
        if galaxy_alpha > 0.004 {
            // Deliberate stylized scale handoff from the system AU frame to the
            // galaxy light-year frame (see `scale` module); both passes share the
            // same viewing direction and crossfade over the handoff band.
            let galaxy_cam_ly = scale_sample.galaxy_cam_ly;

            self.gl.enable(Gl::BLEND);
            self.gl.blend_func(Gl::ONE, Gl::ONE);

            // Nebulae glow clouds first
            self.prog_galaxy_nebula.bind(&self.gl);
            self.prog_galaxy_nebula
                .set_mat4(&self.gl, "uViewProj", &vp_sky);
            self.prog_galaxy_nebula
                .set_vec3(&self.gl, "uCamPos", galaxy_cam_ly.as_vec3());
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uViewportHeight", frame.height as f32);
            self.prog_galaxy_nebula
                .set_f32(&self.gl, "uAlpha", galaxy_alpha);
            self.gl
                .bind_vertex_array(Some(&self.galaxy_nebula_mesh.vao));
            self.gl
                .draw_arrays(Gl::POINTS, 0, self.galaxy_nebula_mesh.count);

            // 110,000 Spiral galaxy stars
            self.prog_galaxy_star.bind(&self.gl);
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
            self.gl.bind_vertex_array(Some(&self.galaxy_star_mesh.vao));
            self.gl
                .draw_arrays(Gl::POINTS, 0, self.galaxy_star_mesh.count);
        }

        // =========================================================================
        // PASS 2: STAR SYSTEM (Star, Orbits, Distant Planets, Moons, Rings)
        // =========================================================================
        if system_alpha > 0.005 {
            self.gl.clear(Gl::DEPTH_BUFFER_BIT);
            self.gl.enable(Gl::DEPTH_TEST);
            self.gl.depth_mask(true);
            self.gl.depth_func(Gl::LEQUAL);
            self.gl.disable(Gl::BLEND);

            let sys_near = (dist_from_star_au * 0.0012).clamp(0.001, 0.25) as f32;
            let sys_far = (dist_from_star_au * 4.0 + 35.0).max(60.0) as f32;
            let proj_sys = Mat4::perspective_rh(fov, aspect, sys_near, sys_far);
            let vp_sys = proj_sys * view_rot;

            // 2A: Orbital path arcs (fade smoothly as you approach a planet or leave the system)
            let orbit_alpha = (smoothstep(3.5, 16.0, dist_radii) as f32) * system_alpha * 0.28;
            if frame.show_orbits && orbit_alpha > 0.005 {
                self.gl.enable(Gl::BLEND);
                self.gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                self.gl.depth_mask(false);
                self.prog_orbit_line.bind(&self.gl);
                self.gl.bind_vertex_array(Some(&self.orbit_path_mesh.vao));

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
                self.gl.depth_mask(true);
                self.gl.disable(Gl::BLEND);
            }

            // 2B: Blazing Star photosphere
            let star_rel = (-cam_pos_au).as_vec3();
            self.gl.enable(Gl::CULL_FACE);
            self.gl.cull_face(Gl::BACK);
            self.prog_star_surface.bind(&self.gl);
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
            self.gl.bind_vertex_array(Some(&self.unit_sphere.vao));
            self.gl.draw_elements_with_i32(
                Gl::TRIANGLES,
                self.unit_sphere.count,
                Gl::UNSIGNED_SHORT,
                0,
            );

            // 2C: Non-focused planets (and focused planet if in system view or Gas Giant)
            // Sort planets back-to-front so transparent rings & atmospheres blend cleanly
            let mut planet_order: Vec<(usize, f64)> = body_positions
                .iter()
                .enumerate()
                .map(|(i, pos)| (i, (*pos - cam_pos_au).length_squared()))
                .collect();
            planet_order.sort_by(|a, b| b.1.total_cmp(&a.1));

            for (idx, _) in planet_order {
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
            self.gl.disable(Gl::CULL_FACE);
            self.gl.enable(Gl::BLEND);
            self.gl.blend_func(Gl::ONE, Gl::ONE);
            self.gl.depth_mask(false);
            self.prog_corona.bind(&self.gl);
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
            self.gl.bind_vertex_array(Some(&self.empty_vao));
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 6);
            self.gl.depth_mask(true);
            self.gl.disable(Gl::BLEND);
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

            let rot_d = planet_rotation_mat3_d(focused_planet, frame.sim_time);
            let rot_f = Mat3::from_cols(
                rot_d.x_axis.as_vec3(),
                rot_d.y_axis.as_vec3(),
                rot_d.z_axis.as_vec3(),
            );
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
            self.gl.enable(Gl::DEPTH_TEST);
            self.gl.depth_mask(true);
            self.gl.depth_func(Gl::LEQUAL);
            self.gl.enable(Gl::CULL_FACE);
            self.gl.cull_face(Gl::BACK);
            self.gl.disable(Gl::BLEND);

            // 3A: Draw all visible Quadtree terrain patches
            self.prog_terrain.bind(&self.gl);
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
                let visible = qt.collect_visible(cam_body_local);
                for patch in &visible {
                    // EXACT f64 subtraction before converting to f32 -> ZERO jitter at 10m altitude!
                    let patch_world = rot_d * patch.center_local;
                    let offset_cam = (patch_world - frame.cam_rel_planet_radii).as_vec3();
                    self.prog_terrain
                        .set_vec3(&self.gl, "uPatchOffsetCam", offset_cam);
                    self.gl.bind_vertex_array(Some(patch.vao));
                    self.gl
                        .draw_elements_with_i32(Gl::TRIANGLES, idx_count, Gl::UNSIGNED_SHORT, 0);
                }
                self.active_patches = qt.active_patch_count;
                self.max_lod_depth = qt.max_active_depth;
            }

            let planet_offset_f = (-frame.cam_rel_planet_radii).as_vec3();

            // 3B: Animated Orbital Cloud Layer (sits high above mountain peaks and parts smoothly as you descend beneath the cloud deck!)
            if focused_planet.has_clouds {
                let cloud_r = 1.0 + (focused_planet.max_terrain_relief * 2.25) as f32;
                let cloud_fade = smoothstep(
                    focused_planet.max_terrain_relief * 1.65,
                    focused_planet.max_terrain_relief * 3.8,
                    alt_radii,
                ) as f32;
                if cloud_fade > 0.015 {
                    self.gl.enable(Gl::BLEND);
                    self.gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                    self.gl.depth_mask(false);
                    self.gl.enable(Gl::CULL_FACE);
                    self.gl.cull_face(Gl::BACK);

                    self.prog_cloud.bind(&self.gl);
                    self.prog_cloud.set_mat4(&self.gl, "uViewProj", &vp_p);
                    self.prog_cloud.set_mat3(&self.gl, "uPlanetRot", &rot_f);
                    self.prog_cloud
                        .set_vec3(&self.gl, "uOffset", planet_offset_f);
                    self.prog_cloud.set_f32(&self.gl, "uRadius", cloud_r);
                    self.prog_cloud
                        .set_vec3(&self.gl, "uSunDir", sun_dir_from_planet.as_vec3());
                    self.prog_cloud.set_vec3(
                        &self.gl,
                        "uSunColor",
                        Vec3::from_array(system.star_color),
                    );
                    self.prog_cloud.set_vec3(
                        &self.gl,
                        "uCloudColor",
                        Vec3::from_array(focused_planet.cloud_color),
                    );
                    self.prog_cloud.set_vec3(
                        &self.gl,
                        "uSunsetColor",
                        Vec3::from_array(focused_planet.atmo_sunset_color),
                    );
                    self.prog_cloud
                        .set_f32(&self.gl, "uCoverage", focused_planet.cloud_coverage);
                    self.prog_cloud
                        .set_f32(&self.gl, "uOpacityScale", cloud_fade);
                    // World clock: cloud deck rotation freezes on pause/scales.
                    self.prog_cloud
                        .set_f32(&self.gl, "uTime", frame.sim_time as f32);
                    self.prog_cloud.set_f32(
                        &self.gl,
                        "uSeed",
                        (focused_planet.seed % 10000) as f32,
                    );
                    self.gl.bind_vertex_array(Some(&self.unit_sphere.vao));
                    self.gl.draw_elements_with_i32(
                        Gl::TRIANGLES,
                        self.unit_sphere.count,
                        Gl::UNSIGNED_SHORT,
                        0,
                    );
                }
            }

            // 3C: Planetary Rings (visible both from orbit AND arching overhead from the planet's surface!)
            if focused_planet.has_rings {
                self.ensure_ring_mesh(focused_planet.ring_inner, focused_planet.ring_outer)?;
                let local_sun = (rot_d.transpose() * sun_dir_from_planet).as_vec3();
                self.gl.enable(Gl::BLEND);
                self.gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
                self.gl.depth_mask(false);
                self.gl.disable(Gl::CULL_FACE);

                self.prog_ring.bind(&self.gl);
                self.prog_ring.set_mat4(&self.gl, "uViewProj", &vp_p);
                self.prog_ring.set_mat3(&self.gl, "uPlanetRot", &rot_f);
                self.prog_ring
                    .set_vec3(&self.gl, "uOffset", planet_offset_f);
                self.prog_ring.set_f32(&self.gl, "uScale", 1.0);
                self.prog_ring.set_vec3(&self.gl, "uLocalSunDir", local_sun);
                self.prog_ring
                    .set_vec3(&self.gl, "uSunColor", Vec3::from_array(system.star_color));
                self.prog_ring.set_vec3(
                    &self.gl,
                    "uRingColor",
                    Vec3::from_array(focused_planet.ring_color),
                );
                self.prog_ring
                    .set_f32(&self.gl, "uInner", focused_planet.ring_inner);
                self.prog_ring
                    .set_f32(&self.gl, "uOuter", focused_planet.ring_outer);
                if let Some(ring_mesh) = self
                    .ring_mesh_cache
                    .get(focused_planet.ring_inner, focused_planet.ring_outer)
                {
                    self.gl.bind_vertex_array(Some(&ring_mesh.vao));
                    self.gl.draw_elements_with_i32(
                        Gl::TRIANGLES,
                        ring_mesh.count,
                        Gl::UNSIGNED_SHORT,
                        0,
                    );
                }
            }

            // 3D: Outer Atmospheric Limb Halo (rendered when outside the atmosphere shell)
            let halo_fade = smoothstep(
                focused_planet.atmo_height_ratio as f64 * 0.7,
                focused_planet.atmo_height_ratio as f64 * 2.5,
                alt_radii,
            ) as f32;
            if focused_planet.has_atmosphere && halo_fade > 0.01 {
                self.gl.enable(Gl::BLEND);
                self.gl.blend_func(Gl::ONE, Gl::ONE);
                self.gl.depth_mask(false);
                self.gl.enable(Gl::CULL_FACE);
                self.gl.cull_face(Gl::FRONT);

                self.prog_atmo_halo.bind(&self.gl);
                self.prog_atmo_halo.set_mat4(&self.gl, "uViewProj", &vp_p);
                self.prog_atmo_halo
                    .set_vec3(&self.gl, "uOffset", planet_offset_f);
                self.prog_atmo_halo.set_f32(
                    &self.gl,
                    "uRadius",
                    1.0 + focused_planet.atmo_height_ratio * 1.15,
                );
                self.prog_atmo_halo
                    .set_vec3(&self.gl, "uSunDir", sun_dir_from_planet.as_vec3());
                self.prog_atmo_halo.set_vec3(
                    &self.gl,
                    "uAtmoColor",
                    Vec3::from_array(focused_planet.atmo_color),
                );
                self.prog_atmo_halo.set_vec3(
                    &self.gl,
                    "uSunsetColor",
                    Vec3::from_array(focused_planet.atmo_sunset_color),
                );
                self.prog_atmo_halo
                    .set_f32(&self.gl, "uDensity", focused_planet.atmo_density);
                self.prog_atmo_halo.set_f32(&self.gl, "uFade", halo_fade);
                self.gl.bind_vertex_array(Some(&self.unit_sphere.vao));
                self.gl.draw_elements_with_i32(
                    Gl::TRIANGLES,
                    self.unit_sphere.count,
                    Gl::UNSIGNED_SHORT,
                    0,
                );
            }

            self.gl.depth_mask(true);
            self.gl.disable(Gl::BLEND);
            self.gl.cull_face(Gl::BACK);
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
        let sun_dir = (-pos_au).normalize_or_zero().as_vec3();
        let rot_d = planet_rotation_mat3_d(p, frame.sim_time);
        let rot_f = Mat3::from_cols(
            rot_d.x_axis.as_vec3(),
            rot_d.y_axis.as_vec3(),
            rot_d.z_axis.as_vec3(),
        );

        self.gl.enable(Gl::CULL_FACE);
        self.gl.cull_face(Gl::BACK);
        self.gl.disable(Gl::BLEND);
        self.gl.depth_mask(true);

        self.prog_distant_planet.bind(&self.gl);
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

        self.gl.bind_vertex_array(Some(&self.unit_sphere.vao));
        self.gl.draw_elements_with_i32(
            Gl::TRIANGLES,
            self.unit_sphere.count,
            Gl::UNSIGNED_SHORT,
            0,
        );

        if p.has_rings {
            self.ensure_ring_mesh(p.ring_inner, p.ring_outer)?;
            let local_sun = (rot_d.transpose() * (-pos_au).normalize_or_zero()).as_vec3();
            self.gl.enable(Gl::BLEND);
            self.gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
            self.gl.depth_mask(false);
            self.gl.disable(Gl::CULL_FACE);

            self.prog_ring.bind(&self.gl);
            self.prog_ring.set_mat4(&self.gl, "uViewProj", vp_sys);
            self.prog_ring.set_mat3(&self.gl, "uPlanetRot", &rot_f);
            self.prog_ring.set_vec3(&self.gl, "uOffset", offset);
            self.prog_ring.set_f32(&self.gl, "uScale", radius);
            self.prog_ring.set_vec3(&self.gl, "uLocalSunDir", local_sun);
            self.prog_ring
                .set_vec3(&self.gl, "uSunColor", Vec3::from_array(system.star_color));
            self.prog_ring
                .set_vec3(&self.gl, "uRingColor", Vec3::from_array(p.ring_color));
            self.prog_ring.set_f32(&self.gl, "uInner", p.ring_inner);
            self.prog_ring.set_f32(&self.gl, "uOuter", p.ring_outer);
            if let Some(ring_mesh) = self.ring_mesh_cache.get(p.ring_inner, p.ring_outer) {
                self.gl.bind_vertex_array(Some(&ring_mesh.vao));
                self.gl.draw_elements_with_i32(
                    Gl::TRIANGLES,
                    ring_mesh.count,
                    Gl::UNSIGNED_SHORT,
                    0,
                );
            }
            self.gl.depth_mask(true);
            self.gl.disable(Gl::BLEND);
        }

        if p.has_atmosphere {
            self.gl.enable(Gl::BLEND);
            self.gl.blend_func(Gl::ONE, Gl::ONE);
            self.gl.depth_mask(false);
            self.gl.enable(Gl::CULL_FACE);
            self.gl.cull_face(Gl::FRONT);

            self.prog_atmo_halo.bind(&self.gl);
            self.prog_atmo_halo.set_mat4(&self.gl, "uViewProj", vp_sys);
            self.prog_atmo_halo.set_vec3(&self.gl, "uOffset", offset);
            self.prog_atmo_halo.set_f32(
                &self.gl,
                "uRadius",
                radius * (1.0 + p.atmo_height_ratio * 1.15),
            );
            self.prog_atmo_halo.set_vec3(&self.gl, "uSunDir", sun_dir);
            self.prog_atmo_halo
                .set_vec3(&self.gl, "uAtmoColor", Vec3::from_array(p.atmo_color));
            self.prog_atmo_halo.set_vec3(
                &self.gl,
                "uSunsetColor",
                Vec3::from_array(p.atmo_sunset_color),
            );
            self.prog_atmo_halo
                .set_f32(&self.gl, "uDensity", p.atmo_density);
            self.prog_atmo_halo.set_f32(&self.gl, "uFade", 1.0);
            self.gl.bind_vertex_array(Some(&self.unit_sphere.vao));
            self.gl.draw_elements_with_i32(
                Gl::TRIANGLES,
                self.unit_sphere.count,
                Gl::UNSIGNED_SHORT,
                0,
            );
            self.gl.depth_mask(true);
            self.gl.disable(Gl::BLEND);
            self.gl.cull_face(Gl::BACK);
        }

        Ok(())
    }

    fn render_post_process(&self, width: i32, height: i32, bloom_strength: f32, galaxy_alpha: f32) {
        let Some(t) = &self.targets else {
            return;
        };
        self.gl.disable(Gl::DEPTH_TEST);
        self.gl.depth_mask(false);
        self.gl.disable(Gl::CULL_FACE);
        self.gl.disable(Gl::BLEND);
        self.gl.bind_vertex_array(Some(&self.empty_vao));

        // 1. Bright-pass into bloom_fbo_a
        self.gl
            .bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.bloom_fbo_a.framebuffer));
        self.gl.viewport(0, 0, t.bloom_w, t.bloom_h);
        self.prog_bloom_bright.bind(&self.gl);
        self.gl.active_texture(Gl::TEXTURE0);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(&t.scene_fbo.texture));
        self.prog_bloom_bright.set_i32(&self.gl, "uScene", 0);
        self.prog_bloom_bright
            .set_f32(&self.gl, "uThreshold", 0.72 - galaxy_alpha * 0.25);
        self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        // 2. Separable Gaussian blur (2 ping-pong passes)
        self.prog_bloom_blur.bind(&self.gl);
        self.prog_bloom_blur.set_i32(&self.gl, "uTex", 0);
        for _ in 0..2 {
            // Horizontal: A -> B
            self.gl
                .bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.bloom_fbo_b.framebuffer));
            self.gl
                .bind_texture(Gl::TEXTURE_2D, Some(&t.bloom_fbo_a.texture));
            self.prog_bloom_blur
                .set_vec2(&self.gl, "uDir", 1.0 / (t.bloom_w as f32), 0.0);
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);

            // Vertical: B -> A
            self.gl
                .bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.bloom_fbo_a.framebuffer));
            self.gl
                .bind_texture(Gl::TEXTURE_2D, Some(&t.bloom_fbo_b.texture));
            self.prog_bloom_blur
                .set_vec2(&self.gl, "uDir", 0.0, 1.0 / (t.bloom_h as f32));
            self.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        }

        // 3. Final ACES Filmic Composite to default canvas framebuffer
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        self.gl.viewport(0, 0, width, height);
        self.prog_composite.bind(&self.gl);
        self.gl.active_texture(Gl::TEXTURE0);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(&t.scene_fbo.texture));
        self.gl.active_texture(Gl::TEXTURE1);
        self.gl
            .bind_texture(Gl::TEXTURE_2D, Some(&t.bloom_fbo_a.texture));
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

fn upload_stars(gl: &Gl, stars: &[GalaxyStar]) -> Result<MeshGpu, String> {
    let mut data = Vec::with_capacity(stars.len() * 8);
    for s in stars {
        data.extend_from_slice(&s.pos_ly);
        data.extend_from_slice(&s.color);
        data.push(s.size);
        data.push(s.brightness);
    }

    let vao = gl.create_vertex_array().ok_or("create VAO failed")?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("create VBO failed".to_string());
        }
    };
    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&data);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    let stride = (8 * std::mem::size_of::<f32>()) as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_with_i32(1, 3, Gl::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_with_i32(2, 1, Gl::FLOAT, false, stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_with_i32(3, 1, Gl::FLOAT, false, stride, 28);
    gl.bind_vertex_array(None);

    Ok(MeshGpu {
        gl: gl.clone(),
        vao,
        _vbo: vbo,
        _ibo: None,
        count: stars.len() as i32,
        destroyed: false,
    })
}

fn upload_nebulae(gl: &Gl, nebulae: &[GalaxyNebula]) -> Result<MeshGpu, String> {
    let mut data = Vec::with_capacity(nebulae.len() * 9);
    for n in nebulae {
        data.extend_from_slice(&n.pos_ly);
        data.extend_from_slice(&n.color);
        data.push(n.radius_ly);
        data.push(n.opacity);
        data.push(n.seed);
    }

    let vao = gl.create_vertex_array().ok_or("create VAO failed")?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("create VBO failed".to_string());
        }
    };
    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&data);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    let stride = (9 * std::mem::size_of::<f32>()) as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_with_i32(1, 3, Gl::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_with_i32(2, 1, Gl::FLOAT, false, stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_with_i32(3, 1, Gl::FLOAT, false, stride, 28);
    gl.enable_vertex_attrib_array(4);
    gl.vertex_attrib_pointer_with_i32(4, 1, Gl::FLOAT, false, stride, 32);
    gl.bind_vertex_array(None);

    Ok(MeshGpu {
        gl: gl.clone(),
        vao,
        _vbo: vbo,
        _ibo: None,
        count: nebulae.len() as i32,
        destroyed: false,
    })
}

fn build_uv_sphere(gl: &Gl, segs: usize, rings: usize) -> Result<MeshGpu, String> {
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

    let vao = gl.create_vertex_array().ok_or("sphere VAO failed")?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("sphere VBO failed".to_string());
        }
    };
    let ibo = match gl.create_buffer() {
        Some(ibo) => ibo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            gl.delete_buffer(Some(&vbo));
            return Err("sphere IBO failed".to_string());
        }
    };

    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&verts);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&ibo));
    unsafe {
        let view = js_sys::Uint16Array::view(&indices);
        gl.buffer_data_with_array_buffer_view(Gl::ELEMENT_ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    let byte_stride = (6 * std::mem::size_of::<f32>()) as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, byte_stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_with_i32(1, 3, Gl::FLOAT, false, byte_stride, 12);
    gl.bind_vertex_array(None);

    Ok(MeshGpu {
        gl: gl.clone(),
        vao,
        _vbo: vbo,
        _ibo: Some(ibo),
        count: indices.len() as i32,
        destroyed: false,
    })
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

fn build_orbit_path_mesh(gl: &Gl, vertices: &[[f32; 3]]) -> Result<MeshGpu, String> {
    let mut data = Vec::with_capacity(vertices.len() * 3);
    for vertex in vertices {
        data.extend_from_slice(vertex);
    }
    let vao = gl.create_vertex_array().ok_or("orbit VAO failed")?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("orbit VBO failed".to_string());
        }
    };
    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&data);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, 12, 0);
    gl.bind_vertex_array(None);

    Ok(MeshGpu {
        gl: gl.clone(),
        vao,
        _vbo: vbo,
        _ibo: None,
        count: vertices.len() as i32,
        destroyed: false,
    })
}

fn build_ring_mesh(gl: &Gl, inner: f32, outer: f32, segs: usize) -> Result<MeshGpu, String> {
    let mut verts = Vec::with_capacity((segs + 1) * 2 * 5);
    let mut indices: Vec<u16> = Vec::with_capacity(segs * 6);

    for s in 0..=segs {
        let u = s as f32 / segs as f32;
        let a = u * std::f32::consts::TAU;
        let c = a.cos();
        let sn = a.sin();
        verts.extend_from_slice(&[c * inner, 0.0, sn * inner, u, 0.0]);
        verts.extend_from_slice(&[c * outer, 0.0, sn * outer, u, 1.0]);
    }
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

    let vao = gl.create_vertex_array().ok_or("ring VAO failed")?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("ring VBO failed".to_string());
        }
    };
    let ibo = match gl.create_buffer() {
        Some(ibo) => ibo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            gl.delete_buffer(Some(&vbo));
            return Err("ring IBO failed".to_string());
        }
    };
    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&verts);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&ibo));
    unsafe {
        let view = js_sys::Uint16Array::view(&indices);
        gl.buffer_data_with_array_buffer_view(Gl::ELEMENT_ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, 20, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_with_i32(1, 2, Gl::FLOAT, false, 20, 12);
    gl.bind_vertex_array(None);

    Ok(MeshGpu {
        gl: gl.clone(),
        vao,
        _vbo: vbo,
        _ibo: Some(ibo),
        count: indices.len() as i32,
        destroyed: false,
    })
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
