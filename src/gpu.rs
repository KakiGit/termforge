//! Optional GPU 3D backend: headless EGL + OpenGL ES, loaded at runtime.
//!
//! No link-time GPU dependency is required. If EGL/GLES cannot be loaded or no
//! GPU context can be created, [`GpuRenderer::new`] returns an error and callers
//! should fall back to [`super::raster::SoftwareRenderer`] through
//! [`super::viewport::Viewport`].

#[cfg(unix)]
use std::ffi::c_void;

use super::framebuffer::{Framebuffer, Rgb};
use super::math::Camera;
use super::mesh::Mesh;

#[cfg(unix)]
mod sys {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::ptr;
    use std::rc::Rc;

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    const RTLD_NOW: c_int = 2;

    pub const EGL_PLATFORM_DEVICE_EXT: u32 = 0x31DD;
    pub const EGL_PLATFORM_SURFACELESS_MESA: u32 = 0x313D;
    pub const EGL_OPENGL_ES_API: u32 = 0x30A0;
    pub const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
    pub const EGL_NONE: i32 = 0x3038;

    pub const GL_FRAMEBUFFER: u32 = 0x8D40;
    pub const GL_RENDERBUFFER: u32 = 0x8D41;
    pub const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
    pub const GL_DEPTH_ATTACHMENT: u32 = 0x8D00;
    pub const GL_RGBA8: u32 = 0x8058;
    pub const GL_DEPTH_COMPONENT24: u32 = 0x81A6;
    pub const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
    pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
    pub const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
    pub const GL_DEPTH_TEST: u32 = 0x0B71;
    pub const GL_LESS: u32 = 0x0201;
    pub const GL_VERTEX_SHADER: u32 = 0x8B31;
    pub const GL_FRAGMENT_SHADER: u32 = 0x8B30;
    pub const GL_COMPILE_STATUS: u32 = 0x8B81;
    pub const GL_LINK_STATUS: u32 = 0x8B82;
    pub const GL_ARRAY_BUFFER: u32 = 0x8892;
    pub const GL_ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
    pub const GL_STATIC_DRAW: u32 = 0x88E4;
    pub const GL_FLOAT: u32 = 0x1406;
    pub const GL_TRIANGLES: u32 = 0x0004;
    pub const GL_UNSIGNED_INT: u32 = 0x1405;
    pub const GL_UNSIGNED_BYTE: u32 = 0x1401;
    pub const GL_RGBA: u32 = 0x1908;
    pub const GL_RENDERER: u32 = 0x1F01;
    pub const GL_VERSION: u32 = 0x1F02;
    pub const GL_TEXTURE_2D: u32 = 0x0DE1;
    pub const GL_TEXTURE0: u32 = 0x84C0;
    pub const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
    pub const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
    pub const GL_TEXTURE_WRAP_S: u32 = 0x2802;
    pub const GL_TEXTURE_WRAP_T: u32 = 0x2803;
    pub const GL_NEAREST: i32 = 0x2600;
    pub const GL_CLAMP_TO_EDGE: i32 = 0x812F;

    pub type EglDisplay = *mut c_void;
    pub type EglContext = *mut c_void;
    pub type EglSurface = *mut c_void;
    pub type EglConfig = *mut c_void;
    pub type EglInt = i32;
    pub type EglBoolean = u32;
    pub type EglEnum = u32;
    pub type EglAttrib = isize;

    pub type FnEglGetDisplay = unsafe extern "C" fn(EglEnum) -> EglDisplay;
    pub type FnEglGetPlatformDisplay =
        unsafe extern "C" fn(EglEnum, *mut c_void, *const EglAttrib) -> EglDisplay;
    pub type FnEglInitialize =
        unsafe extern "C" fn(EglDisplay, *mut EglInt, *mut EglInt) -> EglBoolean;
    pub type FnEglBindApi = unsafe extern "C" fn(EglEnum) -> EglBoolean;
    pub type FnEglCreateContext =
        unsafe extern "C" fn(EglDisplay, EglConfig, EglContext, *const EglInt) -> EglContext;
    pub type FnEglMakeCurrent =
        unsafe extern "C" fn(EglDisplay, EglSurface, EglSurface, EglContext) -> EglBoolean;
    pub type FnEglDestroyContext = unsafe extern "C" fn(EglDisplay, EglContext) -> EglBoolean;
    pub type FnEglTerminate = unsafe extern "C" fn(EglDisplay) -> EglBoolean;

