//! TEKST: gør tekst til billeder og tegner dem i 3D som navneskilte, der svæver over beholderne.
//!
//! OpenGL kan ikke selv skrive tekst. Derfor bruger vi Windows (GDI) til at tegne teksten med en
//! rigtig skrifttype i et lille skjult billede, laver billedet om til en tekstur (hvid tekst med
//! mørk kant, så den kan læses mod både himmel og gulv), og tegner den på en firkant.
//!
//! * `Text::make_label`   - laver en `Label` (tekstur) ud fra en tekst
//! * `Text::draw_world`   - tegner et skilt, der svæver i 3D og altid vender mod kameraet

use std::ffi::c_void;
use std::ptr::null_mut;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};

// ---------------------------------------------------------------------- Windows (GDI) --
// (samme funktioner som `window/win32.rs` bruger; her fordi motoren ikke skal kende til vinduet)
#[allow(clashing_extern_declarations)]
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn DeleteDC(dc: isize) -> i32;
    fn CreateDIBSection(dc: isize, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: isize, offset: u32) -> isize;
    fn SelectObject(dc: isize, object: isize) -> isize;
    fn DeleteObject(object: isize) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        char_set: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: *const u16,
    ) -> isize;
    fn SetBkMode(dc: isize, mode: i32) -> i32;
    fn SetTextColor(dc: isize, color: u32) -> u32;
    fn TextOutW(dc: isize, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    fn GetTextExtentPoint32W(dc: isize, text: *const u16, len: i32, size: *mut [i32; 2]) -> i32;
    fn GdiFlush() -> i32;
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

/// Skrifttypen alt tekst skrives med (følger med Windows).
const FONT_NAME: &str = "Segoe UI";
/// Så mange pixels tekstens kant tykkes ud med, så den kan læses mod lyse og mørke baggrunde.
const OUTLINE: i32 = 2;

// ------------------------------------------------------------------------- shadere --
/// Skilt i 3D: en firkant der svæver ved `center` og altid vender mod kameraet. Firkantens
/// hjørner regnes ud af `gl_VertexID`, så der ikke skal bruges nogen vertex-data.
const WORLD_VS: &str = "#version 330 core
uniform mat4 view;
uniform mat4 proj;
uniform vec3 center;     // skiltets nederste midte i verden
uniform vec2 size;       // skiltets bredde og højde i meter
out vec2 uv;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));   // hjørne: (0,0) (1,0) (0,1) (1,1)
    uv = vec2(c.x, 1.0 - c.y);                                              // billedets øverste række er v = 0
    vec4 vp = view * vec4(center, 1.0);
    vp.xy += (c - vec2(0.5, 0.0)) * size;                                   // lægges ud i kameraets plan
    gl_Position = proj * vp;
}
";

const TEXT_FS: &str = "#version 330 core
in vec2 uv;
uniform sampler2D tex;
out vec4 color;
void main() {
    color = texture(tex, uv);
    if (color.a < 0.01) discard;
}
";

// ------------------------------------------------------------------------ teksten --
/// En tekst som billede på grafikkortet.
pub struct Label {
    tex: u32,
    /// Billedets størrelse i pixels.
    pub width: i32,
    pub height: i32,
}

/// Tegner tekst-skilte. Husker shaderne og en tom vertex-array (OpenGL kræver en).
pub struct Text {
    gl: Gl,
    world_prog: u32,
    vao: u32,
}

impl Text {
    pub fn new(gl: Gl) -> Result<Text, String> {
        let mut t = Text {
            gl,
            world_prog: compile_program(&gl, WORLD_VS, TEXT_FS)?,
            vao: 0,
        };
        unsafe { (gl.glGenVertexArrays)(1, &mut t.vao) };
        Ok(t)
    }

