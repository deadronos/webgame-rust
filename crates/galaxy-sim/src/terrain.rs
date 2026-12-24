use glam::DVec3;
use web_sys::{WebGl2RenderingContext as Gl, WebGlBuffer, WebGlVertexArrayObject};

use crate::math::{crater_field, fbm3d, ridged_fbm3d, smoothstep};
use crate::universe::{PlanetArchetype, PlanetDef};

/// Grid resolution along each patch edge (interior vertices).
/// With a 1-ring downward skirt on all 4 sides, each patch has (GRID_RES + 2)^2 vertices.
pub const PATCH_GRID_RES: usize = 17;
pub const PATCH_STRIDE: usize = PATCH_GRID_RES + 2;
pub const PATCH_VERTEX_COUNT: usize = PATCH_STRIDE * PATCH_STRIDE;
/// Floats per vertex: pos_rel(3), normal(3), unit_dir(3), elevation(1), biome(1) = 11 floats.
pub const FLOATS_PER_VERTEX: usize = 11;
/// Max quadtree subdivision depth. Depth 11 gives ~3 km patch / 16 = ~190m vertex spacing on Earth-size,
/// and depth 13 gives ~45m vertex spacing!
pub const MAX_QUADTREE_DEPTH: u8 = 12;

/// Output of sampling the procedural planetary geology at a unit-sphere direction.
#[derive(Clone, Copy, Debug)]
pub struct TerrainSample {
    /// Elevation in normalized relief units: negative = ocean/basin, 0 = sea level, >0 = land/mountains.
    pub elevation: f64,
    /// Auxiliary biome/moisture/lava/strata signal in [0, 1].
    pub biome: f64,
}

