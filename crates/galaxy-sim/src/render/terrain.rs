//! WebGL2 terrain quadtree mesh management.
//!
//! Terrain height sampling, cube-sphere mapping, and CPU vertex generation live in
//! `sim::terrain`; this module owns only GL patch resources, subdivision state, and uploads
//! through `render::gl`.

use glam::DVec3;
use web_sys::WebGl2RenderingContext as Gl;

use super::gl::{self, Buffer, Mesh};
use crate::sim::lod::advance_patch_blend;
use crate::sim::quality::MAX_PATCH_BUILD_BUDGET;
use crate::sim::terrain::{
    MAX_QUADTREE_DEPTH, MIN_PATCH_GRID_RES, PATCH_GRID_RES, QuadAction, build_patch_vertices,
    build_patch_vertices_with_res, cube_uv_to_sphere, patch_index_count,
    quadtree_action_with_max_depth, surface_radius_norm,
};
use crate::sim::universe::PlanetDef;

/// GPU-uploaded mesh for a single quadtree patch.
pub(crate) struct PatchGpu {
    pub(crate) mesh: Mesh,
    pub(crate) center_local: DVec3,
}

/// Per-patch opacity/overlay flags emitted to the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PatchVisual {
    /// Patch opacity in `[0, 1]`; parent overlays during refinement crossfades use `< 1`.
    pub(crate) alpha: f32,
    /// A fading parent patch is blended over its children without writing/testing depth.
    pub(crate) overlay: bool,
}

impl PatchVisual {
    pub(crate) const OPAQUE: Self = Self {
        alpha: 1.0,
        overlay: false,
    };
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
    /// Crossfade state between this parent patch (`0.0`) and its ready children (`1.0`).
    child_blend: f32,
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
            child_blend: 0.0,
        }
    }

    fn all_children_ready(&self) -> bool {
        match &self.children {
            Some(ch) => ch.iter().all(|c| c.gpu.is_some()),
            None => false,
        }
    }

    fn free_gpu(&mut self) {
        if let Some(mut gpu) = self.gpu.take() {
            gpu.mesh.destroy();
        }
        if let Some(children) = &mut self.children {
            for child in children.iter_mut() {
                child.free_gpu();
            }
        }
    }
}

/// Adaptive 6-face Cube-Sphere Quadtree for a single focused planet.
pub struct PlanetQuadtree {
    pub planet_index: usize,
    pub system_index: usize,
    roots: Vec<QuadNode>,
    shared_ibo: Buffer,
    index_count: i32,
    grid_res: usize,
    destroyed: bool,
    pub active_patch_count: usize,
    pub max_active_depth: u8,
}

