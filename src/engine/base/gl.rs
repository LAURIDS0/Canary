//! OPENGL uden crates: opretter en OpenGL 3.3-kontekst i vinduet og henter funktionerne.
//!
//! Windows' `opengl32.dll` kender kun OpenGL 1.1 direkte. Resten (shadere, buffere ...)
//! skal hentes ved navn med `wglGetProcAddress`, og det kan først ske, når der findes en
//! kontekst. Derfor laves først en gammel kontekst, som bruges til at oprette den rigtige
//! 3.3 "core"-kontekst, hvorefter den gamle smides væk.

use std::ffi::c_void;

// ---------------------------------------------------------------- Windows-API --
#[link(name = "opengl32")]
unsafe extern "system" {
    fn wglCreateContext(dc: isize) -> isize;
    fn wglMakeCurrent(dc: isize, rc: isize) -> i32;
    fn wglDeleteContext(rc: isize) -> i32;
    fn wglGetProcAddress(name: *const u8) -> *const c_void;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn ChoosePixelFormat(dc: isize, pfd: *const PixelFormatDescriptor) -> i32;
    fn SetPixelFormat(dc: isize, format: i32, pfd: *const PixelFormatDescriptor) -> i32;
    fn SwapBuffers(dc: isize) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExA(ex: u32, class: *const u8, title: *const u8, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *const c_void) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const u8) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
}

/// Beskriver hvordan vinduets pixels skal være (farver, dybde, dobbeltbuffer).
#[repr(C)]
struct PixelFormatDescriptor {
    size: u16,
    version: u16,
    flags: u32,
    pixel_type: u8,
    color_bits: u8,
    color_shifts: [u8; 6],
    alpha_bits: u8,
    alpha_shift: u8,
    accum_bits: u8,
    accum_rgba_bits: [u8; 4],
    depth_bits: u8,
    stencil_bits: u8,
    aux_buffers: u8,
    layer_type: u8,
    reserved: u8,
    layer_mask: u32,
    visible_mask: u32,
    damage_mask: u32,
}

// ------------------------------------------------------------------- konstanter --
pub const COLOR_BUFFER_BIT: u32 = 0x4000;
pub const DEPTH_BUFFER_BIT: u32 = 0x0100;
pub const DEPTH_TEST: u32 = 0x0B71;
pub const PROGRAM_POINT_SIZE: u32 = 0x8642;
pub const MULTISAMPLE: u32 = 0x809D;
pub const SAMPLE_ALPHA_TO_COVERAGE: u32 = 0x809E;
pub const BLEND: u32 = 0x0BE2;
pub const SCISSOR_TEST: u32 = 0x0C11;
pub const POINTS: u32 = 0x0000;
pub const LINES: u32 = 0x0001;
pub const TRIANGLES: u32 = 0x0004;
pub const TRIANGLE_STRIP: u32 = 0x0005;
// blanding og dybdetest
pub const ONE: u32 = 1;
pub const SRC_ALPHA: u32 = 0x0302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
pub const LESS: u32 = 0x0201;
pub const ALWAYS: u32 = 0x0207;
// teksturer
pub const TEXTURE_2D: u32 = 0x0DE1;
pub const TEXTURE0: u32 = 0x84C0;
pub const TEXTURE_MAG_FILTER: u32 = 0x2800;
pub const TEXTURE_MIN_FILTER: u32 = 0x2801;
pub const TEXTURE_WRAP_S: u32 = 0x2802;
pub const TEXTURE_WRAP_T: u32 = 0x2803;
pub const NEAREST: u32 = 0x2600;
pub const LINEAR: u32 = 0x2601;
pub const LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
pub const CLAMP_TO_EDGE: u32 = 0x812F;
// pixelformater: (internt format på grafikkortet, format vi sender, type)
pub const R32F: u32 = 0x822E;
pub const RG16F: u32 = 0x822F;
pub const RGBA8: u32 = 0x8058;
pub const DEPTH_COMPONENT24: u32 = 0x81A6;
pub const RED: u32 = 0x1903;
pub const RG: u32 = 0x8227;
pub const RGBA: u32 = 0x1908;
pub const DEPTH_COMPONENT: u32 = 0x1902;
pub const BYTE: u32 = 0x1400;
pub const UNSIGNED_BYTE: u32 = 0x1401;
pub const UNSIGNED_INT: u32 = 0x1405;
// framebuffere (offscreen-tegning)
pub const FRAMEBUFFER: u32 = 0x8D40;
pub const COLOR_ATTACHMENT0: u32 = 0x8CE0;
pub const DEPTH_ATTACHMENT: u32 = 0x8D00;
pub const FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
pub const ARRAY_BUFFER: u32 = 0x8892;
pub const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub const STATIC_DRAW: u32 = 0x88E4;
pub const DYNAMIC_DRAW: u32 = 0x88E8;
pub const FLOAT: u32 = 0x1406;
pub const VERTEX_SHADER: u32 = 0x8B31;
pub const FRAGMENT_SHADER: u32 = 0x8B30;
pub const COMPILE_STATUS: u32 = 0x8B81;
pub const LINK_STATUS: u32 = 0x8B82;
pub const INFO_LOG_LENGTH: u32 = 0x8B84;
// OpenGL 4.3: compute shadere og "shader storage buffers" (SSBO'er)
pub const COMPUTE_SHADER: u32 = 0x91B9;
pub const SHADER_STORAGE_BUFFER: u32 = 0x90D2;
pub const SHADER_STORAGE_BARRIER_BIT: u32 = 0x2000;
pub const VERTEX_ATTRIB_ARRAY_BARRIER_BIT: u32 = 0x0001;
pub const BUFFER_UPDATE_BARRIER_BIT: u32 = 0x0200;