/// Evaluate exact `f64` terrain height & biome at a unit sphere direction `dir`.
/// Used identically by both the adaptive quadtree mesh generator AND the camera terrain-clearance sampler!
pub fn sample_terrain(planet: &PlanetDef, dir: DVec3) -> TerrainSample {
    let seed = planet.seed;
    match planet.archetype {
        PlanetArchetype::GasGiant => TerrainSample {
            elevation: 0.0,
            biome: 0.5,
        },
        PlanetArchetype::Terran => {
            // Domain-warped tectonic continents
            let warp = DVec3::new(
                fbm3d(
                    dir * 1.9 + DVec3::new(3.1, 1.7, -2.4),
                    seed + 11,
                    3,
                    2.0,
                    0.5,
                ),
                fbm3d(
                    dir * 1.9 + DVec3::new(-4.2, 2.9, 1.3),
                    seed + 29,
                    3,
                    2.0,
                    0.5,
                ),
                fbm3d(
                    dir * 1.9 + DVec3::new(1.5, -3.6, 4.1),
                    seed + 47,
                    3,
                    2.0,
                    0.5,
                ),
            );
            let warped = dir + warp * 0.24;

            let continent = fbm3d(warped * 2.1, seed + 101, 4, 2.05, 0.52);
            let ridge_mask = smoothstep(-0.08, 0.24, continent);
            // Macro tectonic mountain chains + sharp regional Alpine peaks (steep 35-50 deg faces at low altitude!)
            let macro_peaks = ridged_fbm3d(warped * 7.5, seed + 307, 5, 2.15, 0.54);
            let alpine_ridges = ridged_fbm3d(dir * 26.0 + warp * 0.15, seed + 509, 5, 2.18, 0.54);
            let sharp_crags = ridged_fbm3d(dir * 72.0, seed + 883, 4, 2.15, 0.50);

            let peak_height = (macro_peaks * macro_peaks) * 0.62
                + alpine_ridges.powf(2.2) * 0.68
                + sharp_crags.powf(2.4) * 0.22;
            let mut elev =
                continent * 0.45 + peak_height * (0.35 + 0.85 * ridge_mask) - planet.sea_level;

            // Clamp deep ocean floor softly, preserve crisp peaks
            if elev < 0.0 {
                elev *= 0.55;
            }
            let moisture = (fbm3d(dir * 3.8 + warp * 0.4, seed + 701, 4, 2.0, 0.5) * 0.5 + 0.5)
                .clamp(0.0, 1.0);

            TerrainSample {
                elevation: elev.clamp(-0.65, 1.45),
                biome: moisture,
            }
        }
        PlanetArchetype::Volcanic => {
            let warp = DVec3::new(
                fbm3d(dir * 2.5, seed + 17, 3, 2.0, 0.5),
                fbm3d(dir * 2.5 + DVec3::splat(7.3), seed + 37, 3, 2.0, 0.5),
                fbm3d(dir * 2.5 - DVec3::splat(5.1), seed + 59, 3, 2.0, 0.5),
            );
            let ridged = ridged_fbm3d((dir + warp * 0.20) * 7.0, seed + 131, 5, 2.18, 0.55);
            let spires = ridged_fbm3d(dir * 28.0, seed + 821, 5, 2.18, 0.54);
            let calderas = crater_field(dir, seed + 401, 6.5) * 0.48;
            let lava_channels =
                1.0 - ridged_fbm3d(dir * 16.0 + warp * 0.25, seed + 613, 4, 2.1, 0.5);

            let elev = ridged * 0.65 + spires.powf(2.0) * 0.72 + calderas
                - lava_channels.powf(1.9) * 0.88
                - 0.14;
            // Lava glow heat mask in low fissures & caldera floors
            let heat = smoothstep(0.28, 0.02, elev);
            TerrainSample {
                elevation: elev.clamp(-0.35, 1.35),
                biome: heat,
            }
        }
        PlanetArchetype::Glacial => {
            let warp = fbm3d(dir * 2.6, seed + 23, 3, 2.0, 0.5);
            let plates = fbm3d(
                dir * 2.4 + DVec3::splat(warp * 0.3),
                seed + 149,
                5,
                2.05,
                0.5,
            );
            let ice_ridges = ridged_fbm3d(dir * 8.5, seed + 353, 5, 2.15, 0.54);
            let jagged = ridged_fbm3d(dir * 30.0, seed + 911, 5, 2.18, 0.54);
            let crevasse = (1.0 - ridged_fbm3d(dir * 18.0, seed + 577, 3, 2.0, 0.5)).powf(2.6);
            let craters = crater_field(dir, seed + 733, 6.5) * 0.26;

            let elev = plates * 0.38 + ice_ridges * 0.58 + jagged.powf(2.1) * 0.66
                - crevasse * 0.58
                + craters
                - planet.sea_level;
            let frost = (0.5 + 0.5 * fbm3d(dir * 8.0, seed + 911, 3, 2.0, 0.5)).clamp(0.0, 1.0);
            TerrainSample {
                elevation: elev.clamp(-0.5, 1.25),
                biome: frost,
            }
        }
        PlanetArchetype::Desert => {
            let warp = DVec3::new(
                fbm3d(dir * 2.2, seed + 13, 3, 2.0, 0.5),
                fbm3d(dir * 2.2 + DVec3::splat(4.5), seed + 41, 3, 2.0, 0.5),
                fbm3d(dir * 2.2 - DVec3::splat(3.2), seed + 67, 3, 2.0, 0.5),
            );
            let base = fbm3d((dir + warp * 0.25) * 2.6, seed + 163, 5, 2.05, 0.52);
            // Stepped mesa plateaus & deep rift canyons
            let mesa_steps =
                (base * 6.5).floor() / 6.5 + smoothstep(0.0, 1.0, (base * 6.5).fract()) / 6.5;
            let blended = base * 0.42 + mesa_steps * 0.58;
            let dunes = ridged_fbm3d(dir * 16.0 + warp * 0.5, seed + 389, 4, 2.1, 0.46) * 0.14;
            let rift =
                (1.0 - ridged_fbm3d(dir * 3.8 + warp * 0.3, seed + 641, 4, 2.0, 0.5)).powf(3.2);
            let craters = crater_field(dir, seed + 827, 4.5) * 0.24;

            let elev = blended * 0.85 + dunes - rift * 0.72 + craters + 0.22;
            let strata = ((elev * 14.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            TerrainSample {
                elevation: elev.clamp(-0.45, 1.3),
                biome: strata,
            }
        }
        PlanetArchetype::Bioluminescent => {
            let warp = DVec3::new(
                fbm3d(dir * 2.1, seed + 19, 3, 2.0, 0.5),
                fbm3d(dir * 2.1 + DVec3::splat(6.1), seed + 43, 3, 2.0, 0.5),
                fbm3d(dir * 2.1 - DVec3::splat(4.7), seed + 71, 3, 2.0, 0.5),
            );
            let archipelagos = fbm3d((dir + warp * 0.28) * 2.3, seed + 193, 5, 2.05, 0.52);
            let spires = ridged_fbm3d((dir + warp * 0.2) * 6.8, seed + 419, 6, 2.18, 0.54);
            let mask = smoothstep(-0.05, 0.35, archipelagos);
            let elev = archipelagos * 0.65 + spires.powf(1.6) * 0.95 * mask - planet.sea_level;

            // Bioluminescent filaments hug low valleys & coastlines
            let bio_veins = ridged_fbm3d(dir * 12.0 + warp * 0.4, seed + 773, 4, 2.0, 0.5);
            let bio = (bio_veins.powf(2.2)
                * smoothstep(0.45, 0.02, elev)
                * smoothstep(-0.18, 0.02, elev))
            .clamp(0.0, 1.0);
            TerrainSample {
                elevation: elev.clamp(-0.55, 1.35),
                biome: bio,
            }
        }
        PlanetArchetype::RockyMoon => {
            let highlands = fbm3d(dir * 2.4, seed + 109, 5, 2.1, 0.52);
            let c1 = crater_field(dir, seed + 311, 3.2) * 0.68;
            let c2 = crater_field(dir, seed + 523, 8.8) * 0.32;
            let c3 = crater_field(dir, seed + 761, 22.0) * 0.12;
            let grit = ridged_fbm3d(dir * 15.0, seed + 947, 4, 2.15, 0.48) * 0.16;

            let elev = highlands * 0.45 + c1 + c2 + c3 + grit + 0.15;
            let regolith = (0.5 + 0.5 * fbm3d(dir * 5.0, seed + 997, 3, 2.0, 0.5)).clamp(0.0, 1.0);
            TerrainSample {
                elevation: elev.clamp(-0.5, 1.2),
                biome: regolith,
            }
        }
    }
}

/// Returns surface radius in normalized planet-radius units (`1.0` = sea level / base radius).
#[inline]
pub fn surface_radius_norm(planet: &PlanetDef, unit_dir: DVec3) -> f64 {
    let sample = sample_terrain(planet, unit_dir);
    let effective_elev = if planet.has_ocean && sample.elevation < 0.0 {
        0.0
    } else {
        sample.elevation
    };
    1.0 + effective_elev * planet.max_terrain_relief
}

/// Cube face basis vectors (right, up, forward) for the 6 faces of a cube-sphere.
fn cube_face_basis(face: u8) -> (DVec3, DVec3, DVec3) {
    match face {
        0 => (DVec3::Z, DVec3::Y, DVec3::NEG_X), // -X? Keep right-handed outward winding!
        1 => (DVec3::NEG_Z, DVec3::Y, DVec3::X), // +X
        2 => (DVec3::X, DVec3::Z, DVec3::NEG_Y), // -Y
        3 => (DVec3::X, DVec3::NEG_Z, DVec3::Y), // +Y
        4 => (DVec3::X, DVec3::Y, DVec3::Z),     // +Z
        _ => (DVec3::NEG_X, DVec3::Y, DVec3::NEG_Z), // -Z
    }
}

/// Map cube-face UV in [-1, 1]^2 to a unit-sphere direction with spherified cube distribution
/// (much more uniform triangle areas than raw normalization).
#[inline]
fn cube_uv_to_sphere(face: u8, u: f64, v: f64) -> DVec3 {
    let (right, up, forward) = cube_face_basis(face);
    let p = forward + right * u + up * v;
    let x2 = p.x * p.x;
    let y2 = p.y * p.y;
    let z2 = p.z * p.z;
    let sx = p.x
        * (1.0 - y2 * 0.5 - z2 * 0.5 + (y2 * z2) / 3.0)
            .max(0.0)
            .sqrt();
    let sy = p.y
        * (1.0 - z2 * 0.5 - x2 * 0.5 + (z2 * x2) / 3.0)
            .max(0.0)
            .sqrt();
    let sz = p.z
        * (1.0 - x2 * 0.5 - y2 * 0.5 + (x2 * y2) / 3.0)
            .max(0.0)
            .sqrt();
    DVec3::new(sx, sy, sz).normalize()
}

/// GPU-uploaded mesh for a single quadtree patch.
pub struct PatchGpu {
    pub vao: WebGlVertexArrayObject,
    pub vbo: WebGlBuffer,
    pub center_local: DVec3,
}

/// A node in one of the 6 cube-sphere quadtrees.
struct QuadNode {
    face: u8,
    depth: u8,
    /// Patch bounds on the cube face in [-1, 1].
    u_min: f64,
    v_min: f64,
    size: f64,
    /// Approximate center direction on the unit sphere.
    center_dir: DVec3,
    /// Approximate surface center position in planet-local units.
    center_pos: DVec3,
    gpu: Option<PatchGpu>,
    children: Option<Box<[QuadNode; 4]>>,
}

impl QuadNode {
    fn new(face: u8, depth: u8, u_min: f64, v_min: f64, size: f64, planet: &PlanetDef) -> Self {
        let u_mid = u_min + size * 0.5;
        let v_mid = v_min + size * 0.5;
        let center_dir = cube_uv_to_sphere(face, u_mid, v_mid);
        let r = surface_radius_norm(planet, center_dir);
        Self {
            face,
            depth,
            u_min,
            v_min,
            size,
            center_dir,
            center_pos: center_dir * r,
            gpu: None,
            children: None,
        }
    }

    fn all_children_ready(&self) -> bool {
        match &self.children {
            Some(ch) => ch.iter().all(|c| c.gpu.is_some()),
            None => false,
        }
    }

    fn free_gpu(&mut self, gl: &Gl) {
        if let Some(gpu) = self.gpu.take() {
            gl.delete_vertex_array(Some(&gpu.vao));
            gl.delete_buffer(Some(&gpu.vbo));
        }
        if let Some(children) = &mut self.children {
            for child in children.iter_mut() {
                child.free_gpu(gl);
            }
        }
    }
}

/// Draw call descriptor emitted by `PlanetQuadtree::collect_visible`.
pub struct VisiblePatch<'a> {
    pub vao: &'a WebGlVertexArrayObject,
    pub center_local: DVec3,
}

/// Adaptive 6-face Cube-Sphere Quadtree for a single focused planet.
pub struct PlanetQuadtree {
    gl: Gl,
    pub planet_id: usize,
    pub system_index: usize,
    roots: Vec<QuadNode>,
    shared_ibo: WebGlBuffer,
    index_count: i32,
    destroyed: bool,
    pub active_patch_count: usize,
    pub max_active_depth: u8,
}

impl PlanetQuadtree {
    pub fn new(gl: &Gl, system_index: usize, planet: &PlanetDef) -> Result<Self, String> {
        // Build shared index buffer for a PATCH_STRIDE x PATCH_STRIDE grid
        let mut indices: Vec<u16> = Vec::with_capacity((PATCH_STRIDE - 1) * (PATCH_STRIDE - 1) * 6);
        for row in 0..(PATCH_STRIDE - 1) {
            for col in 0..(PATCH_STRIDE - 1) {
                let i0 = (row * PATCH_STRIDE + col) as u16;
                let i1 = i0 + 1;
                let i2 = ((row + 1) * PATCH_STRIDE + col) as u16;
                let i3 = i2 + 1;
                // Counter-clockwise outward winding
                indices.push(i0);
                indices.push(i1);
                indices.push(i2);
                indices.push(i1);
                indices.push(i3);
                indices.push(i2);
            }
        }

        let shared_ibo = gl
            .create_buffer()
            .ok_or_else(|| "Failed to create quadtree IBO".to_string())?;
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&shared_ibo));
        unsafe {
            let view = js_sys::Uint16Array::view(&indices);
            gl.buffer_data_with_array_buffer_view(Gl::ELEMENT_ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
        }
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, None);

        let mut roots = Vec::with_capacity(6);
        for face in 0..6 {
            let mut root = QuadNode::new(face, 0, -1.0, -1.0, 2.0, planet);
            match build_patch_gpu(gl, &shared_ibo, &root, planet) {
                Ok(gpu) => {
                    root.gpu = Some(gpu);
                    roots.push(root);
                }
                Err(err) => {
                    for root in &mut roots {
                        root.free_gpu(gl);
                    }
                    gl.delete_buffer(Some(&shared_ibo));
                    return Err(err);
                }
            }
        }

        Ok(Self {
            gl: gl.clone(),
            planet_id: planet.id,
            system_index,
            roots,
            shared_ibo,
            index_count: indices.len() as i32,
            destroyed: false,
            active_patch_count: 6,
            max_active_depth: 0,
        })
    }

    pub fn index_count(&self) -> i32 {
        self.index_count
    }

    /// Update subdivision based on camera position in planet-local normalized space (`1.0 = planet radius`).
    /// Builds at most `max_builds` new patches per frame to keep frame times silky smooth.
    pub fn update(
        &mut self,
        gl: &Gl,
        planet: &PlanetDef,
        cam_local: DVec3,
        max_builds: usize,
    ) -> Result<(), String> {
        let cam_dist = cam_local.length().max(1.00001);
        let cam_dir = cam_local / cam_dist;
        // Conservative horizon cosine so mountain ridges & horizon patches are NEVER clipped prematurely!
        let horizon_cos = (0.86 / cam_dist).clamp(0.0, 0.86);

        let mut builds_remaining = max_builds;
        for root in &mut self.roots {
            update_node(
                gl,
                &self.shared_ibo,
                root,
                planet,
                cam_local,
                cam_dir,
                horizon_cos,
                &mut builds_remaining,
            )?;
        }
        Ok(())
    }

    /// Collect all visible leaf patches for rendering this frame.
    pub fn collect_visible(&mut self, cam_local: DVec3) -> Vec<VisiblePatch<'_>> {
        let cam_dist = cam_local.length().max(1.00001);
        let cam_dir = cam_local / cam_dist;
        let horizon_cos = (0.84 / cam_dist).clamp(0.0, 0.84);

        let mut out = Vec::with_capacity(220);
        let mut max_depth = 0u8;
        for root in &self.roots {
            collect_node(root, cam_dir, horizon_cos, &mut out, &mut max_depth);
        }
        self.active_patch_count = out.len();
        self.max_active_depth = max_depth;
        out
    }

    pub fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        for root in &mut self.roots {
            root.free_gpu(&self.gl);
        }
        self.gl.delete_buffer(Some(&self.shared_ibo));
    }
}