impl PlanetQuadtree {
    /// Create the quadtree for a focused planet with a quality-selected patch grid resolution.
    /// `grid_res` is clamped to `MIN_PATCH_GRID_RES..=PATCH_GRID_RES`.
    pub fn new(
        gl: &Gl,
        system_index: usize,
        planet_index: usize,
        planet: &PlanetDef,
        grid_res: usize,
    ) -> Result<Self, String> {
        let grid_res = grid_res.clamp(MIN_PATCH_GRID_RES, PATCH_GRID_RES);
        let stride = grid_res + 2;
        // Build shared index buffer for a grid_res x grid_res patch grid.
        let mut indices: Vec<u16> = Vec::with_capacity(patch_index_count(grid_res));
        for row in 0..(grid_res - 1) {
            for col in 0..(grid_res - 1) {
                let i0 = (row * stride + col) as u16;
                let i1 = i0 + 1;
                let i2 = ((row + 1) * stride + col) as u16;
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
        debug_assert_eq!(indices.len(), patch_index_count(grid_res));

        let shared_ibo = Buffer::new(gl, "quadtree IBO")?;
        shared_ibo.bind_element();
        shared_ibo.upload_u16_element(&indices);
        Buffer::unbind_element(gl);

        let mut roots = Vec::with_capacity(6);
        for face in 0..6 {
            let mut root = QuadNode::new(face, 0, -1.0, -1.0, 2.0, planet);
            match build_patch_gpu(gl, &shared_ibo, &root, planet, grid_res) {
                Ok(gpu) => {
                    root.gpu = Some(gpu);
                    roots.push(root);
                }
                Err(err) => {
                    for root in &mut roots {
                        root.free_gpu();
                    }
                    return Err(err);
                }
            }
        }

        Ok(Self {
            planet_index,
            system_index,
            roots,
            shared_ibo,
            index_count: indices.len() as i32,
            grid_res,
            destroyed: false,
            active_patch_count: 6,
            max_active_depth: 0,
        })
    }

    pub fn index_count(&self) -> i32 {
        self.index_count
    }

    pub fn grid_res(&self) -> usize {
        self.grid_res
    }

    /// Update subdivision based on camera position in planet-local normalized space (`1.0 = planet radius`).
    /// Builds at most `max_builds` new patches per frame (clamped by the quality build budget),
    /// never subdivides past `max_depth` (deeper subtrees merge and free child GPU meshes), and
    /// advances split/merge crossfades using the wall-clock frame delta `dt_seconds`.
    pub fn update(
        &mut self,
        gl: &Gl,
        planet: &PlanetDef,
        cam_local: DVec3,
        dt_seconds: f64,
        max_builds: usize,
        max_depth: u8,
    ) -> Result<(), String> {
        let max_depth = max_depth.min(MAX_QUADTREE_DEPTH);
        let cam_dist = cam_local.length().max(1.00001);
        let cam_dir = cam_local / cam_dist;
        // Conservative horizon cosine so mountain ridges & horizon patches are NEVER clipped prematurely!
        let horizon_cos = (0.86 / cam_dist).clamp(0.0, 0.86);

        let mut builds_remaining = max_builds.min(MAX_PATCH_BUILD_BUDGET);
        for root in &mut self.roots {
            update_node(
                gl,
                &self.shared_ibo,
                root,
                planet,
                cam_local,
                cam_dir,
                horizon_cos,
                self.grid_res,
                max_depth,
                dt_seconds,
                &mut builds_remaining,
            )?;
        }
        Ok(())
    }

    /// Visit all visible leaf patches for rendering this frame without allocating a list.
    /// Each visited patch reports its opacity and whether it is a fading parent overlay.
    pub fn for_each_visible<F>(&mut self, cam_local: DVec3, mut visit: F)
    where
        F: FnMut(&Mesh, DVec3, PatchVisual),
    {
        let cam_dist = cam_local.length().max(1.00001);
        let cam_dir = cam_local / cam_dist;
        let horizon_cos = (0.84 / cam_dist).clamp(0.0, 0.84);

        let mut count = 0usize;
        let mut max_depth = 0u8;
        for root in &self.roots {
            visit_node(
                root,
                cam_dir,
                horizon_cos,
                &mut visit,
                &mut count,
                &mut max_depth,
            );
        }
        self.active_patch_count = count;
        self.max_active_depth = max_depth;
    }

    pub fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        for root in &mut self.roots {
            root.free_gpu();
        }
        self.shared_ibo.destroy();
    }
}

impl Drop for PlanetQuadtree {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[allow(clippy::too_many_arguments)]
fn update_node(
    gl: &Gl,
    shared_ibo: &Buffer,
    node: &mut QuadNode,
    planet: &PlanetDef,
    cam_local: DVec3,
    cam_dir: DVec3,
    horizon_cos: f64,
    grid_res: usize,
    max_depth: u8,
    dt_seconds: f64,
    builds_remaining: &mut usize,
) -> Result<(), String> {
    // Ensure node itself has GPU data
    if node.gpu.is_none() {
        if *builds_remaining > 0 {
            node.gpu = Some(build_patch_gpu(gl, shared_ibo, node, planet, grid_res)?);
            *builds_remaining -= 1;
        } else {
            return Ok(());
        }
    }

    // If quality lowered the allowed depth, collapse deeper subtrees and release their GPU data.
    if node.depth >= max_depth {
        if let Some(mut children) = node.children.take() {
            for child in children.iter_mut() {
                child.free_gpu();
            }
            node.child_blend = 0.0;
        }
        return Ok(());
    }

    let dist = (cam_local - node.center_pos).length();
    // Angular margin so large patches near the limb aren't prematurely culled
    let angular_margin = (node.size * 0.95).min(1.5);
    let visible_hemisphere = node.center_dir.dot(cam_dir) > (horizon_cos - angular_margin);

    let action =
        quadtree_action_with_max_depth(node.depth, node.size, visible_hemisphere, dist, max_depth);

    match action {
        QuadAction::Split => {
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
                node.child_blend = 0.0;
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
                        grid_res,
                        max_depth,
                        dt_seconds,
                        builds_remaining,
                    )?;
                }
            }
        }
        QuadAction::Merge => {
            if node.children.is_some() && !node.all_children_ready() {
                // Children were never displayed (parent was still the visible patch), so freeing
                // them cannot pop.
                if let Some(mut children) = node.children.take() {
                    for child in children.iter_mut() {
                        child.free_gpu();
                    }
                }
                node.child_blend = 0.0;
            }
        }
        QuadAction::Keep => {}
    }

    // Finish any in-flight crossfade once all four children exist, and ramp back down before
    // freeing children on merge so refinement/coarsening never flashes in a single frame.
    if node.children.is_some() && node.all_children_ready() {
        let target = if action == QuadAction::Merge {
            0.0
        } else {
            1.0
        };
        node.child_blend = advance_patch_blend(node.child_blend, target, dt_seconds);
        if action == QuadAction::Merge && node.child_blend <= 0.001 {
            if let Some(mut children) = node.children.take() {
                for child in children.iter_mut() {
                    child.free_gpu();
                }
            }
            node.child_blend = 0.0;
        }
    }

    Ok(())
}

