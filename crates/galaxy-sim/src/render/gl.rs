use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use glam::{Mat3, Mat4, Vec3};
use web_sys::{
    WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer, WebGlProgram, WebGlRenderbuffer,
    WebGlShader, WebGlTexture, WebGlUniformLocation, WebGlVertexArrayObject,
};

const BYTES_PER_FLOAT: i32 = std::mem::size_of::<f32>() as i32;

/// One vertex attribute in a static interleaved [`VertexLayout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VertexAttribute {
    pub(crate) location: u32,
    pub(crate) components: i32,
}

/// Static interleaved float vertex layout shared by all mesh builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VertexLayout {
    pub(crate) floats_per_vertex: usize,
    pub(crate) attributes: &'static [VertexAttribute],
}

impl VertexLayout {
    /// Byte stride between consecutive vertices.
    pub(crate) const fn stride_bytes(&self) -> i32 {
        (self.floats_per_vertex * BYTES_PER_FLOAT as usize) as i32
    }

    /// Byte offset of the attribute at `index` within a vertex.
    pub(crate) fn offset_bytes_at(&self, index: usize) -> i32 {
        self.attributes
            .iter()
            .take(index)
            .map(|attr| attr.components * BYTES_PER_FLOAT)
            .sum()
    }

    /// Check that attribute components exactly fill one vertex and locations are unique.
    pub(crate) fn validate(&self) -> bool {
        if self.floats_per_vertex == 0 || self.attributes.is_empty() {
            return false;
        }
        let mut total = 0_i32;
        let mut seen = [false; 16];
        for attr in self.attributes {
            if attr.components <= 0 || attr.location as usize >= seen.len() {
                return false;
            }
            if seen[attr.location as usize] {
                return false;
            }
            seen[attr.location as usize] = true;
            total += attr.components;
        }
        total == self.floats_per_vertex as i32
    }

    /// Configure every attribute and enable it on the currently bound VAO.
    pub(crate) fn apply(&self, gl: &Gl) {
        let stride = self.stride_bytes();
        for (index, attr) in self.attributes.iter().enumerate() {
            gl.enable_vertex_attrib_array(attr.location);
            gl.vertex_attrib_pointer_with_i32(
                attr.location,
                attr.components,
                Gl::FLOAT,
                false,
                stride,
                self.offset_bytes_at(index),
            );
        }
    }
}

const STAR_ATTRIBUTES: &[VertexAttribute] = &[
    VertexAttribute {
        location: 0,
        components: 3,
    },
    VertexAttribute {
        location: 1,
        components: 3,
    },
    VertexAttribute {
        location: 2,
        components: 1,
    },
    VertexAttribute {
        location: 3,
        components: 1,
    },
];
pub(crate) const STAR_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 8,
    attributes: STAR_ATTRIBUTES,
};

const NEBULA_ATTRIBUTES: &[VertexAttribute] = &[
    VertexAttribute {
        location: 0,
        components: 3,
    },
    VertexAttribute {
        location: 1,
        components: 3,
    },
    VertexAttribute {
        location: 2,
        components: 1,
    },
    VertexAttribute {
        location: 3,
        components: 1,
    },
    VertexAttribute {
        location: 4,
        components: 1,
    },
];
pub(crate) const NEBULA_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 9,
    attributes: NEBULA_ATTRIBUTES,
};

const SPHERE_ATTRIBUTES: &[VertexAttribute] = &[
    VertexAttribute {
        location: 0,
        components: 3,
    },
    VertexAttribute {
        location: 1,
        components: 3,
    },
];
pub(crate) const SPHERE_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 6,
    attributes: SPHERE_ATTRIBUTES,
};

const ORBIT_ATTRIBUTES: &[VertexAttribute] = &[VertexAttribute {
    location: 0,
    components: 3,
}];
pub(crate) const ORBIT_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 3,
    attributes: ORBIT_ATTRIBUTES,
};