// ---------------------------------------------------------------- funktionerne --
/// Laver en struct (`$sname`) med nogle af OpenGL-funktionerne, og en `load` der henter dem.
/// Hver linje er `navn(argumenttyper) -> returtype;` som i OpenGL's dokumentation.
macro_rules! gl_functions {
    ($sname:ident { $($name:ident($($arg:ty),*) $(-> $ret:ty)? ;)* }) => {
        /// OpenGL-funktioner. Kan kopieres frit, og må kun kaldes, mens konteksten er aktiv.
        #[allow(non_snake_case)]
        #[derive(Clone, Copy)]
        pub struct $sname {
            $(pub $name: unsafe extern "system" fn($($arg),*) $(-> $ret)?,)*
        }

        impl $sname {
            /// Henter alle funktionerne. Kræver en aktiv kontekst.
            unsafe fn load() -> Result<$sname, String> {
                Ok($sname { $($name: unsafe {
                    let p = get_proc(concat!(stringify!($name), "\0").as_bytes());
                    if p.is_null() {
                        return Err(format!("OpenGL-funktionen {} findes ikke", stringify!($name)));
                    }
                    std::mem::transmute::<*const c_void, unsafe extern "system" fn($($arg),*) $(-> $ret)?>(p)
                },)* })
            }
        }
    };
}

gl_functions! { Gl {
    glClearColor(f32, f32, f32, f32);
    glClear(u32);
    glFinish();
    glViewport(i32, i32, i32, i32);
    glEnable(u32);
    glDisable(u32);
    glDepthFunc(u32);
    glBlendFunc(u32, u32);
    glScissor(i32, i32, i32, i32);
    glGenTextures(i32, *mut u32);
    glBindTexture(u32, u32);
    glTexImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glTexParameteri(u32, u32, i32);
    glDeleteTextures(i32, *const u32);
    glActiveTexture(u32);
    glGenerateMipmap(u32);
    glGenFramebuffers(i32, *mut u32);
    glBindFramebuffer(u32, u32);
    glFramebufferTexture2D(u32, u32, u32, u32, i32);
    glCheckFramebufferStatus(u32) -> u32;
    glDeleteFramebuffers(i32, *const u32);
    glUniform1i(i32, i32);
    glUniform2f(i32, f32, f32);
    glUniform2i(i32, i32, i32);
    glDrawArrays(u32, i32, i32);
    glDrawArraysInstanced(u32, i32, i32, i32);
    glCreateShader(u32) -> u32;
    glShaderSource(u32, i32, *const *const u8, *const i32);
    glCompileShader(u32);
    glGetShaderiv(u32, u32, *mut i32);
    glGetShaderInfoLog(u32, i32, *mut i32, *mut u8);
    glCreateProgram() -> u32;
    glAttachShader(u32, u32);
    glLinkProgram(u32);
    glGetProgramiv(u32, u32, *mut i32);
    glGetProgramInfoLog(u32, i32, *mut i32, *mut u8);
    glDeleteShader(u32);
    glDeleteProgram(u32);
    glUseProgram(u32);
    glGetUniformLocation(u32, *const u8) -> i32;
    glUniformMatrix4fv(i32, i32, u8, *const f32);
    glUniform1f(i32, f32);
    glUniform3f(i32, f32, f32, f32);
    glUniform4f(i32, f32, f32, f32, f32);
    glGenVertexArrays(i32, *mut u32);
    glBindVertexArray(u32);
    glDeleteVertexArrays(i32, *const u32);
    glGenBuffers(i32, *mut u32);
    glBindBuffer(u32, u32);
    glBufferData(u32, isize, *const c_void, u32);
    glBufferSubData(u32, isize, isize, *const c_void);
    glGetBufferSubData(u32, isize, isize, *mut c_void);
    glDeleteBuffers(i32, *const u32);
    glVertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
    glEnableVertexAttribArray(u32);
    glVertexAttribDivisor(u32, u32);
    glDrawElementsInstanced(u32, i32, u32, *const c_void, i32);
}}