    /// Laver en tekst om til en tekstur: hvid tekst med mørk kant. `font_px` er skriftens højde
    /// i pixels (jo større, jo skarpere kan skiltet tegnes stort).
    pub fn make_label(&self, text: &str, font_px: i32) -> Label {
        let gl = &self.gl;
        let (w, h, rgba) = unsafe {
            // 1) tegn teksten med Windows i et skjult billede (hvid på sort)
            let dc = CreateCompatibleDC(0);
            let face: Vec<u16> = FONT_NAME.encode_utf16().chain(std::iter::once(0)).collect();
            let font = CreateFontW(-font_px, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr()); // 700 = fed, 4 = udglattet
            let old_font = SelectObject(dc, font);
            let wide: Vec<u16> = text.encode_utf16().collect();
            let mut extent = [0i32; 2];
            GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut extent);
            let pad = OUTLINE + 2; // plads til kanten
            let (w, h) = (extent[0] + 2 * pad, extent[1] + 2 * pad);
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    size: size_of::<BitmapInfoHeader>() as u32,
                    width: w,
                    height: -h, // øverste række først
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
                colors: [0],
            };
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, 0, 0);
            let old_bitmap = SelectObject(dc, bitmap);
            SetBkMode(dc, 1); // gennemsigtig baggrund
            SetTextColor(dc, 0x00FF_FFFF);
            TextOutW(dc, pad, pad, wide.as_ptr(), wide.len() as i32);
            GdiFlush();
            // hvor meget tekst der dækker hver pixel (blå kanal af hvid-på-sort)
            let cover: Vec<u8> = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).iter().map(|&p| (p & 0xFF) as u8).collect();
            SelectObject(dc, old_bitmap);
            SelectObject(dc, old_font);
            DeleteObject(bitmap);
            DeleteObject(font);
            DeleteDC(dc);

            // 2) lav en mørk kant: hver pixel får den største dækning i nærheden
            let (wu, hu) = (w as usize, h as usize);
            let mut rgba = vec![0u8; wu * hu * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let fill = cover[y * wu + x] as f32 / 255.0;
                    let mut near = 0u8;
                    for dy in -OUTLINE..=OUTLINE {
                        for dx in -OUTLINE..=OUTLINE {
                            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                            if nx >= 0 && ny >= 0 && (nx as usize) < wu && (ny as usize) < hu {
                                near = near.max(cover[ny as usize * wu + nx as usize]);
                            }
                        }
                    }
                    // kanten er mørk og lidt gennemsigtig; selve teksten er hvid
                    let alpha = fill.max(near as f32 / 255.0 * 0.85);
                    let white = if alpha > 0.0 { fill / alpha } else { 0.0 };
                    let o = (y * wu + x) * 4;
                    let v = (white * 255.0) as u8;
                    rgba[o..o + 4].copy_from_slice(&[v, v, v, (alpha * 255.0) as u8]);
                }
            }
            (w, h, rgba)
        };

        // 3) ud på grafikkortet som tekstur (med mipmaps, så små skilte ikke flimrer)
        let mut tex = 0;
        unsafe {
            (gl.glGenTextures)(1, &mut tex);
            (gl.glBindTexture)(TEXTURE_2D, tex);
            (gl.glTexImage2D)(TEXTURE_2D, 0, RGBA8 as i32, w, h, 0, RGBA, UNSIGNED_BYTE, rgba.as_ptr() as *const c_void);
            (gl.glGenerateMipmap)(TEXTURE_2D);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MIN_FILTER, LINEAR_MIPMAP_LINEAR as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MAG_FILTER, LINEAR as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_S, CLAMP_TO_EDGE as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_T, CLAMP_TO_EDGE as i32);
        }
        Label { tex, width: w, height: h }
    }

    /// Tegner et skilt der svæver i 3D: nederste midte ved `center`, `height` meter højt, vendt mod
    /// kameraet. Skal kaldes efter alt andet er tegnet (det blandes ind over billedet).
    pub fn draw_world(&self, label: &Label, view: &Mat4, proj: &Mat4, center: Vec3, height: f32) {
        let gl = &self.gl;
        let p = self.world_prog;
        let size = (height * label.width as f32 / label.height as f32, height);
        unsafe {
            self.begin(p, label);
            (gl.glUniformMatrix4fv)(self.uniform(p, b"view\0"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(self.uniform(p, b"proj\0"), 1, 0, proj.0.as_ptr());
            (gl.glUniform3f)(self.uniform(p, b"center\0"), center.x, center.y, center.z);
            (gl.glUniform2f)(self.uniform(p, b"size\0"), size.0, size.1);
            (gl.glDrawArrays)(TRIANGLE_STRIP, 0, 4);
            self.end();
        }
    }

    /// Gør klar til at tegne et skilt: program, tekstur og blanding.
    unsafe fn begin(&self, prog: u32, label: &Label) {
        let gl = &self.gl;
        unsafe {
            (gl.glUseProgram)(prog);
            (gl.glBindVertexArray)(self.vao);
            (gl.glActiveTexture)(TEXTURE0);
            (gl.glBindTexture)(TEXTURE_2D, label.tex);
            (gl.glUniform1i)(self.uniform(prog, b"tex\0"), 0);
            (gl.glEnable)(BLEND);
            (gl.glBlendFunc)(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        }
    }

    /// Rydder op efter et skilt: ingen blanding.
    unsafe fn end(&self) {
        unsafe { (self.gl.glDisable)(BLEND) };
    }

    fn uniform(&self, prog: u32, name: &[u8]) -> i32 {
        unsafe { (self.gl.glGetUniformLocation)(prog, name.as_ptr()) }
    }

    /// Frigiver et skilts tekstur.
    pub fn delete_label(&self, label: &Label) {
        unsafe { (self.gl.glDeleteTextures)(1, &label.tex) };
    }

    /// Frigiver shadere mv. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.world_prog);
            (self.gl.glDeleteVertexArrays)(1, &self.vao);
        }
    }
}