    pub struct GlApi {
        pub get_string: unsafe extern "C" fn(u32) -> *const c_char,
        pub get_error: unsafe extern "C" fn() -> u32,
        pub create_shader: unsafe extern "C" fn(u32) -> u32,
        pub shader_source: unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32),
        pub compile_shader: unsafe extern "C" fn(u32),
        pub get_shaderiv: unsafe extern "C" fn(u32, u32, *mut i32),
        pub get_shader_info_log: unsafe extern "C" fn(u32, i32, *mut i32, *mut c_char),
        pub delete_shader: unsafe extern "C" fn(u32),
        pub create_program: unsafe extern "C" fn() -> u32,
        pub attach_shader: unsafe extern "C" fn(u32, u32),
        pub link_program: unsafe extern "C" fn(u32),
        pub get_programiv: unsafe extern "C" fn(u32, u32, *mut i32),
        pub get_program_info_log: unsafe extern "C" fn(u32, i32, *mut i32, *mut c_char),
        pub delete_program: unsafe extern "C" fn(u32),
        pub use_program: unsafe extern "C" fn(u32),
        pub get_attrib_location: unsafe extern "C" fn(u32, *const c_char) -> i32,
        pub get_uniform_location: unsafe extern "C" fn(u32, *const c_char) -> i32,
        pub gen_buffers: unsafe extern "C" fn(i32, *mut u32),
        pub bind_buffer: unsafe extern "C" fn(u32, u32),
        pub buffer_data: unsafe extern "C" fn(u32, isize, *const c_void, u32),
        pub delete_buffers: unsafe extern "C" fn(i32, *const u32),
        pub vertex_attrib_pointer: unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void),
        pub enable_vertex_attrib_array: unsafe extern "C" fn(u32),
        pub disable_vertex_attrib_array: unsafe extern "C" fn(u32),
        pub draw_elements: unsafe extern "C" fn(u32, i32, u32, *const c_void),
        pub draw_arrays: unsafe extern "C" fn(u32, i32, i32),
        pub read_pixels: unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void),
        pub uniform_matrix4fv: unsafe extern "C" fn(i32, i32, u8, *const f32),
        pub viewport: unsafe extern "C" fn(i32, i32, i32, i32),
        pub clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
        pub clear: unsafe extern "C" fn(u32),
        pub enable: unsafe extern "C" fn(u32),
        pub disable: unsafe extern "C" fn(u32),
        pub active_texture: unsafe extern "C" fn(u32),
        pub gen_textures: unsafe extern "C" fn(i32, *mut u32),
        pub delete_textures: unsafe extern "C" fn(i32, *const u32),
        pub bind_texture: unsafe extern "C" fn(u32, u32),
        pub tex_image_2d:
            unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void),
        pub tex_sub_image_2d:
            unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void),
        pub tex_parameteri: unsafe extern "C" fn(u32, u32, i32),
        pub uniform1i: unsafe extern "C" fn(i32, i32),
        pub depth_func: unsafe extern "C" fn(u32),
        pub gen_framebuffers: unsafe extern "C" fn(i32, *mut u32),
        pub bind_framebuffer: unsafe extern "C" fn(u32, u32),
        pub delete_framebuffers: unsafe extern "C" fn(i32, *const u32),
        pub gen_renderbuffers: unsafe extern "C" fn(i32, *mut u32),
        pub bind_renderbuffer: unsafe extern "C" fn(u32, u32),
        pub delete_renderbuffers: unsafe extern "C" fn(i32, *const u32),
        pub renderbuffer_storage: unsafe extern "C" fn(u32, u32, i32, i32),
        pub framebuffer_renderbuffer: unsafe extern "C" fn(u32, u32, u32, u32),
        pub check_framebuffer_status: unsafe extern "C" fn(u32) -> u32,
        pub gen_vertex_arrays: Option<unsafe extern "C" fn(i32, *mut u32)>,
        pub bind_vertex_array: Option<unsafe extern "C" fn(u32)>,
        pub delete_vertex_arrays: Option<unsafe extern "C" fn(i32, *const u32)>,
    }

    impl GlApi {
        fn load(loader: &Loader) -> Result<Self, String> {
            Ok(Self {
                get_string: loader.gl("glGetString")?,
                get_error: loader.gl("glGetError")?,
                create_shader: loader.gl("glCreateShader")?,
                shader_source: loader.gl("glShaderSource")?,
                compile_shader: loader.gl("glCompileShader")?,
                get_shaderiv: loader.gl("glGetShaderiv")?,
                get_shader_info_log: loader.gl("glGetShaderInfoLog")?,
                delete_shader: loader.gl("glDeleteShader")?,
                create_program: loader.gl("glCreateProgram")?,
                attach_shader: loader.gl("glAttachShader")?,
                link_program: loader.gl("glLinkProgram")?,
                get_programiv: loader.gl("glGetProgramiv")?,
                get_program_info_log: loader.gl("glGetProgramInfoLog")?,
                delete_program: loader.gl("glDeleteProgram")?,
                use_program: loader.gl("glUseProgram")?,
                get_attrib_location: loader.gl("glGetAttribLocation")?,
                get_uniform_location: loader.gl("glGetUniformLocation")?,
                gen_buffers: loader.gl("glGenBuffers")?,
                bind_buffer: loader.gl("glBindBuffer")?,
                buffer_data: loader.gl("glBufferData")?,
                delete_buffers: loader.gl("glDeleteBuffers")?,
                vertex_attrib_pointer: loader.gl("glVertexAttribPointer")?,
                enable_vertex_attrib_array: loader.gl("glEnableVertexAttribArray")?,
                disable_vertex_attrib_array: loader.gl("glDisableVertexAttribArray")?,
                draw_elements: loader.gl("glDrawElements")?,
                draw_arrays: loader.gl("glDrawArrays")?,
                read_pixels: loader.gl("glReadPixels")?,
                uniform_matrix4fv: loader.gl("glUniformMatrix4fv")?,
                viewport: loader.gl("glViewport")?,
                clear_color: loader.gl("glClearColor")?,
                clear: loader.gl("glClear")?,
                enable: loader.gl("glEnable")?,
                disable: loader.gl("glDisable")?,
                active_texture: loader.gl("glActiveTexture")?,
                gen_textures: loader.gl("glGenTextures")?,
                delete_textures: loader.gl("glDeleteTextures")?,
                bind_texture: loader.gl("glBindTexture")?,
                tex_image_2d: loader.gl("glTexImage2D")?,
                tex_sub_image_2d: loader.gl("glTexSubImage2D")?,
                tex_parameteri: loader.gl("glTexParameteri")?,
                uniform1i: loader.gl("glUniform1i")?,
                depth_func: loader.gl("glDepthFunc")?,
                gen_framebuffers: loader.gl("glGenFramebuffers")?,
                bind_framebuffer: loader.gl("glBindFramebuffer")?,
                delete_framebuffers: loader.gl("glDeleteFramebuffers")?,
                gen_renderbuffers: loader.gl("glGenRenderbuffers")?,
                bind_renderbuffer: loader.gl("glBindRenderbuffer")?,
                delete_renderbuffers: loader.gl("glDeleteRenderbuffers")?,
                renderbuffer_storage: loader.gl("glRenderbufferStorage")?,
                framebuffer_renderbuffer: loader.gl("glFramebufferRenderbuffer")?,
                check_framebuffer_status: loader.gl("glCheckFramebufferStatus")?,
                gen_vertex_arrays: loader.gl("glGenVertexArrays").ok(),
                bind_vertex_array: loader.gl("glBindVertexArray").ok(),
                delete_vertex_arrays: loader.gl("glDeleteVertexArrays").ok(),
            })
        }
    }

    struct Loader {
        egl_lib: *mut c_void,
        gl_lib: *mut c_void,
    }

    impl Loader {
        fn open() -> Result<Self, String> {
            let egl_lib = load_library(&["libEGL.so.1", "libEGL.so", "libEGL.dylib"])?;
            let gl_lib = match load_library(&["libGLESv2.so.2", "libGLESv2.so", "libGLESv2.dylib"])
            {
                Ok(gl) => gl,
                Err(error) => {
                    unsafe { dlclose(egl_lib) };
                    return Err(error);
                }
            };
            Ok(Self { egl_lib, gl_lib })
        }

        fn egl<T: Copy>(&self, name: &str) -> Result<T, String> {
            load_symbol(self.egl_lib, name)
        }

        fn gl<T: Copy>(&self, name: &str) -> Result<T, String> {
            load_symbol(self.gl_lib, name)
        }
    }

    impl Drop for Loader {
        fn drop(&mut self) {
            unsafe {
                if !self.gl_lib.is_null() {
                    dlclose(self.gl_lib);
                }
                if !self.egl_lib.is_null() {
                    dlclose(self.egl_lib);
                }
            }
        }
    }

    pub struct Backend {
        pub api: GlApi,
        pub renderer: String,
        pub version: String,
        _loader: Rc<Loader>,
        display: EglDisplay,
        context: EglContext,
        destroy_context: FnEglDestroyContext,
        terminate: FnEglTerminate,
    }

    impl Backend {
        pub fn open() -> Result<Self, String> {
            let loader = Rc::new(Loader::open()?);
            let egl_get_display: Option<FnEglGetDisplay> = loader.egl("eglGetDisplay").ok();
            let egl_get_platform: Option<FnEglGetPlatformDisplay> =
                loader.egl("eglGetPlatformDisplay").ok();
            let initialize: FnEglInitialize = loader.egl("eglInitialize")?;
            let bind_api: FnEglBindApi = loader.egl("eglBindAPI")?;
            let create_context: FnEglCreateContext = loader.egl("eglCreateContext")?;
            let make_current: FnEglMakeCurrent = loader.egl("eglMakeCurrent")?;
            let destroy_context: FnEglDestroyContext = loader.egl("eglDestroyContext")?;
            let terminate: FnEglTerminate = loader.egl("eglTerminate")?;
            let api = GlApi::load(&loader)?;

            let (display, context) = create_context_for(EglHooks {
                get_display: egl_get_display,
                get_platform: egl_get_platform,
                initialize,
                bind_api,
                create_context,
                make_current,
                destroy_context,
                terminate,
            })?;
            let renderer = unsafe { symbol_string((api.get_string)(GL_RENDERER)) };
            let version = unsafe { symbol_string((api.get_string)(GL_VERSION)) };
            Ok(Self {
                api,
                renderer,
                version,
                _loader: loader,
                display,
                context,
                destroy_context,
                terminate,
            })
        }
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            unsafe {
                (self.destroy_context)(self.display, self.context);
                (self.terminate)(self.display);
            }
        }
    }

    struct EglHooks {
        get_display: Option<FnEglGetDisplay>,
        get_platform: Option<FnEglGetPlatformDisplay>,
        initialize: FnEglInitialize,
        bind_api: FnEglBindApi,
        create_context: FnEglCreateContext,
        make_current: FnEglMakeCurrent,
        destroy_context: FnEglDestroyContext,
        terminate: FnEglTerminate,
    }

    fn create_context_for(hooks: EglHooks) -> Result<(EglDisplay, EglContext), String> {
        let mut display: EglDisplay = ptr::null_mut();
        for platform in [EGL_PLATFORM_DEVICE_EXT, EGL_PLATFORM_SURFACELESS_MESA] {
            let Some(get) = hooks.get_platform else {
                break;
            };
            let candidate = unsafe { get(platform, ptr::null_mut(), ptr::null()) };
            if try_initialize(candidate, hooks.initialize) {
                display = candidate;
                break;
            }
        }
        if display.is_null()
            && let Some(get) = hooks.get_display
        {
            let candidate = unsafe { get(0) };
            if try_initialize(candidate, hooks.initialize) {
                display = candidate;
            }
        }
        if display.is_null() {
            return Err("no usable EGL display".to_string());
        }
        if unsafe { (hooks.bind_api)(EGL_OPENGL_ES_API) } == 0 {
            unsafe { (hooks.terminate)(display) };
            return Err("EGL bind API failed".to_string());
        }
        let mut context: EglContext = ptr::null_mut();
        for version in [3, 2] {
            let attrs = [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE];
            context = unsafe {
                (hooks.create_context)(display, ptr::null_mut(), ptr::null_mut(), attrs.as_ptr())
            };
            if !context.is_null() {
                break;
            }
        }
        if context.is_null() {
            unsafe { (hooks.terminate)(display) };
            return Err("EGL context creation failed".to_string());
        }
        if unsafe { (hooks.make_current)(display, ptr::null_mut(), ptr::null_mut(), context) } == 0
        {
            unsafe {
                (hooks.destroy_context)(display, context);
                (hooks.terminate)(display);
            }
            return Err("EGL make-current failed".to_string());
        }
        Ok((display, context))
    }

    fn try_initialize(display: EglDisplay, initialize: FnEglInitialize) -> bool {
        if display.is_null() {
            return false;
        }
        let mut major = 0;
        let mut minor = 0;
        unsafe { initialize(display, &mut major, &mut minor) != 0 }
    }

    fn load_library(names: &[&str]) -> Result<*mut c_void, String> {
        for name in names {
            let Ok(c_name) = CString::new(*name) else {
                continue;
            };
            let handle = unsafe { dlopen(c_name.as_ptr(), RTLD_NOW) };
            if !handle.is_null() {
                return Ok(handle);
            }
        }
        Err("could not load EGL/GLES libraries".to_string())
    }

    fn load_symbol<T: Copy>(handle: *mut c_void, name: &str) -> Result<T, String> {
        let c_name = CString::new(name).map_err(|_| "invalid symbol name".to_string())?;
        let pointer = unsafe { dlsym(handle, c_name.as_ptr()) };
        if pointer.is_null() {
            return Err(format!("missing GPU symbol: {name}"));
        }
        let symbol: T = unsafe { std::mem::transmute_copy(&pointer) };
        Ok(symbol)
    }

    fn symbol_string(pointer: *const c_char) -> String {
        if pointer.is_null() {
            return "unknown".to_string();
        }
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .trim()
            .to_string()
    }
}