// Funktionerne til compute shadere (OpenGL 4.3). Findes kun, hvis grafikkortet kan 4.3.
gl_functions! { Gl43 {
    glDispatchCompute(u32, u32, u32);
    glMemoryBarrier(u32);
    glBindBufferBase(u32, u32, u32);
}}

/// Finder en OpenGL-funktion ved navn (med nul i enden). Nyere funktioner hentes fra
/// driveren; de gamle (1.1) fra `opengl32.dll` selv.
unsafe fn get_proc(name: &[u8]) -> *const c_void {
    unsafe {
        let p = wglGetProcAddress(name.as_ptr());
        // 0, 1, 2, 3 og -1 betyder "findes ikke" (en sær tradition i wgl)
        if !matches!(p as isize, 0 | 1 | 2 | 3 | -1) {
            return p;
        }
        GetProcAddress(GetModuleHandleA(b"opengl32.dll\0".as_ptr()), name.as_ptr())
    }
}

// ----------------------------------------------------------------- konteksten --
/// Finder et pixelformat med 4 x kantudjævning (MSAA). Det kan kun slås op med en kontekst, og et vindue kan kun få sit
/// pixelformat én gang, så det sker i et skjult hjælpevindue. Giver `None`, hvis driveren ikke kan det (så bruges
/// et almindeligt format).
fn msaa_format(pfd: &PixelFormatDescriptor) -> Option<i32> {
    unsafe {
        let hwnd = CreateWindowExA(0, b"STATIC ".as_ptr(), b" ".as_ptr(), 0, 0, 0, 1, 1, 0, 0, 0, std::ptr::null());
        if hwnd == 0 {
            return None;
        }
        let dc = GetDC(hwnd);
        let mut found = None;
        let basic = ChoosePixelFormat(dc, pfd);
        if basic != 0 && SetPixelFormat(dc, basic, pfd) != 0 {
            let rc = wglCreateContext(dc);
            if rc != 0 && wglMakeCurrent(dc, rc) != 0 {
                let f = wglGetProcAddress(b"wglChoosePixelFormatARB ".as_ptr());
                if !matches!(f as isize, 0 | 1 | 2 | 3 | -1) {
                    let choose: unsafe extern "system" fn(isize, *const i32, *const f32, u32, *mut i32, *mut u32) -> i32 = std::mem::transmute(f);
                    for samples in [8, 4] {
                        let attribs = [
                            0x2001, 1, // WGL_DRAW_TO_WINDOW_ARB
                            0x2010, 1, // WGL_SUPPORT_OPENGL_ARB
                            0x2011, 1, // WGL_DOUBLE_BUFFER_ARB
                            0x2013, 0x202B, // WGL_PIXEL_TYPE_ARB = RGBA
                            0x2014, 32, // WGL_COLOR_BITS_ARB
                            0x2022, 24, // WGL_DEPTH_BITS_ARB
                            0x2023, 8, // WGL_STENCIL_BITS_ARB
                            0x2041, 1, // WGL_SAMPLE_BUFFERS_ARB
                            0x2042, samples, // WGL_SAMPLES_ARB
                            0,
                        ];
                        let (mut format, mut count) = (0i32, 0u32);
                        if choose(dc, attribs.as_ptr(), std::ptr::null(), 1, &mut format, &mut count) != 0 && count > 0 && format > 0 {
                            found = Some(format);
                            break;
                        }
                    }
                }
                wglMakeCurrent(0, 0);
                wglDeleteContext(rc);
            }
        }
        ReleaseDC(hwnd, dc);
        DestroyWindow(hwnd);
        found
    }
}