const RING_ATTRIBUTES: &[VertexAttribute] = &[
    VertexAttribute {
        location: 0,
        components: 3,
    },
    VertexAttribute {
        location: 1,
        components: 2,
    },
];
pub(crate) const RING_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 5,
    attributes: RING_ATTRIBUTES,
};

const TERRAIN_PATCH_ATTRIBUTES: &[VertexAttribute] = &[
    VertexAttribute {
        location: 0,
        components: 3,
    },
    VertexAttribute {
        location: 1,
        components: 3,
    },
    VertexAttribute {
        location: 2,
        components: 3,
    },
    VertexAttribute {
        location: 3,
        components: 1,
    },
    VertexAttribute {
        location: 4,
        components: 1,
    },
];
pub(crate) const TERRAIN_PATCH_LAYOUT: VertexLayout = VertexLayout {
    floats_per_vertex: 11,
    attributes: TERRAIN_PATCH_ATTRIBUTES,
};

/// Pure pass-state bookkeeping. Methods return `true` when the GL state actually changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StateTracker {
    depth_test: bool,
    depth_mask: bool,
    depth_func: u32,
    cull_face: bool,
    cull_mode: u32,
    blend: bool,
    blend_src: u32,
    blend_dst: u32,
    bound_program: Option<u32>,
}

/// Snapshot of pass state used to restore invariants with scoped helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StateSnapshot {
    depth_test: bool,
    depth_mask: bool,
    depth_func: u32,
    cull_face: bool,
    cull_mode: u32,
    blend: bool,
    blend_src: u32,
    blend_dst: u32,
}

impl StateTracker {
    pub(crate) fn new() -> Self {
        // WebGL defaults (the renderer is the sole owner of this context).
        Self {
            depth_test: false,
            depth_mask: true,
            depth_func: Gl::LESS,
            cull_face: false,
            cull_mode: Gl::BACK,
            blend: false,
            blend_src: Gl::ONE,
            blend_dst: Gl::ZERO,
            bound_program: None,
        }
    }

    pub(crate) fn snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            depth_test: self.depth_test,
            depth_mask: self.depth_mask,
            depth_func: self.depth_func,
            cull_face: self.cull_face,
            cull_mode: self.cull_mode,
            blend: self.blend,
            blend_src: self.blend_src,
            blend_dst: self.blend_dst,
        }
    }

    pub(crate) fn set_depth_test(&mut self, enabled: bool) -> bool {
        let changed = self.depth_test != enabled;
        self.depth_test = enabled;
        changed
    }

    pub(crate) fn set_depth_mask(&mut self, enabled: bool) -> bool {
        let changed = self.depth_mask != enabled;
        self.depth_mask = enabled;
        changed
    }

    pub(crate) fn set_depth_func(&mut self, func: u32) -> bool {
        let changed = self.depth_func != func;
        self.depth_func = func;
        changed
    }

    pub(crate) fn set_cull_face(&mut self, enabled: bool) -> bool {
        let changed = self.cull_face != enabled;
        self.cull_face = enabled;
        changed
    }

    pub(crate) fn set_cull_mode(&mut self, mode: u32) -> bool {
        let changed = self.cull_mode != mode;
        self.cull_mode = mode;
        changed
    }

    pub(crate) fn set_blend(&mut self, enabled: bool) -> bool {
        let changed = self.blend != enabled;
        self.blend = enabled;
        changed
    }

    pub(crate) fn set_blend_func(&mut self, src: u32, dst: u32) -> bool {
        let changed = self.blend_src != src || self.blend_dst != dst;
        self.blend_src = src;
        self.blend_dst = dst;
        changed
    }

    pub(crate) fn set_program(&mut self, id: Option<u32>) -> bool {
        let changed = self.bound_program != id;
        self.bound_program = id;
        changed
    }
}

impl Default for StateTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Thin wrapper around GL state calls that suppresses redundant transitions.
pub(crate) struct GlState {
    gl: Gl,
    tracker: StateTracker,
}

impl GlState {
    pub(crate) fn new(gl: &Gl) -> Self {
        Self {
            gl: gl.clone(),
            tracker: StateTracker::new(),
        }
    }