fn visit_node<F>(
    node: &QuadNode,
    cam_dir: DVec3,
    horizon_cos: f64,
    visit: &mut F,
    count: &mut usize,
    max_depth: &mut u8,
) where
    F: FnMut(&Mesh, DVec3, PatchVisual),
{
    let angular_margin = (node.size * 1.15).min(1.65);
    if node.depth >= 1 && node.center_dir.dot(cam_dir) < (horizon_cos - angular_margin) {
        return;
    }

    if node.all_children_ready()
        && let Some(children) = &node.children
    {
        if node.child_blend <= 0.001
            && let Some(gpu) = &node.gpu
        {
            *max_depth = (*max_depth).max(node.depth);
            *count += 1;
            visit(&gpu.mesh, gpu.center_local, PatchVisual::OPAQUE);
            return;
        }
        for child in children.iter() {
            visit_node(child, cam_dir, horizon_cos, visit, count, max_depth);
        }
        // Parent overlay fades inversely to the children's visibility; depth stays with the
        // children (overlay is drawn depth-test/write disabled by the renderer).
        let parent_alpha = 1.0 - node.child_blend;
        if parent_alpha > 0.001
            && let Some(gpu) = &node.gpu
        {
            visit(
                &gpu.mesh,
                gpu.center_local,
                PatchVisual {
                    alpha: parent_alpha,
                    overlay: true,
                },
            );
        }
        return;
    }

    if let Some(gpu) = &node.gpu {
        *max_depth = (*max_depth).max(node.depth);
        *count += 1;
        visit(&gpu.mesh, gpu.center_local, PatchVisual::OPAQUE);
    }
}

/// Upload a CPU-generated patch vertex buffer to WebGL2 via the shared GL abstraction.
fn build_patch_gpu(
    gl: &Gl,
    shared_ibo: &Buffer,
    node: &QuadNode,
    planet: &PlanetDef,
    grid_res: usize,
) -> Result<PatchGpu, String> {
    let center_local = node.center_pos;
    let vertices = if grid_res == PATCH_GRID_RES {
        build_patch_vertices(
            node.face,
            node.u_min,
            node.v_min,
            node.size,
            center_local,
            planet,
        )
    } else {
        build_patch_vertices_with_res(
            node.face,
            node.u_min,
            node.v_min,
            node.size,
            center_local,
            planet,
            grid_res,
        )
    };

    let mesh = Mesh::upload_with_shared_ibo(
        gl,
        &vertices,
        &gl::TERRAIN_PATCH_LAYOUT,
        shared_ibo,
        "terrain patch",
    )?;

    Ok(PatchGpu { mesh, center_local })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::universe::PlanetArchetype;
    use crate::test_universe;

    fn planet_with_archetype(archetype: PlanetArchetype) -> &'static PlanetDef {
        test_universe()
            .systems
            .iter()
            .flat_map(|s| s.planets.iter())
            .find(|p| p.archetype == archetype)
            .expect("hero catalog should cover every archetype")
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
}