/// En aktiv OpenGL 3.3-kontekst knyttet til vinduets tegnekontekst (DC).
pub struct GlContext {
    dc: isize,
    rc: isize,
    pub gl: Gl,
    /// Compute-funktionerne, hvis konteksten er OpenGL 4.3 eller nyere.
    pub gl43: Option<Gl43>,
}

impl GlContext {
    /// Opretter konteksten i det vindue, som `dc` hører til. Kan kun gøres én gang pr. vindue.
    pub fn create(dc: isize) -> Result<GlContext, String> {
        GlContext::create_with(dc, false)
    }

    /// Som `create`, men `msaa` beder om et vindue med 4 x kantudjævning (hvis driveren kan det).
    pub fn create_with(dc: isize, msaa: bool) -> Result<GlContext, String> {
        unsafe {
            // 1) vælg et pixelformat: 32 bit farve, 24 bit dybde, dobbeltbuffer
            let pfd = PixelFormatDescriptor {
                size: size_of::<PixelFormatDescriptor>() as u16,
                version: 1,
                flags: 0x04 | 0x20 | 0x01, // tegn i vindue + OpenGL + dobbeltbuffer
                pixel_type: 0,             // RGBA
                color_bits: 32,
                color_shifts: [0; 6],
                alpha_bits: 0,
                alpha_shift: 0,
                accum_bits: 0,
                accum_rgba_bits: [0; 4],
                depth_bits: 24,
                stencil_bits: 8,
                aux_buffers: 0,
                layer_type: 0,
                reserved: 0,
                layer_mask: 0,
                visible_mask: 0,
                damage_mask: 0,
            };
            let format = match if msaa { msaa_format(&pfd) } else { None } {
                Some(f) => f,
                None => ChoosePixelFormat(dc, &pfd),
            };
            if format == 0 || SetPixelFormat(dc, format, &pfd) == 0 {
                return Err("Kunne ikke vælge et OpenGL-pixelformat til vinduet.".into());
            }

            // 2) en gammel kontekst, kun så vi kan hente funktionen der laver den rigtige
            let old = wglCreateContext(dc);
            if old == 0 || wglMakeCurrent(dc, old) == 0 {
                return Err("Kunne ikke oprette en OpenGL-kontekst (mangler grafikdriver?).".into());
            }
            let create_attribs = wglGetProcAddress(b"wglCreateContextAttribsARB\0".as_ptr());
            if matches!(create_attribs as isize, 0 | 1 | 2 | 3 | -1) {
                wglMakeCurrent(0, 0);
                wglDeleteContext(old);
                return Err("Grafikdriveren understøtter ikke OpenGL 3.3.".into());
            }
            let create_attribs: unsafe extern "system" fn(isize, isize, *const i32) -> isize = std::mem::transmute(create_attribs);

            // 3) den rigtige kontekst: helst OpenGL 4.3 "core" (har compute shadere, så
            //    simulationen kan køre på grafikkortet), ellers 3.3 (så kører den på CPU'en)
            let create = |major: i32, minor: i32| {
                let attribs = [
                    0x2091, major, // WGL_CONTEXT_MAJOR_VERSION_ARB
                    0x2092, minor, // WGL_CONTEXT_MINOR_VERSION_ARB
                    0x9126, 1,     // WGL_CONTEXT_PROFILE_MASK_ARB = CORE
                    0,
                ];
                create_attribs(dc, 0, attribs.as_ptr())
            };
            let mut rc = create(4, 3);
            let is_43 = rc != 0;
            if !is_43 {
                rc = create(3, 3);
            }
            wglMakeCurrent(0, 0);
            wglDeleteContext(old); // den gamle behøves ikke mere
            if rc == 0 || wglMakeCurrent(dc, rc) == 0 {
                return Err("Kunne ikke oprette en OpenGL 3.3-kontekst. Opdater grafikdriveren.".into());
            }

            // 4) hent alle funktionerne
            match Gl::load() {
                Ok(gl) => {
                    // compute-funktionerne kun hvis vi fik en 4.3-kontekst
                    let gl43 = if is_43 { Gl43::load().ok() } else { None };
                    Ok(GlContext { dc, rc, gl, gl43 })
                }
                Err(e) => {
                    wglMakeCurrent(0, 0);
                    wglDeleteContext(rc);
                    Err(e)
                }
            }
        }
    }