    pub(crate) fn snapshot(&self) -> StateSnapshot {
        self.tracker.snapshot()
    }

    pub(crate) fn restore(&mut self, snapshot: StateSnapshot) {
        self.set_depth_test(snapshot.depth_test);
        self.set_depth_mask(snapshot.depth_mask);
        self.set_depth_func(snapshot.depth_func);
        self.set_cull_face(snapshot.cull_face);
        self.set_cull_mode(snapshot.cull_mode);
        self.set_blend(snapshot.blend);
        self.set_blend_func(snapshot.blend_src, snapshot.blend_dst);
    }

    pub(crate) fn set_depth_test(&mut self, enabled: bool) {
        if self.tracker.set_depth_test(enabled) {
            if enabled {
                self.gl.enable(Gl::DEPTH_TEST);
            } else {
                self.gl.disable(Gl::DEPTH_TEST);
            }
        }
    }

    pub(crate) fn set_depth_mask(&mut self, enabled: bool) {
        if self.tracker.set_depth_mask(enabled) {
            self.gl.depth_mask(enabled);
        }
    }

    pub(crate) fn set_depth_func(&mut self, func: u32) {
        if self.tracker.set_depth_func(func) {
            self.gl.depth_func(func);
        }
    }

    pub(crate) fn set_cull_face(&mut self, enabled: bool) {
        if self.tracker.set_cull_face(enabled) {
            if enabled {
                self.gl.enable(Gl::CULL_FACE);
            } else {
                self.gl.disable(Gl::CULL_FACE);
            }
        }
    }

    pub(crate) fn set_cull_mode(&mut self, mode: u32) {
        if self.tracker.set_cull_mode(mode) {
            self.gl.cull_face(mode);
        }
    }

    pub(crate) fn set_blend(&mut self, enabled: bool) {
        if self.tracker.set_blend(enabled) {
            if enabled {
                self.gl.enable(Gl::BLEND);
            } else {
                self.gl.disable(Gl::BLEND);
            }
        }
    }

    pub(crate) fn set_blend_func(&mut self, src: u32, dst: u32) {
        if self.tracker.set_blend_func(src, dst) {
            self.gl.blend_func(src, dst);
        }
    }

    pub(crate) fn use_program(&mut self, id: u32, program: &WebGlProgram) {
        if self.tracker.set_program(Some(id)) {
            self.gl.use_program(Some(program));
        }
    }
}

/// Normalize uniform names so array uniforms (`uFoo[0]`) share one cache key (`uFoo`).
#[inline]
pub(crate) fn normalize_uniform_name(name: &str) -> &str {
    if name.ends_with(']')
        && let Some(open) = name.rfind('[')
    {
        &name[..open]
    } else {
        name
    }
}

static NEXT_PROGRAM_ID: AtomicU32 = AtomicU32::new(1);

/// Owned shader program with pre-cached uniform locations.
///
/// Uniform locations are enumerated once immediately after linking, so renderer
/// setters never call `get_uniform_location` in hot rendering paths.
pub(crate) struct Program {
    gl: Gl,
    raw: WebGlProgram,
    id: u32,
    uniforms: HashMap<String, Option<WebGlUniformLocation>>,
    destroyed: bool,
}

impl Program {
    pub(crate) fn compile(
        gl: &Gl,
        label: &str,
        vs_src: &str,
        fs_src: &str,
    ) -> Result<Self, String> {
        let vs = compile_shader(gl, Gl::VERTEX_SHADER, label, "vertex", vs_src)?;
        let fs = match compile_shader(gl, Gl::FRAGMENT_SHADER, label, "fragment", fs_src) {
            Ok(shader) => shader,
            Err(err) => {
                gl.delete_shader(Some(&vs));
                return Err(err);
            }
        };
        let raw = match link_program(gl, label, &vs, &fs) {
            Ok(program) => program,
            Err(err) => {
                gl.delete_shader(Some(&vs));
                gl.delete_shader(Some(&fs));
                return Err(err);
            }
        };
        gl.delete_shader(Some(&vs));
        gl.delete_shader(Some(&fs));

        let uniforms = collect_uniform_locations(gl, &raw);
        Ok(Self {
            gl: gl.clone(),
            raw,
            id: NEXT_PROGRAM_ID.fetch_add(1, Ordering::Relaxed),
            uniforms,
            destroyed: false,
        })
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_program(Some(&self.raw));
    }