const VERTEX_SHADER: &str = r#"
attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec4 a_color;
uniform mat4 u_mvp;
varying vec3 v_normal;
varying vec4 v_color;
void main() {
    v_normal = a_normal;
    v_color = a_color;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const FRAGMENT_SHADER: &str = r#"
precision mediump float;
varying vec3 v_normal;
varying vec4 v_color;
void main() {
    vec3 n = normalize(v_normal);
    vec3 key_light = normalize(vec3(0.42, 0.78, 0.55));
    vec3 fill_light = normalize(vec3(-0.55, 0.20, -0.60));
    float key = max(dot(n, key_light), 0.0);
    float fill = max(dot(n, fill_light), 0.0) * 0.22;
    vec3 rgb = v_color.rgb * (0.38 + 0.68 * key + fill);
    gl_FragColor = vec4(rgb, 1.0);
}
"#;

const TEXTURE_VERTEX_SHADER: &str = r#"
attribute vec2 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

const TEXTURE_FRAGMENT_SHADER: &str = r#"
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
"#;

const VERTEX_STRIDE_BYTES: i32 = 10 * 4;

#[cfg_attr(not(unix), allow(dead_code))]
pub struct GpuRenderer {
    width: i32,
    height: i32,
    renderer_name: String,
    gl_version: String,
    program: u32,
    vbo: u32,
    ebo: u32,
    vao: Option<u32>,
    fbo: u32,
    color_rb: u32,
    depth_rb: u32,
    pos_loc: i32,
    normal_loc: i32,
    color_loc: i32,
    mvp_loc: i32,
    texture_program: u32,
    texture_vbo: u32,
    texture_vao: Option<u32>,
    texture: u32,
    texture_width: i32,
    texture_height: i32,
    readback: Vec<u8>,
    tex_pos_loc: i32,
    tex_uv_loc: i32,
    tex_sampler_loc: i32,
    #[cfg(unix)]
    backend: Option<sys::Backend>,
}

impl GpuRenderer {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        #[cfg(unix)]
        {
            Self::new_unix(width.max(1), height.max(1))
        }
        #[cfg(not(unix))]
        {
            let _ = (width, height);
            Err("GPU backend requires Unix EGL/GLES dynamic libraries".to_string())
        }
    }

    pub fn renderer_name(&self) -> &str {
        &self.renderer_name
    }

    pub fn gl_version(&self) -> &str {
        &self.gl_version
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn resize(&mut self, width: i32, height: i32) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return Ok(());
        }
        self.delete_target();
        self.width = width;
        self.height = height;
        self.create_target()
    }

    /// Render `mesh` into `out` using the GPU and read the RGBA pixels back.
    ///
    /// `aspect` is the physical viewport aspect ratio (width / height).
    pub fn render(
        &mut self,
        mesh: &Mesh,
        camera: &Camera,
        aspect: f32,
        background: Rgb,
        out: &mut Framebuffer,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            self.render_unix(mesh, camera, aspect, background, out)
        }
        #[cfg(not(unix))]
        {
            let _ = (mesh, camera, aspect, background, out);
            Err("GPU backend unavailable".to_string())
        }
    }

    /// Render an RGBA8 pixel buffer through the GPU into `out` and read it back.
    /// Row 0 of `rgba` is the top row of the image.
    pub fn render_texture(
        &mut self,
        width: i32,
        height: i32,
        rgba: &[u8],
        out: &mut Framebuffer,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            self.render_texture_unix(width, height, rgba, out)
        }
        #[cfg(not(unix))]
        {
            let _ = (width, height, rgba, out);
            Err("GPU backend unavailable".to_string())
        }
    }

    #[cfg(unix)]
    fn new_unix(width: i32, height: i32) -> Result<Self, String> {
        use sys::*;
        let backend = Backend::open()?;
        let api = &backend.api;
        let renderer_name = backend.renderer.clone();
        let gl_version = backend.version.clone();
        let program = compile_program(api)?;
        let texture_program = compile_texture_program(api)?;
        let mut vbo = 0u32;
        let mut ebo = 0u32;
        let mut texture_vbo = 0u32;
        unsafe {
            (api.gen_buffers)(1, &mut vbo);
            (api.gen_buffers)(1, &mut ebo);
            (api.gen_buffers)(1, &mut texture_vbo);
        }
        let quad: [f32; 24] = [
            -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, -1.0, -1.0, 0.0, 1.0,
            1.0, 1.0, 1.0, 0.0, 1.0, -1.0, 1.0, 1.0,
        ];
        unsafe {
            (api.bind_buffer)(GL_ARRAY_BUFFER, texture_vbo);
            (api.buffer_data)(
                GL_ARRAY_BUFFER,
                std::mem::size_of_val(&quad) as isize,
                quad.as_ptr().cast(),
                GL_STATIC_DRAW,
            );
            (api.bind_buffer)(GL_ARRAY_BUFFER, 0);
        }
        let mut texture = 0u32;
        unsafe {
            (api.gen_textures)(1, &mut texture);
            (api.bind_texture)(GL_TEXTURE_2D, texture);
            (api.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
            (api.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
            (api.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            (api.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            (api.bind_texture)(GL_TEXTURE_2D, 0);
        }
        let mut texture_vao = None;
        if let (Some(generate), Some(bind)) = (api.gen_vertex_arrays, api.bind_vertex_array) {
            let mut id = 0u32;
            unsafe {
                generate(1, &mut id);
                bind(id);
            }
            texture_vao = Some(id);
        }
        let mut vao = None;
        if let (Some(generate), Some(bind)) = (api.gen_vertex_arrays, api.bind_vertex_array) {
            let mut id = 0u32;
            unsafe {
                generate(1, &mut id);
                bind(id);
            }
            vao = Some(id);
        }
        let (pos_loc, normal_loc, color_loc, mvp_loc) = unsafe {
            (
                (api.get_attrib_location)(program, c_name("a_pos").as_ptr()),
                (api.get_attrib_location)(program, c_name("a_normal").as_ptr()),
                (api.get_attrib_location)(program, c_name("a_color").as_ptr()),
                (api.get_uniform_location)(program, c_name("u_mvp").as_ptr()),
            )
        };
        let (tex_pos_loc, tex_uv_loc, tex_sampler_loc) = unsafe {
            (
                (api.get_attrib_location)(texture_program, c_name("a_pos").as_ptr()),
                (api.get_attrib_location)(texture_program, c_name("a_uv").as_ptr()),
                (api.get_uniform_location)(texture_program, c_name("u_tex").as_ptr()),
            )
        };
        let mut renderer = Self {
            width,
            height,
            renderer_name,
            gl_version,
            program,
            vbo,
            ebo,
            vao,
            fbo: 0,
            color_rb: 0,
            depth_rb: 0,
            pos_loc,
            normal_loc,
            color_loc,
            mvp_loc,
            texture_program,
            texture_vbo,
            texture_vao,
            texture,
            texture_width: 0,
            texture_height: 0,
            readback: Vec::new(),
            tex_pos_loc,
            tex_uv_loc,
            tex_sampler_loc,
            backend: Some(backend),
        };
        renderer.create_target()?;
        Ok(renderer)
    }

    #[cfg(unix)]
    fn api(&self) -> &sys::GlApi {
        &self
            .backend
            .as_ref()
            .expect("GL backend is present on Unix")
            .api
    }

    #[cfg(unix)]
    fn create_target(&mut self) -> Result<(), String> {
        use sys::*;
        let api = self.api();
        let mut fbo = 0u32;
        let mut color_rb = 0u32;
        let mut depth_rb = 0u32;
        unsafe {
            (api.gen_framebuffers)(1, &mut fbo);
            (api.gen_renderbuffers)(1, &mut color_rb);
            (api.gen_renderbuffers)(1, &mut depth_rb);
            (api.bind_framebuffer)(GL_FRAMEBUFFER, fbo);
            (api.bind_renderbuffer)(GL_RENDERBUFFER, color_rb);
            (api.renderbuffer_storage)(GL_RENDERBUFFER, GL_RGBA8, self.width, self.height);
            (api.framebuffer_renderbuffer)(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_RENDERBUFFER,
                color_rb,
            );
            (api.bind_renderbuffer)(GL_RENDERBUFFER, depth_rb);
            (api.renderbuffer_storage)(
                GL_RENDERBUFFER,
                GL_DEPTH_COMPONENT24,
                self.width,
                self.height,
            );
            (api.framebuffer_renderbuffer)(
                GL_FRAMEBUFFER,
                GL_DEPTH_ATTACHMENT,
                GL_RENDERBUFFER,
                depth_rb,
            );
            let status = (api.check_framebuffer_status)(GL_FRAMEBUFFER);
            (api.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            (api.bind_renderbuffer)(GL_RENDERBUFFER, 0);
            if status != GL_FRAMEBUFFER_COMPLETE {
                (api.delete_framebuffers)(1, &fbo);
                (api.delete_renderbuffers)(1, &color_rb);
                (api.delete_renderbuffers)(1, &depth_rb);
                return Err(format!("GPU framebuffer incomplete (0x{status:x})"));
            }
        }
        self.fbo = fbo;
        self.color_rb = color_rb;
        self.depth_rb = depth_rb;
        Ok(())
    }

    #[cfg(unix)]
    fn delete_target(&mut self) {
        if self.fbo == 0 && self.color_rb == 0 && self.depth_rb == 0 {
            return;
        }
        let api = &self
            .backend
            .as_ref()
            .expect("GL backend is present on Unix")
            .api;
        unsafe {
            if self.fbo != 0 {
                (api.delete_framebuffers)(1, &self.fbo);
            }
            if self.color_rb != 0 {
                (api.delete_renderbuffers)(1, &self.color_rb);
            }
            if self.depth_rb != 0 {
                (api.delete_renderbuffers)(1, &self.depth_rb);
            }
        }
        self.fbo = 0;
        self.color_rb = 0;
        self.depth_rb = 0;
    }

    #[cfg(unix)]
    fn render_texture_unix(
        &mut self,
        width: i32,
        height: i32,
        rgba: &[u8],
        out: &mut Framebuffer,
    ) -> Result<(), String> {
        use sys::*;
        if width <= 0 || height <= 0 {
            return Err("texture surface has no pixels".to_string());
        }
        if rgba.len() != (width * height * 4) as usize {
            return Err("texture surface byte length mismatch".to_string());
        }
        if (width, height) != (self.width, self.height) {
            self.resize(width, height)?;
        }
        if (out.width(), out.height()) != (width, height) {
            out.resize(width, height, Rgb::default());
        }
        let reallocate = self.texture_width != width || self.texture_height != height;
        self.texture_width = width;
        self.texture_height = height;
        let mut pixels = std::mem::take(&mut self.readback);
        pixels.resize((width * height * 4) as usize, 0);
        let api = self.api();
        let error;
        unsafe {
            (api.bind_texture)(GL_TEXTURE_2D, self.texture);
            if reallocate {
                (api.tex_image_2d)(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA as i32,
                    width,
                    height,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    rgba.as_ptr().cast(),
                );
            } else {
                (api.tex_sub_image_2d)(
                    GL_TEXTURE_2D,
                    0,
                    0,
                    0,
                    width,
                    height,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    rgba.as_ptr().cast(),
                );
            }
            (api.bind_framebuffer)(GL_FRAMEBUFFER, self.fbo);
            (api.viewport)(0, 0, self.width, self.height);
            (api.disable)(GL_DEPTH_TEST);
            (api.use_program)(self.texture_program);
            (api.uniform1i)(self.tex_sampler_loc, 0);
            (api.active_texture)(GL_TEXTURE0);
            (api.bind_texture)(GL_TEXTURE_2D, self.texture);
            if let Some(bind) = api.bind_vertex_array
                && let Some(vao) = self.texture_vao.or(self.vao)
            {
                bind(vao);
            }
            (api.bind_buffer)(GL_ARRAY_BUFFER, self.texture_vbo);
            for (location, offset) in [(self.tex_pos_loc, 0usize), (self.tex_uv_loc, 8usize)] {
                if location < 0 {
                    continue;
                }
                let location = location as u32;
                (api.enable_vertex_attrib_array)(location);
                (api.vertex_attrib_pointer)(location, 2, GL_FLOAT, 0, 16, offset as *const c_void);
            }
            (api.draw_arrays)(GL_TRIANGLES, 0, 6);
            (api.read_pixels)(
                0,
                0,
                width,
                height,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                pixels.as_mut_ptr().cast(),
            );
            for location in [self.tex_pos_loc, self.tex_uv_loc] {
                if location >= 0 {
                    (api.disable_vertex_attrib_array)(location as u32);
                }
            }
            (api.bind_buffer)(GL_ARRAY_BUFFER, 0);
            (api.bind_texture)(GL_TEXTURE_2D, 0);
            if let Some(bind) = api.bind_vertex_array {
                bind(0);
            }
            (api.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            error = (api.get_error)();
        }
        if error != 0 {
            self.readback = pixels;
            return Err(format!("GPU 2D render failed (GL error 0x{error:x})"));
        }
        copy_flipped_rgba(&pixels, width, height, out);
        self.readback = pixels;
        Ok(())
    }

    #[cfg(unix)]
    fn render_unix(
        &mut self,
        mesh: &Mesh,
        camera: &Camera,
        aspect: f32,
        background: Rgb,
        out: &mut Framebuffer,
    ) -> Result<(), String> {
        use sys::*;
        if (out.width(), out.height()) != (self.width, self.height) {
            out.resize(self.width, self.height, background);
        }
        let api = self.api();
        let mvp = camera.view_projection(aspect);
        if mesh.is_empty() {
            out.clear(background);
            return Ok(());
        }
        let mut vertex_bytes = Vec::with_capacity(mesh.vertices.len() * 40);
        for vertex in &mesh.vertices {
            vertex_bytes.extend_from_slice(&vertex.position);
            vertex_bytes.extend_from_slice(&vertex.normal);
            vertex_bytes.extend_from_slice(&vertex.color);
        }
        let index_bytes: Vec<u8> = mesh
            .indices
            .iter()
            .flat_map(|index| index.to_ne_bytes())
            .collect();
        let mut rgba = vec![0u8; (self.width * self.height * 4) as usize];

        unsafe {
            (api.bind_framebuffer)(GL_FRAMEBUFFER, self.fbo);
            (api.viewport)(0, 0, self.width, self.height);
            (api.enable)(GL_DEPTH_TEST);
            (api.depth_func)(GL_LESS);
            (api.clear_color)(
                f32::from(background.r) / 255.0,
                f32::from(background.g) / 255.0,
                f32::from(background.b) / 255.0,
                1.0,
            );
            (api.clear)(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            if let Some(vao) = self.vao
                && let Some(bind) = api.bind_vertex_array
            {
                bind(vao);
            }
            (api.use_program)(self.program);
            (api.uniform_matrix4fv)(self.mvp_loc, 1, 0, mvp.0.as_ptr());
            (api.bind_buffer)(GL_ARRAY_BUFFER, self.vbo);
            let vertex_byte_len = std::mem::size_of_val(vertex_bytes.as_slice()) as isize;
            (api.buffer_data)(
                GL_ARRAY_BUFFER,
                vertex_byte_len,
                vertex_bytes.as_ptr().cast(),
                GL_STATIC_DRAW,
            );
            (api.bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, self.ebo);
            (api.buffer_data)(
                GL_ELEMENT_ARRAY_BUFFER,
                index_bytes.len() as isize,
                index_bytes.as_ptr().cast(),
                GL_STATIC_DRAW,
            );
            for (location, size, offset) in [
                (self.pos_loc, 3, 0usize),
                (self.normal_loc, 3, 12usize),
                (self.color_loc, 4, 24usize),
            ] {
                if location < 0 {
                    continue;
                }
                let location = location as u32;
                (api.enable_vertex_attrib_array)(location);
                (api.vertex_attrib_pointer)(
                    location,
                    size,
                    GL_FLOAT,
                    0,
                    VERTEX_STRIDE_BYTES,
                    offset as *const c_void,
                );
            }
            (api.draw_elements)(
                GL_TRIANGLES,
                mesh.indices.len() as i32,
                GL_UNSIGNED_INT,
                std::ptr::null(),
            );
            (api.read_pixels)(
                0,
                0,
                self.width,
                self.height,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                rgba.as_mut_ptr().cast(),
            );
            for (location, _, _) in [
                (self.pos_loc, 3, 0usize),
                (self.normal_loc, 3, 12usize),
                (self.color_loc, 4, 24usize),
            ] {
                if location >= 0 {
                    (api.disable_vertex_attrib_array)(location as u32);
                }
            }
            (api.bind_buffer)(GL_ARRAY_BUFFER, 0);
            (api.bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, 0);
            if let Some(vao) = self.vao {
                if let Some(bind) = api.bind_vertex_array {
                    bind(0);
                }
                let _ = vao;
            }
            (api.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            let error = (api.get_error)();
            if error != 0 {
                return Err(format!("GPU render failed (GL error 0x{error:x})"));
            }
        }
        copy_flipped_rgba(&rgba, self.width, self.height, out);
        Ok(())
    }

    #[cfg(not(unix))]
    fn create_target(&mut self) -> Result<(), String> {
        Err("GPU backend unavailable".to_string())
    }

    #[cfg(not(unix))]
    fn delete_target(&mut self) {}
}

impl Drop for GpuRenderer {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            self.delete_target();
            let api = self.api();
            unsafe {
                if self.vbo != 0 {
                    (api.delete_buffers)(1, &self.vbo);
                }
                if self.ebo != 0 {
                    (api.delete_buffers)(1, &self.ebo);
                }
                if let Some(vao) = self.vao
                    && let Some(delete) = api.delete_vertex_arrays
                {
                    delete(1, &vao);
                }
                if self.program != 0 {
                    (api.delete_program)(self.program);
                }
                if self.texture_program != 0 {
                    (api.delete_program)(self.texture_program);
                }
                if self.texture_vbo != 0 {
                    (api.delete_buffers)(1, &self.texture_vbo);
                }
                if let Some(vao) = self.texture_vao
                    && let Some(delete) = api.delete_vertex_arrays
                {
                    delete(1, &vao);
                }
                if self.texture != 0 {
                    (api.delete_textures)(1, &self.texture);
                }
            }
        }
    }
}

#[cfg(unix)]
fn c_name(text: &str) -> std::ffi::CString {
    std::ffi::CString::new(text).expect("static GL name is valid")
}

#[cfg(unix)]
fn compile_program(api: &sys::GlApi) -> Result<u32, String> {
    let vertex = compile_shader(api, sys::GL_VERTEX_SHADER, VERTEX_SHADER)?;
    let fragment = match compile_shader(api, sys::GL_FRAGMENT_SHADER, FRAGMENT_SHADER) {
        Ok(shader) => shader,
        Err(error) => {
            unsafe { (api.delete_shader)(vertex) };
            return Err(error);
        }
    };
    let program = unsafe { (api.create_program)() };
    unsafe {
        (api.attach_shader)(program, vertex);
        (api.attach_shader)(program, fragment);
        (api.link_program)(program);
    }
    let mut linked = 0i32;
    unsafe { (api.get_programiv)(program, sys::GL_LINK_STATUS, &mut linked) };
    let mut log = [0u8; 1024];
    let mut written = 0i32;
    unsafe {
        (api.get_program_info_log)(
            program,
            log.len() as i32,
            &mut written,
            log.as_mut_ptr().cast(),
        );
        (api.delete_shader)(vertex);
        (api.delete_shader)(fragment);
    }
    if linked == 0 {
        unsafe { (api.delete_program)(program) };
        let text = c_log(&log, written);
        return Err(format!("GPU shader link failed: {text}"));
    }
    Ok(program)
}

#[cfg(unix)]
fn compile_texture_program(api: &sys::GlApi) -> Result<u32, String> {
    let vertex = compile_shader(api, sys::GL_VERTEX_SHADER, TEXTURE_VERTEX_SHADER)?;
    let fragment = match compile_shader(api, sys::GL_FRAGMENT_SHADER, TEXTURE_FRAGMENT_SHADER) {
        Ok(shader) => shader,
        Err(error) => {
            unsafe { (api.delete_shader)(vertex) };
            return Err(error);
        }
    };
    let program = unsafe { (api.create_program)() };
    unsafe {
        (api.attach_shader)(program, vertex);
        (api.attach_shader)(program, fragment);
        (api.link_program)(program);
    }
    let mut linked = 0i32;
    unsafe { (api.get_programiv)(program, sys::GL_LINK_STATUS, &mut linked) };
    let mut log = [0u8; 1024];
    let mut written = 0i32;
    unsafe {
        (api.get_program_info_log)(
            program,
            log.len() as i32,
            &mut written,
            log.as_mut_ptr().cast(),
        );
        (api.delete_shader)(vertex);
        (api.delete_shader)(fragment);
    }
    if linked == 0 {
        unsafe { (api.delete_program)(program) };
        let text = c_log(&log, written);
        return Err(format!("GPU texture shader link failed: {text}"));
    }
    Ok(program)
}

#[cfg(unix)]
fn compile_shader(api: &sys::GlApi, kind: u32, source: &str) -> Result<u32, String> {
    let shader = unsafe { (api.create_shader)(kind) };
    let source = std::ffi::CString::new(source).map_err(|_| "invalid shader source".to_string())?;
    let pointer = source.as_ptr();
    unsafe {
        (api.shader_source)(shader, 1, &pointer, std::ptr::null());
        (api.compile_shader)(shader);
    }
    let mut compiled = 0i32;
    unsafe { (api.get_shaderiv)(shader, sys::GL_COMPILE_STATUS, &mut compiled) };
    if compiled == 0 {
        let mut log = [0u8; 1024];
        let mut written = 0i32;
        unsafe {
            (api.get_shader_info_log)(
                shader,
                log.len() as i32,
                &mut written,
                log.as_mut_ptr().cast(),
            );
            (api.delete_shader)(shader);
        }
        return Err(format!(
            "GPU shader compile failed: {}",
            c_log(&log, written)
        ));
    }
    Ok(shader)
}

#[cfg(unix)]
fn c_log(buffer: &[u8], written: i32) -> String {
    let length = written.clamp(0, buffer.len() as i32) as usize;
    String::from_utf8_lossy(&buffer[..length])
        .trim()
        .to_string()
}

fn copy_flipped_rgba(rgba: &[u8], width: i32, height: i32, out: &mut Framebuffer) {
    for y in 0..height {
        let source_row = height - 1 - y;
        for x in 0..width {
            let index = ((source_row * width + x) * 4) as usize;
            let color = Rgb::new(rgba[index], rgba[index + 1], rgba[index + 2]);
            out.set(x, y, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipped_rgba_lands_upright_in_framebuffer() {
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, // bottom row (red, green)
            0, 0, 255, 255, 255, 255, 255, 255, // top row (blue, white)
        ];
        let mut fb = Framebuffer::new(2, 2, Rgb::default());
        copy_flipped_rgba(&rgba, 2, 2, &mut fb);
        assert_eq!(fb.get(0, 0), Some(Rgb::new(0, 0, 255)));
        assert_eq!(fb.get(1, 1), Some(Rgb::new(0, 255, 0)));
    }

    #[test]
    fn gpu_creation_reports_error_instead_of_panicking() {
        // Either a real headless GPU is available, or creation returns Err.
        let _ = GpuRenderer::new(32, 32);
    }
}