    /// Viser det der er tegnet (bytter for- og bagbuffer).
    pub fn swap(&self) {
        unsafe { SwapBuffers(self.dc) };
    }
}

impl Drop for GlContext {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(0, 0);
            wglDeleteContext(self.rc);
        }
    }
}

/// Oversætter og linker et shader-program af to kilder (vertex + fragment). Fejlbeskeden
/// fra driveren returneres, hvis noget er galt i shaderen.
pub fn compile_program(gl: &Gl, vertex: &str, fragment: &str) -> Result<u32, String> {
    unsafe {
        // én shader ad gangen: kilde -> oversæt -> tjek
        let compile = |kind: u32, src: &str| -> Result<u32, String> {
            let shader = (gl.glCreateShader)(kind);
            let (ptr, len) = (src.as_ptr(), src.len() as i32);
            (gl.glShaderSource)(shader, 1, &ptr, &len);
            (gl.glCompileShader)(shader);
            let mut ok = 0;
            (gl.glGetShaderiv)(shader, COMPILE_STATUS, &mut ok);
            if ok == 0 {
                let mut n = 0;
                (gl.glGetShaderiv)(shader, INFO_LOG_LENGTH, &mut n);
                let mut log = vec![0u8; n.max(1) as usize];
                (gl.glGetShaderInfoLog)(shader, n, std::ptr::null_mut(), log.as_mut_ptr());
                return Err(format!("Shader-fejl: {}", String::from_utf8_lossy(&log).trim_end_matches('\0')));
            }
            Ok(shader)
        };
        let vs = compile(VERTEX_SHADER, vertex)?;
        let fs = compile(FRAGMENT_SHADER, fragment)?;

        // sæt de to shadere sammen til ét program
        let program = (gl.glCreateProgram)();
        (gl.glAttachShader)(program, vs);
        (gl.glAttachShader)(program, fs);
        (gl.glLinkProgram)(program);
        (gl.glDeleteShader)(vs);
        (gl.glDeleteShader)(fs);
        let mut ok = 0;
        (gl.glGetProgramiv)(program, LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut n = 0;
            (gl.glGetProgramiv)(program, INFO_LOG_LENGTH, &mut n);
            let mut log = vec![0u8; n.max(1) as usize];
            (gl.glGetProgramInfoLog)(program, n, std::ptr::null_mut(), log.as_mut_ptr());
            return Err(format!("Link-fejl: {}", String::from_utf8_lossy(&log).trim_end_matches('\0')));
        }
        Ok(program)
    }
}

/// Oversætter og linker et compute-shader-program (kører på grafikkortet, ikke til tegning).
pub fn compile_compute(gl: &Gl, source: &str) -> Result<u32, String> {
    unsafe {
        let shader = (gl.glCreateShader)(COMPUTE_SHADER);
        let (ptr, len) = (source.as_ptr(), source.len() as i32);
        (gl.glShaderSource)(shader, 1, &ptr, &len);
        (gl.glCompileShader)(shader);
        let mut ok = 0;
        (gl.glGetShaderiv)(shader, COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut n = 0;
            (gl.glGetShaderiv)(shader, INFO_LOG_LENGTH, &mut n);
            let mut log = vec![0u8; n.max(1) as usize];
            (gl.glGetShaderInfoLog)(shader, n, std::ptr::null_mut(), log.as_mut_ptr());
            return Err(format!("Compute-shader-fejl: {}", String::from_utf8_lossy(&log).trim_end_matches('\0')));
        }
        let program = (gl.glCreateProgram)();
        (gl.glAttachShader)(program, shader);
        (gl.glLinkProgram)(program);
        (gl.glDeleteShader)(shader);
        let mut ok = 0;
        (gl.glGetProgramiv)(program, LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut n = 0;
            (gl.glGetProgramiv)(program, INFO_LOG_LENGTH, &mut n);
            let mut log = vec![0u8; n.max(1) as usize];
            (gl.glGetProgramInfoLog)(program, n, std::ptr::null_mut(), log.as_mut_ptr());
            return Err(format!("Compute-shaderen kunne ikke linkes: {}", String::from_utf8_lossy(&log).trim_end_matches('\0')));
        }
        Ok(program)
    }
}