    #[inline]
    pub(crate) fn bind(&self, state: &mut GlState) {
        state.use_program(self.id, &self.raw);
    }

    #[inline]
    fn loc(&self, name: &str) -> Option<&WebGlUniformLocation> {
        self.uniforms
            .get(normalize_uniform_name(name))
            .and_then(|location| location.as_ref())
    }

    pub(crate) fn set_mat4(&self, gl: &Gl, name: &str, m: &Mat4) {
        if let Some(l) = self.loc(name) {
            gl.uniform_matrix4fv_with_f32_array(Some(l), false, &m.to_cols_array());
        }
    }

    pub(crate) fn set_mat3(&self, gl: &Gl, name: &str, m: &Mat3) {
        if let Some(l) = self.loc(name) {
            gl.uniform_matrix3fv_with_f32_array(Some(l), false, &m.to_cols_array());
        }
    }

    pub(crate) fn set_vec3(&self, gl: &Gl, name: &str, v: Vec3) {
        if let Some(l) = self.loc(name) {
            gl.uniform3f(Some(l), v.x, v.y, v.z);
        }
    }

    pub(crate) fn set_vec2(&self, gl: &Gl, name: &str, x: f32, y: f32) {
        if let Some(l) = self.loc(name) {
            gl.uniform2f(Some(l), x, y);
        }
    }

    pub(crate) fn set_f32(&self, gl: &Gl, name: &str, v: f32) {
        if let Some(l) = self.loc(name) {
            gl.uniform1f(Some(l), v);
        }
    }

    pub(crate) fn set_i32(&self, gl: &Gl, name: &str, v: i32) {
        if let Some(l) = self.loc(name) {
            gl.uniform1i(Some(l), v);
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn collect_uniform_locations(
    gl: &Gl,
    program: &WebGlProgram,
) -> HashMap<String, Option<WebGlUniformLocation>> {
    let mut uniforms = HashMap::new();
    let active_count = gl
        .get_program_parameter(program, Gl::ACTIVE_UNIFORMS)
        .as_f64()
        .unwrap_or(0.0)
        .max(0.0) as u32;
    for index in 0..active_count {
        let Some(info) = gl.get_active_uniform(program, index) else {
            continue;
        };
        let raw_name = info.name();
        let key = normalize_uniform_name(&raw_name).to_owned();
        let location = gl
            .get_uniform_location(program, &raw_name)
            .or_else(|| gl.get_uniform_location(program, &key));
        uniforms.insert(key, location);
    }
    uniforms
}

pub(crate) fn compile_shader(
    gl: &Gl,
    shader_type: u32,
    program_label: &str,
    stage: &str,
    source: &str,
) -> Result<WebGlShader, String> {
    let shader = gl
        .create_shader(shader_type)
        .ok_or_else(|| format!("Unable to create {program_label} {stage} shader"))?;
    gl.shader_source(&shader, source);
    gl.compile_shader(&shader);
    if !gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        let log = gl.get_shader_info_log(&shader).unwrap_or_default();
        gl.delete_shader(Some(&shader));
        return Err(format!(
            "Shader compile error ({program_label} {stage}, context_lost={}): {log}",
            gl.is_context_lost()
        ));
    }
    Ok(shader)
}

pub(crate) fn link_program(
    gl: &Gl,
    program_label: &str,
    vs: &WebGlShader,
    fs: &WebGlShader,
) -> Result<WebGlProgram, String> {
    let program = gl
        .create_program()
        .ok_or_else(|| format!("Unable to create {program_label} WebGLProgram"))?;
    gl.attach_shader(&program, vs);
    gl.attach_shader(&program, fs);
    gl.link_program(&program);

    let linked = gl
        .get_program_parameter(&program, Gl::LINK_STATUS)
        .as_bool()
        .unwrap_or(false);
    if !linked {
        let log = gl.get_program_info_log(&program).unwrap_or_default();
        gl.delete_program(Some(&program));
        return Err(format!(
            "Shader link error ({program_label}, context_lost={}): {log}",
            gl.is_context_lost()
        ));
    }
    Ok(program)
}

/// Owned WebGL buffer (VBO or IBO).
pub(crate) struct Buffer {
    gl: Gl,
    raw: WebGlBuffer,
    destroyed: bool,
}

impl Buffer {
    pub(crate) fn new(gl: &Gl, label: &str) -> Result<Self, String> {
        let raw = gl
            .create_buffer()
            .ok_or_else(|| format!("Failed to create {label}"))?;
        Ok(Self {
            gl: gl.clone(),
            raw,
            destroyed: false,
        })
    }

    pub(crate) fn bind_array(&self) {
        self.gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.raw));
    }