impl Drop for PlanetQuadtree {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuadAction {
    Keep,
    Split,
    Merge,
}

fn quadtree_action(depth: u8, size: f64, visible_hemisphere: bool, dist: f64) -> QuadAction {
    let split_threshold = size * 3.15;
    let merge_threshold = size * 3.85;

    if depth < MAX_QUADTREE_DEPTH && visible_hemisphere && dist < split_threshold {
        QuadAction::Split
    } else if !visible_hemisphere || dist > merge_threshold {
        QuadAction::Merge
    } else {
        QuadAction::Keep
    }
}

#[allow(clippy::too_many_arguments)]
fn update_node(
    gl: &Gl,
    shared_ibo: &WebGlBuffer,
    node: &mut QuadNode,
    planet: &PlanetDef,
    cam_local: DVec3,
    cam_dir: DVec3,
    horizon_cos: f64,
    builds_remaining: &mut usize,
) -> Result<(), String> {
    // Ensure node itself has GPU data
    if node.gpu.is_none() {
        if *builds_remaining > 0 {
            node.gpu = Some(build_patch_gpu(gl, shared_ibo, node, planet)?);
            *builds_remaining -= 1;
        } else {
            return Ok(());
        }
    }

    let dist = (cam_local - node.center_pos).length();
    // Angular margin so large patches near the limb aren't prematurely culled
    let angular_margin = (node.size * 0.95).min(1.5);
    let visible_hemisphere = node.center_dir.dot(cam_dir) > (horizon_cos - angular_margin);

    let action = quadtree_action(node.depth, node.size, visible_hemisphere, dist);

    if action == QuadAction::Split {
        if node.children.is_none() {
            let half = node.size * 0.5;
            let d = node.depth + 1;
            let f = node.face;
            let u = node.u_min;
            let v = node.v_min;
            node.children = Some(Box::new([
                QuadNode::new(f, d, u, v, half, planet),
                QuadNode::new(f, d, u + half, v, half, planet),
                QuadNode::new(f, d, u, v + half, half, planet),
                QuadNode::new(f, d, u + half, v + half, half, planet),
            ]));
        }

        if let Some(children) = &mut node.children {
            // Sort traversal order by closest child to camera so nearest terrain refines first!
            let mut order = [0usize, 1, 2, 3];
            order.sort_by(|&a, &b| {
                let da = (cam_local - children[a].center_pos).length_squared();
                let db = (cam_local - children[b].center_pos).length_squared();
                da.total_cmp(&db)
            });
            for idx in order {
                update_node(
                    gl,
                    shared_ibo,
                    &mut children[idx],
                    planet,
                    cam_local,
                    cam_dir,
                    horizon_cos,
                    builds_remaining,
                )?;
            }
        }
    } else if action == QuadAction::Merge
        && let Some(mut children) = node.children.take()
    {
        for child in children.iter_mut() {
            child.free_gpu(gl);
        }
    }

    Ok(())
}

fn collect_node<'a>(
    node: &'a QuadNode,
    cam_dir: DVec3,
    horizon_cos: f64,
    out: &mut Vec<VisiblePatch<'a>>,
    max_depth: &mut u8,
) {
    let angular_margin = (node.size * 1.15).min(1.65);
    if node.depth >= 1 && node.center_dir.dot(cam_dir) < (horizon_cos - angular_margin) {
        return;
    }

    if node.all_children_ready()
        && let Some(children) = &node.children
    {
        for child in children.iter() {
            collect_node(child, cam_dir, horizon_cos, out, max_depth);
        }
        return;
    }

    if let Some(gpu) = &node.gpu {
        *max_depth = (*max_depth).max(node.depth);
        out.push(VisiblePatch {
            vao: &gpu.vao,
            center_local: gpu.center_local,
        });
    }
}