    pub(crate) fn bind_element(&self) {
        self.gl
            .bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&self.raw));
    }

    pub(crate) fn unbind_element(gl: &Gl) {
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, None);
    }

    pub(crate) fn upload_f32(&self, data: &[f32]) {
        unsafe {
            let view = js_sys::Float32Array::view(data);
            self.gl
                .buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
        }
    }

    pub(crate) fn upload_u16_element(&self, data: &[u16]) {
        unsafe {
            let view = js_sys::Uint16Array::view(data);
            self.gl.buffer_data_with_array_buffer_view(
                Gl::ELEMENT_ARRAY_BUFFER,
                &view,
                Gl::STATIC_DRAW,
            );
        }
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_buffer(Some(&self.raw));
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned vertex array object.
pub(crate) struct VertexArray {
    gl: Gl,
    raw: WebGlVertexArrayObject,
    destroyed: bool,
}

impl VertexArray {
    pub(crate) fn new(gl: &Gl, label: &str) -> Result<Self, String> {
        let raw = gl
            .create_vertex_array()
            .ok_or_else(|| format!("Failed to create {label}"))?;
        Ok(Self {
            gl: gl.clone(),
            raw,
            destroyed: false,
        })
    }

    pub(crate) fn bind(&self) {
        self.gl.bind_vertex_array(Some(&self.raw));
    }

    pub(crate) fn unbind(gl: &Gl) {
        gl.bind_vertex_array(None);
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_vertex_array(Some(&self.raw));
    }
}

impl Drop for VertexArray {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned static mesh with VAO, VBO, optional owned IBO, and preconfigured vertex layout.
pub(crate) struct Mesh {
    gl: Gl,
    vao: VertexArray,
    vbo: Buffer,
    ibo: Option<Buffer>,
    count: i32,
}

impl Mesh {
    pub(crate) fn upload(
        gl: &Gl,
        vertices: &[f32],
        layout: &VertexLayout,
        indices: Option<&[u16]>,
        label: &str,
    ) -> Result<Self, String> {
        Self::validate_layout(layout, label)?;
        if !vertices.len().is_multiple_of(layout.floats_per_vertex) {
            return Err(format!(
                "{label} vertex data length {} does not match stride {}",
                vertices.len(),
                layout.floats_per_vertex
            ));
        }
        let vao = VertexArray::new(gl, &format!("{label} VAO"))?;
        let vbo = Buffer::new(gl, &format!("{label} VBO"))?;
        let ibo = match indices {
            Some(_) => Some(Buffer::new(gl, &format!("{label} IBO"))?),
            None => None,
        };

        vao.bind();
        vbo.bind_array();
        vbo.upload_f32(vertices);
        if let (Some(indices), Some(ibo)) = (indices, &ibo) {
            ibo.bind_element();
            ibo.upload_u16_element(indices);
        }
        layout.apply(gl);
        VertexArray::unbind(gl);
        gl.bind_buffer(Gl::ARRAY_BUFFER, None);

        let count = match indices {
            Some(indices) => indices.len() as i32,
            None => (vertices.len() / layout.floats_per_vertex) as i32,
        };
        Ok(Self {
            gl: gl.clone(),
            vao,
            vbo,
            ibo,
            count,
        })
    }

    /// Upload a vertex buffer whose element buffer is owned by a shared cache/quadtree.
    pub(crate) fn upload_with_shared_ibo(
        gl: &Gl,
        vertices: &[f32],
        layout: &VertexLayout,
        shared_ibo: &Buffer,
        label: &str,
    ) -> Result<Self, String> {
        Self::validate_layout(layout, label)?;
        if !vertices.len().is_multiple_of(layout.floats_per_vertex) {
            return Err(format!(
                "{label} vertex data length {} does not match stride {}",
                vertices.len(),
                layout.floats_per_vertex
            ));
        }
        let vao = VertexArray::new(gl, &format!("{label} VAO"))?;
        let vbo = Buffer::new(gl, &format!("{label} VBO"))?;

        vao.bind();
        vbo.bind_array();
        vbo.upload_f32(vertices);
        shared_ibo.bind_element();
        layout.apply(gl);
        VertexArray::unbind(gl);
        gl.bind_buffer(Gl::ARRAY_BUFFER, None);

        Ok(Self {
            gl: gl.clone(),
            vao,
            vbo,
            ibo: None,
            count: (vertices.len() / layout.floats_per_vertex) as i32,
        })
    }

    fn validate_layout(layout: &VertexLayout, label: &str) -> Result<(), String> {
        if layout.validate() {
            Ok(())
        } else {
            Err(format!("{label} has an invalid vertex layout"))
        }
    }

    pub(crate) fn bind(&self) {
        self.vao.bind();
    }

    pub(crate) fn vertex_count(&self) -> i32 {
        self.count
    }

    /// Draw a subrange starting at `first` (used by quality tier point-count fractions).
    pub(crate) fn draw_arrays_count(&self, mode: u32, first: i32, count: i32) {
        let count = count.clamp(0, self.count);
        if count == 0 {
            return;
        }
        self.vao.bind();
        self.gl.draw_arrays(mode, first, count);
    }

    pub(crate) fn draw_elements_u16(&self, mode: u32) {
        self.draw_elements_u16_count(mode, self.count);
    }

    pub(crate) fn draw_elements_u16_count(&self, mode: u32, count: i32) {
        self.vao.bind();
        self.gl
            .draw_elements_with_i32(mode, count, Gl::UNSIGNED_SHORT, 0);
    }

    pub(crate) fn destroy(&mut self) {
        self.vao.destroy();
        self.vbo.destroy();
        if let Some(ibo) = &mut self.ibo {
            ibo.destroy();
        }
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned texture object.
pub(crate) struct Texture {
    gl: Gl,
    raw: WebGlTexture,
    destroyed: bool,
}

impl Texture {
    pub(crate) fn new(gl: &Gl, label: &str) -> Result<Self, String> {
        let raw = gl
            .create_texture()
            .ok_or_else(|| format!("Failed to create {label}"))?;
        Ok(Self {
            gl: gl.clone(),
            raw,
            destroyed: false,
        })
    }

    pub(crate) fn raw(&self) -> &WebGlTexture {
        &self.raw
    }

    pub(crate) fn bind(&self) {
        self.gl.bind_texture(Gl::TEXTURE_2D, Some(&self.raw));
    }

    pub(crate) fn unbind(gl: &Gl) {
        gl.bind_texture(Gl::TEXTURE_2D, None);
    }

    pub(crate) fn allocate_color_2d(
        &self,
        w: i32,
        h: i32,
        internal_fmt: i32,
        pixel_type: u32,
        label: &str,
    ) -> Result<(), String> {
        self.bind();
        self.gl
            .tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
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
        self.gl
            .tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
        self.gl
            .tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, Gl::LINEAR as i32);
        self.gl
            .tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE as i32);
        self.gl
            .tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE as i32);
        Ok(())
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_texture(Some(&self.raw));
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned renderbuffer object.
pub(crate) struct Renderbuffer {
    gl: Gl,
    raw: WebGlRenderbuffer,
    destroyed: bool,
}

impl Renderbuffer {
    pub(crate) fn new_depth(gl: &Gl, w: i32, h: i32) -> Result<Self, String> {
        let raw = gl
            .create_renderbuffer()
            .ok_or_else(|| "Failed to create depth renderbuffer".to_string())?;
        let renderbuffer = Self {
            gl: gl.clone(),
            raw,
            destroyed: false,
        };
        renderbuffer
            .gl
            .bind_renderbuffer(Gl::RENDERBUFFER, Some(&renderbuffer.raw));
        renderbuffer
            .gl
            .renderbuffer_storage(Gl::RENDERBUFFER, Gl::DEPTH_COMPONENT24, w, h);
        renderbuffer.gl.bind_renderbuffer(Gl::RENDERBUFFER, None);
        Ok(renderbuffer)
    }

    pub(crate) fn raw(&self) -> &WebGlRenderbuffer {
        &self.raw
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_renderbuffer(Some(&self.raw));
    }
}

impl Drop for Renderbuffer {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned framebuffer object with attachment helpers.
pub(crate) struct Framebuffer {
    gl: Gl,
    raw: WebGlFramebuffer,
    destroyed: bool,
}

impl Framebuffer {
    pub(crate) fn new(gl: &Gl, label: &str) -> Result<Self, String> {
        let raw = gl
            .create_framebuffer()
            .ok_or_else(|| format!("Failed to create {label}"))?;
        Ok(Self {
            gl: gl.clone(),
            raw,
            destroyed: false,
        })
    }

    pub(crate) fn raw(&self) -> &WebGlFramebuffer {
        &self.raw
    }

    pub(crate) fn bind(&self) {
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.raw));
    }

    pub(crate) fn attach_color_texture(&self, texture: &Texture) {
        self.bind();
        self.gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::COLOR_ATTACHMENT0,
            Gl::TEXTURE_2D,
            Some(texture.raw()),
            0,
        );
    }

    pub(crate) fn attach_depth_renderbuffer(&self, renderbuffer: &Renderbuffer) {
        self.bind();
        self.gl.framebuffer_renderbuffer(
            Gl::FRAMEBUFFER,
            Gl::DEPTH_ATTACHMENT,
            Gl::RENDERBUFFER,
            Some(renderbuffer.raw()),
        );
    }

    pub(crate) fn check_complete(&self, label: &str) -> Result<(), String> {
        self.bind();
        let status = self.gl.check_framebuffer_status(Gl::FRAMEBUFFER);
        if status != Gl::FRAMEBUFFER_COMPLETE {
            self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
            return Err(format!(
                "{label} framebuffer is incomplete (WebGL status 0x{status:04x})"
            ));
        }
        Ok(())
    }

    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.gl.delete_framebuffer(Some(&self.raw));
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Owned offscreen color framebuffer + texture pair.
pub(crate) struct ColorFbo {
    pub(crate) framebuffer: Framebuffer,
    pub(crate) texture: Texture,
}

impl ColorFbo {
    pub(crate) fn new(
        gl: &Gl,
        w: i32,
        h: i32,
        internal_fmt: i32,
        pixel_type: u32,
        label: &str,
    ) -> Result<Self, String> {
        let framebuffer = Framebuffer::new(gl, &format!("{label} framebuffer"))?;
        let texture = Texture::new(gl, &format!("{label} texture"))?;

        let setup = (|| -> Result<(), String> {
            texture.allocate_color_2d(w, h, internal_fmt, pixel_type, label)?;
            framebuffer.attach_color_texture(&texture);
            framebuffer.check_complete(label)?;
            Ok(())
        })();

        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        Texture::unbind(gl);
        setup?;
        Ok(Self {
            framebuffer,
            texture,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_layouts_are_packed_and_validate() {
        for layout in [
            &STAR_LAYOUT,
            &NEBULA_LAYOUT,
            &SPHERE_LAYOUT,
            &ORBIT_LAYOUT,
            &RING_LAYOUT,
            &TERRAIN_PATCH_LAYOUT,
        ] {
            assert!(layout.validate());
            assert_eq!(layout.stride_bytes(), layout.floats_per_vertex as i32 * 4);
            let mut expected_offset = 0;
            for (index, attr) in layout.attributes.iter().enumerate() {
                assert_eq!(layout.offset_bytes_at(index), expected_offset);
                expected_offset += attr.components * 4;
            }
            assert_eq!(expected_offset, layout.stride_bytes());
        }
        assert_eq!(STAR_LAYOUT.offset_bytes_at(3), 28);
        assert_eq!(NEBULA_LAYOUT.offset_bytes_at(4), 32);
        assert_eq!(SPHERE_LAYOUT.offset_bytes_at(1), 12);
        assert_eq!(TERRAIN_PATCH_LAYOUT.offset_bytes_at(4), 40);

        let bad_sum = VertexLayout {
            floats_per_vertex: 5,
            attributes: SPHERE_ATTRIBUTES,
        };
        assert!(!bad_sum.validate());
        let duplicate_location = VertexLayout {
            floats_per_vertex: 6,
            attributes: &[
                VertexAttribute {
                    location: 0,
                    components: 3,
                },
                VertexAttribute {
                    location: 0,
                    components: 3,
                },
            ],
        };
        assert!(!duplicate_location.validate());
    }

    #[test]
    fn uniform_cache_keys_normalize_array_names() {
        assert_eq!(normalize_uniform_name("uColor"), "uColor");
        assert_eq!(normalize_uniform_name("uColors[0]"), "uColors");
        assert_eq!(normalize_uniform_name("uWeights[12]"), "uWeights");
        assert_eq!(normalize_uniform_name("uPlain]"), "uPlain]");
        assert_eq!(normalize_uniform_name("u[Nested][0]"), "u[Nested]");
    }

    #[test]
    fn state_tracker_suppresses_redundant_changes_and_snapshots() {
        let mut state = StateTracker::new();
        assert!(!state.set_depth_test(false));
        assert!(state.set_depth_test(true));
        assert!(!state.set_depth_test(true));
        assert!(!state.set_depth_mask(true));
        assert!(state.set_depth_mask(false));
        assert!(state.set_depth_func(Gl::LEQUAL));
        assert!(!state.set_depth_func(Gl::LEQUAL));
        assert!(state.set_cull_face(true));
        assert!(!state.set_cull_face(true));
        assert!(state.set_cull_mode(Gl::FRONT));
        assert!(!state.set_cull_mode(Gl::FRONT));
        assert!(!state.set_blend(false));
        assert!(state.set_blend(true));
        assert!(state.set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA));
        assert!(!state.set_blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA));
        assert!(state.set_program(Some(7)));
        assert!(!state.set_program(Some(7)));
        assert!(state.set_program(Some(8)));

        let snapshot = state.snapshot();
        assert_eq!(
            snapshot,
            StateSnapshot {
                depth_test: true,
                depth_mask: false,
                depth_func: Gl::LEQUAL,
                cull_face: true,
                cull_mode: Gl::FRONT,
                blend: true,
                blend_src: Gl::SRC_ALPHA,
                blend_dst: Gl::ONE_MINUS_SRC_ALPHA,
            }
        );

        // Restoring the snapshot values only reports changes for fields that differ.
        assert!(state.set_depth_mask(true));
        assert!(state.set_blend(false));
        assert!(state.set_cull_mode(Gl::BACK));
        assert!(state.set_cull_mode(snapshot.cull_mode));
        assert!(state.set_depth_mask(snapshot.depth_mask));
        assert!(state.set_blend(snapshot.blend));
        assert_eq!(state.snapshot(), snapshot);
    }
}