/// Generate vertices (with finite-difference normals & downward seam-hiding skirts)
/// in `f64`, convert to patch-local `f32` offsets, and upload to WebGL2 VAO/VBO.
fn build_patch_gpu(
    gl: &Gl,
    shared_ibo: &WebGlBuffer,
    node: &QuadNode,
    planet: &PlanetDef,
) -> Result<PatchGpu, String> {
    let mut vertices = vec![0.0_f32; PATCH_VERTEX_COUNT * FLOATS_PER_VERTEX];
    let step = node.size / ((PATCH_GRID_RES - 1) as f64);
    let skirt_depth = (node.size * 0.045).clamp(0.00015, 0.03);
    let eps = (step * 0.25).max(1e-7);

    let center_local = node.center_pos;

    for gy in 0..PATCH_STRIDE {
        let is_skirt_y = gy == 0 || gy == PATCH_STRIDE - 1;
        let iy = gy.saturating_sub(1).min(PATCH_GRID_RES - 1);
        let v = node.v_min + (iy as f64) * step;

        for gx in 0..PATCH_STRIDE {
            let is_skirt_x = gx == 0 || gx == PATCH_STRIDE - 1;
            let ix = gx.saturating_sub(1).min(PATCH_GRID_RES - 1);
            let u = node.u_min + (ix as f64) * step;

            let unit_dir = cube_uv_to_sphere(node.face, u, v);
            let sample = sample_terrain(planet, unit_dir);
            let raw_elev = sample.elevation;
            let displaced_elev = if planet.has_ocean && raw_elev < 0.0 {
                0.0
            } else {
                raw_elev
            };
            let mut radius = 1.0 + displaced_elev * planet.max_terrain_relief;
            if is_skirt_x || is_skirt_y {
                radius -= skirt_depth;
            }
            let pos = unit_dir * radius;

            // Compute exact finite-difference surface normal in planet-local f64 space
            let normal = if planet.has_ocean && raw_elev < -0.002 {
                unit_dir
            } else {
                let dir_u = cube_uv_to_sphere(node.face, u + eps, v);
                let dir_v = cube_uv_to_sphere(node.face, u, v + eps);
                let ru = 1.0
                    + sample_terrain(planet, dir_u)
                        .elevation
                        .max(if planet.has_ocean { 0.0 } else { -10.0 })
                        * planet.max_terrain_relief;
                let rv = 1.0
                    + sample_terrain(planet, dir_v)
                        .elevation
                        .max(if planet.has_ocean { 0.0 } else { -10.0 })
                        * planet.max_terrain_relief;
                let p_center = unit_dir * (1.0 + displaced_elev * planet.max_terrain_relief);
                let pu = dir_u * ru;
                let pv = dir_v * rv;
                let n = (pu - p_center).cross(pv - p_center);
                let n_len = n.length();
                if n_len > 1e-12 {
                    let cand = n / n_len;
                    if cand.dot(unit_dir) < 0.0 {
                        -cand
                    } else {
                        cand
                    }
                } else {
                    unit_dir
                }
            };

            let rel = pos - center_local;

            let base = (gy * PATCH_STRIDE + gx) * FLOATS_PER_VERTEX;
            vertices[base] = rel.x as f32;
            vertices[base + 1] = rel.y as f32;
            vertices[base + 2] = rel.z as f32;
            vertices[base + 3] = normal.x as f32;
            vertices[base + 4] = normal.y as f32;
            vertices[base + 5] = normal.z as f32;
            vertices[base + 6] = unit_dir.x as f32;
            vertices[base + 7] = unit_dir.y as f32;
            vertices[base + 8] = unit_dir.z as f32;
            vertices[base + 9] = raw_elev as f32;
            vertices[base + 10] = sample.biome as f32;
        }
    }

    let vao = gl
        .create_vertex_array()
        .ok_or_else(|| "Failed to create patch VAO".to_string())?;
    let vbo = match gl.create_buffer() {
        Some(vbo) => vbo,
        None => {
            gl.delete_vertex_array(Some(&vao));
            return Err("Failed to create patch VBO".to_string());
        }
    };

    gl.bind_vertex_array(Some(&vao));
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
    unsafe {
        let view = js_sys::Float32Array::view(&vertices);
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
    gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(shared_ibo));

    let stride = (FLOATS_PER_VERTEX * std::mem::size_of::<f32>()) as i32;
    // location 0: pos_rel (vec3)
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, stride, 0);
    // location 1: normal (vec3)
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_with_i32(1, 3, Gl::FLOAT, false, stride, 12);
    // location 2: unit_dir (vec3)
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_with_i32(2, 3, Gl::FLOAT, false, stride, 24);
    // location 3: elevation (float)
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_with_i32(3, 1, Gl::FLOAT, false, stride, 36);
    // location 4: biome (float)
    gl.enable_vertex_attrib_array(4);
    gl.vertex_attrib_pointer_with_i32(4, 1, Gl::FLOAT, false, stride, 40);

    gl.bind_vertex_array(None);
    gl.bind_buffer(Gl::ARRAY_BUFFER, None);

    Ok(PatchGpu {
        vao,
        vbo,
        center_local,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_universe;

    fn sphere_dirs(count: usize) -> Vec<DVec3> {
        // Deterministic Fibonacci sphere distribution.
        let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
        (0..count)
            .map(|i| {
                let y = 1.0 - (i as f64 / (count - 1) as f64) * 2.0;
                let radius = (1.0 - y * y).max(0.0).sqrt();
                let theta = golden * i as f64;
                DVec3::new(theta.cos() * radius, y, theta.sin() * radius).normalize()
            })
            .collect()
    }

    fn planet_with_archetype(archetype: PlanetArchetype) -> &'static PlanetDef {
        test_universe()
            .systems
            .iter()
            .flat_map(|s| s.planets.iter())
            .find(|p| p.archetype == archetype)
            .expect("hero catalog should cover every archetype")
    }

    #[test]
    fn cube_face_centers_map_to_cardinal_directions() {
        let expected = [
            DVec3::NEG_X,
            DVec3::X,
            DVec3::NEG_Y,
            DVec3::Y,
            DVec3::Z,
            DVec3::NEG_Z,
        ];
        for (face, dir) in expected.into_iter().enumerate() {
            let mapped = cube_uv_to_sphere(face as u8, 0.0, 0.0);
            assert!(
                (mapped - dir).length() < 1e-12,
                "face {face} center mapped to {mapped:?}, expected {dir:?}"
            );
        }
    }

    #[test]
    fn cube_uv_to_sphere_always_produces_unit_directions() {
        for face in 0..6u8 {
            for &u in &[-1.0, -0.5, 0.0, 0.5, 1.0] {
                for &v in &[-1.0, -0.5, 0.0, 0.5, 1.0] {
                    let dir = cube_uv_to_sphere(face, u, v);
                    assert!(
                        (dir.length() - 1.0).abs() < 1e-12,
                        "face {face} uv ({u},{v}) produced non-unit dir {dir:?}"
                    );
                    assert!(dir.is_finite());
                }
            }
        }
    }

    #[test]
    fn cube_uv_to_sphere_is_continuous_across_face_seams() {
        // Each cube edge must map to the identical sphere direction from both adjacent faces.
        // The +Z and -Z faces share their edges with the four side faces.
        for &u in &[-1.0, -0.75, 0.0, 0.25, 1.0] {
            assert!(
                (cube_uv_to_sphere(4, u, 1.0) - cube_uv_to_sphere(3, u, -1.0)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(4, u, -1.0) - cube_uv_to_sphere(2, u, 1.0)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(5, u, 1.0) - cube_uv_to_sphere(3, -u, 1.0)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(5, u, -1.0) - cube_uv_to_sphere(2, -u, -1.0)).length() < 1e-12
            );
        }
        for &v in &[-1.0, -0.6, 0.35, 1.0] {
            assert!(
                (cube_uv_to_sphere(4, 1.0, v) - cube_uv_to_sphere(1, -1.0, v)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(4, -1.0, v) - cube_uv_to_sphere(0, 1.0, v)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(5, 1.0, v) - cube_uv_to_sphere(0, -1.0, v)).length() < 1e-12
            );
            assert!(
                (cube_uv_to_sphere(5, -1.0, v) - cube_uv_to_sphere(1, 1.0, v)).length() < 1e-12
            );
        }
        // Side-face corners also map to the shared cube vertices.
        for face in 0..6u8 {
            for &u in &[-1.0, 1.0] {
                for &v in &[-1.0, 1.0] {
                    let corner = cube_uv_to_sphere(face, u, v);
                    assert!((corner.length() - 1.0).abs() < 1e-12);
                    assert!((corner.abs() - DVec3::splat(1.0 / 3.0_f64.sqrt())).length() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn terrain_sampling_is_finite_and_within_documented_bounds() {
        let dirs = sphere_dirs(16);
        for system in &test_universe().systems {
            for planet in &system.planets {
                for &dir in &dirs {
                    assert!((dir.length() - 1.0).abs() < 1e-12);
                    let sample = sample_terrain(planet, dir);
                    assert!(
                        sample.elevation.is_finite(),
                        "{} produced non-finite elevation",
                        planet.name
                    );
                    assert!(
                        sample.biome.is_finite(),
                        "{} produced non-finite biome",
                        planet.name
                    );
                    assert!(
                        (-0.7..=1.5).contains(&sample.elevation),
                        "{} elevation out of bounds: {}",
                        planet.name,
                        sample.elevation
                    );
                    assert!(
                        (0.0..=1.0).contains(&sample.biome),
                        "{} biome out of bounds: {}",
                        planet.name,
                        sample.biome
                    );

                    let radius = surface_radius_norm(planet, dir);
                    assert!(radius.is_finite() && radius > 0.0);
                    if planet.has_ocean {
                        assert!(
                            radius >= 1.0,
                            "{} ocean planets should clamp below sea level, got {radius}",
                            planet.name
                        );
                    }
                    let min_radius = 1.0 - 0.65 * planet.max_terrain_relief;
                    let max_radius = 1.0 + 1.45 * planet.max_terrain_relief;
                    assert!(
                        radius >= min_radius - 1e-9 && radius <= max_radius + 1e-9,
                        "{} surface radius {radius} outside [{min_radius}, {max_radius}]",
                        planet.name
                    );
                    assert!(
                        (radius - surface_radius_norm(planet, dir)).abs() < 1e-15,
                        "{} terrain sampling should be deterministic",
                        planet.name
                    );
                }
            }
        }

        let gas = sample_terrain(planet_with_archetype(PlanetArchetype::GasGiant), DVec3::X);
        assert!(gas.elevation.abs() < 1e-12);
        assert!((gas.biome - 0.5).abs() < 1e-12);
        assert!(
            (surface_radius_norm(planet_with_archetype(PlanetArchetype::GasGiant), DVec3::X) - 1.0)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn rocky_archetypes_have_non_flat_terrain() {
        let dirs = sphere_dirs(24);
        for archetype in [
            PlanetArchetype::Terran,
            PlanetArchetype::Volcanic,
            PlanetArchetype::Glacial,
            PlanetArchetype::Desert,
            PlanetArchetype::Bioluminescent,
            PlanetArchetype::RockyMoon,
        ] {
            let planet = planet_with_archetype(archetype);
            let elevations: Vec<f64> = dirs
                .iter()
                .map(|&d| sample_terrain(planet, d).elevation)
                .collect();
            let min = elevations.iter().copied().fold(f64::INFINITY, f64::min);
            let max = elevations.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert!(
                max - min > 0.01,
                "{} terrain should vary, range was {}..{}",
                planet.name,
                min,
                max
            );
        }
    }

    #[test]
    fn terrain_is_continuous_across_cube_face_seams() {
        let planet = planet_with_archetype(PlanetArchetype::Terran);
        for &v in &[-0.8, -0.2, 0.4, 0.9] {
            let edge_a = cube_uv_to_sphere(4, 1.0, v);
            let edge_b = cube_uv_to_sphere(1, -1.0, v);
            assert!((edge_a - edge_b).length() < 1e-12);
            let ra = surface_radius_norm(planet, edge_a);
            let rb = surface_radius_norm(planet, edge_b);
            assert!(
                (ra - rb).abs() < 1e-12,
                "terrain seam discontinuity: {ra} vs {rb}"
            );
        }
    }

    #[test]
    fn quadtree_action_respects_split_merge_hysteresis_and_max_depth() {
        let size = 2.0_f64;
        assert_eq!(
            quadtree_action(0, size, true, size * 1.0),
            QuadAction::Split
        );
        assert_eq!(
            quadtree_action(0, size, true, size * 3.5),
            QuadAction::Keep,
            "between split and merge thresholds the node should keep its current state"
        );
        assert_eq!(
            quadtree_action(0, size, true, size * 4.0),
            QuadAction::Merge
        );
        assert_eq!(
            quadtree_action(0, size, false, size * 0.5),
            QuadAction::Merge,
            "back-facing nodes should merge regardless of distance"
        );
        assert_eq!(
            quadtree_action(MAX_QUADTREE_DEPTH, size, true, 0.001),
            QuadAction::Keep,
            "nodes at max depth must never split further"
        );
        assert_eq!(
            quadtree_action(MAX_QUADTREE_DEPTH - 1, size, true, 0.001),
            QuadAction::Split
        );
        assert_eq!(
            quadtree_action(MAX_QUADTREE_DEPTH, size, true, size * 5.0),
            QuadAction::Merge
        );
    }

    #[test]
    fn quad_nodes_partition_faces_and_anchor_to_the_surface() {
        let planet = planet_with_archetype(PlanetArchetype::Terran);
        let root = QuadNode::new(4, 0, -1.0, -1.0, 2.0, planet);
        assert_eq!(root.face, 4);
        assert_eq!(root.depth, 0);
        assert!((root.center_dir - DVec3::Z).length() < 1e-12);
        let expected_r = surface_radius_norm(planet, root.center_dir);
        assert!((root.center_pos - root.center_dir * expected_r).length() < 1e-12);
        assert!(root.children.is_none());
        assert!(!root.all_children_ready());

        let children = [
            QuadNode::new(4, 1, -1.0, -1.0, 1.0, planet),
            QuadNode::new(4, 1, 0.0, -1.0, 1.0, planet),
            QuadNode::new(4, 1, -1.0, 0.0, 1.0, planet),
            QuadNode::new(4, 1, 0.0, 0.0, 1.0, planet),
        ];
        for child in &children {
            assert_eq!(child.face, root.face);
            assert_eq!(child.depth, root.depth + 1);
            assert!((child.center_dir.length() - 1.0).abs() < 1e-12);
            assert!(child.size < root.size);
            assert!(child.gpu.is_none());
            assert!(
                child.center_dir.z > 0.0,
                "children should stay on the same cube face half-space"
            );
        }
        // Children sit in each quadrant around the parent center.
        assert!(children[0].center_dir.x < 0.0 && children[0].center_dir.y < 0.0);
        assert!(children[1].center_dir.x > 0.0 && children[1].center_dir.y < 0.0);
        assert!(children[2].center_dir.x < 0.0 && children[2].center_dir.y > 0.0);
        assert!(children[3].center_dir.x > 0.0 && children[3].center_dir.y > 0.0);
    }

    #[test]
    fn patch_constants_match_vertex_layout() {
        const {
            assert!(PATCH_STRIDE == PATCH_GRID_RES + 2);
            assert!(PATCH_VERTEX_COUNT == PATCH_STRIDE * PATCH_STRIDE);
            assert!(PATCH_VERTEX_COUNT <= u16::MAX as usize);
            assert!(MAX_QUADTREE_DEPTH >= 10);
            assert!(PATCH_GRID_RES >= 2);
        }
        // The deepest legal node must be prevented from splitting again.
        assert_eq!(
            quadtree_action(MAX_QUADTREE_DEPTH, 1.0, true, 0.0),
            QuadAction::Keep
        );
        // A full-depth patch edge is still much smaller than the planet radius.
        let patch_edge = 2.0_f64 / 2.0_f64.powi(MAX_QUADTREE_DEPTH as i32);
        assert!(patch_edge > 0.0 && patch_edge < 0.01);
    }
}
