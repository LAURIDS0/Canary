//! TEGNEFLADE: en bitmap i hukommelsen, som billederne tegnes ind i og så vises i vinduet.
//!
//! Hvert billede fra `intro` er et gitter af celler (tegn + forgrunds- og baggrundsfarve).
//! `Canvas::draw` omsætter cellerne til pixels, og `Canvas::present` viser dem i vinduet.
//!
//! # Alle vinduesstørrelser
//! Gitterets størrelse (kolonner x rækker) vælges ud fra vinduets størrelse, men holdes
//! mellem `MIN_COLS x MIN_ROWS` og `MAX_COLS x MAX_ROWS`. Cellernes pixelmål er så vinduets
//! størrelse delt med gitterets, så gitteret ALTID fylder hele vinduet:
//!   * lille vindue  -> små celler (animationen bliver bare mindre)
//!   * stort vindue  -> store celler
//!   * højt/bredt    -> celler der er strakt, så gitteret ikke bliver for stort at tegne
//!
//! Filen har to dele: `Canvas` (bagbuffer og tegning) og `GlyphCache` (tegn som masker).

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;

use super::win32::*;
use crate::intro::{Cell, FULL, HALF, MAX_COLS, MAX_ROWS, MIN_COLS, MIN_ROWS, TARGET_COLS};

/// Ønsket cellebredde i pixels ligger mellem disse (når vinduet er "normalt" stort).
const MIN_CELL_W: i32 = 6;
const MAX_CELL_W: i32 = 24;

/// Farve `[r, g, b]` (0..255) -> pixel `0x00RRGGBB`.
fn pack(c: [i32; 3]) -> u32 {
    let ch = |v: i32| v.clamp(0, 255) as u32;
    (ch(c[0]) << 16) | (ch(c[1]) << 8) | ch(c[2])
}

// =================================================================== CANVAS ==
pub struct Canvas {
    hwnd: Handle,
    /// Tegnekontekst med bagbufferen valgt ind.
    dc: Handle,
    bitmap: Handle,
    old_bitmap: Handle,
    /// Bagbufferens pixels (0x00RRGGBB), øverste række først. Null før første `resize`.
    pixels: *mut u32,
    /// Bagbufferens størrelse i pixels (= vinduets klientområde).
    width: i32,
    height: i32,
    /// Gitterets størrelse i celler.
    cols: i32,
    rows: i32,
    /// Tegnmasker til den nuværende cellestørrelse.
    glyphs: Option<GlyphCache>,
}

impl Canvas {
    pub fn new(hwnd: Handle) -> Canvas {
        // en skjult tegnekontekst i hukommelsen, som bagbufferen sættes ind i
        let dc = unsafe { CreateCompatibleDC(0) };
        Canvas { hwnd, dc, bitmap: 0, old_bitmap: 0, pixels: null_mut(), width: 0, height: 0, cols: 0, rows: 0, glyphs: None }
    }

    /// Passer bagbufferen til vinduets nuværende størrelse. Kaldes før hvert billede; gør
    /// kun noget, når størrelsen er ændret. Returnerer gitterets størrelse (kolonner, rækker),
    /// eller `None` hvis vinduet er minimeret.
    pub fn sync(&mut self) -> Option<(i32, i32)> {
        let mut r = Rect::default();
        unsafe { GetClientRect(self.hwnd, &mut r) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return None; // minimeret: intet at tegne i
        }
        if (w, h) != (self.width, self.height) || self.pixels.is_null() {
            self.resize(w, h);
        }
        (!self.pixels.is_null()).then_some((self.cols, self.rows))
    }

    /// Laver en ny bagbuffer, vælger gitterets størrelse og laver nye tegnmasker.
    fn resize(&mut self, w: i32, h: i32) {
        unsafe {
            // 1) gammel bagbuffer væk
            if self.bitmap != 0 {
                SelectObject(self.dc, self.old_bitmap);
                DeleteObject(self.bitmap);
                self.bitmap = 0;
                self.pixels = null_mut();
            }
            // 2) ny bagbuffer: 32 bit pr. pixel, øverste række først (negativ højde)
            let info = bitmap_info(w, h);
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                return; // `pixels` er null: der tegnes ikke, før næste forsøg
            }
            self.old_bitmap = SelectObject(self.dc, bitmap);
            self.bitmap = bitmap;
            self.pixels = bits as *mut u32;
            self.width = w;
            self.height = h;
        }

        // 3) gitterets størrelse. Vi starter fra en "pæn" celle (1:2 som et terminaltegn) ud
        //    fra vinduets bredde, og holder så gitteret inden for grænserne.
        let cw = (w / TARGET_COLS).clamp(MIN_CELL_W, MAX_CELL_W);
        self.cols = (w / cw).clamp(MIN_COLS, MAX_COLS);
        self.rows = (h / (2 * cw)).clamp(MIN_ROWS, MAX_ROWS);

        // 4) nye tegnmasker, hvis cellestørrelsen er ændret (ellers genbruges de gamle)
        let cell = ((w / self.cols).max(1), (h / self.rows).max(1));
        if self.glyphs.as_ref().map(|g| g.cell) != Some(cell) {
            self.glyphs = GlyphCache::new(cell.0, cell.1);
        }
    }

    /// Tegner et billede (gitter af celler) ind i bagbufferen.
    pub fn draw(&mut self, frame: &[Vec<Cell>]) {
        let Some(glyphs) = self.glyphs.as_mut() else { return };
        if self.pixels.is_null() || frame.is_empty() {
            return;
        }
        let w = self.width as usize;
        let (rows, cols) = (frame.len(), frame[0].len());
        // cellernes kanter i pixels: cellens x-start er `kolonne * bredde / kolonner`, så
        // cellerne er 1 pixel bredere eller smallere hist og her, og fylder præcis hele vinduet
        let xs: Vec<usize> = (0..=cols).map(|c| c * w / cols).collect();
        let ys: Vec<usize> = (0..=rows).map(|r| r * self.height as usize / rows).collect();
        unsafe {
            GdiFlush(); // vent til Windows er færdig med at røre bitmappen
            let buf = std::slice::from_raw_parts_mut(self.pixels, w * self.height as usize);
            for (cy, row) in frame.iter().enumerate() {
                let (y0, y1) = (ys[cy], ys[cy + 1]);
                let ymid = y0 + (y1 - y0) / 2; // her skifter cellen fra øverste til nederste pixel
                for (cx, &(c, fg, bg)) in row.iter().enumerate() {
                    let (x0, x1) = (xs[cx], xs[cx + 1]);
                    // farven på cellens øverste og nederste halvdel
                    let (top, bot) = match c {
                        HALF => (pack(fg), pack(bg)), // ▀: forgrund over, baggrund under
                        FULL => (pack(fg), pack(fg)), // █: hele cellen i forgrundsfarve
                        _ => (pack(bg), pack(bg)),    // andre tegn: baggrunden, tegnet kommer bagefter
                    };
                    for y in y0..y1 {
                        buf[y * w + x0..y * w + x1].fill(if y < ymid { top } else { bot });
                    }
                    // almindelige tegn: bland tegnets maske ind med forgrundsfarven
                    if c != HALF && c != FULL && c != ' ' {
                        blend_glyph(buf, w, (x0, y0, x1, y1), glyphs, c, fg, bg);
                    }
                }
            }
        }
    }

    /// Viser bagbufferen i vinduet.
    pub fn present(&self) {
        if self.pixels.is_null() {
            return;
        }
        unsafe {
            // kopiér hele bagbufferen over i vinduet i ét hug (ingen flimren)
            let wdc = GetDC(self.hwnd);
            BitBlt(wdc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
            ReleaseDC(self.hwnd, wdc);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if self.bitmap != 0 {
                SelectObject(self.dc, self.old_bitmap);
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
        }
    }
}

/// Beskrivelse af en 32-bit bitmap på `w` x `h` pixels, øverste række først.
fn bitmap_info(w: i32, h: i32) -> BitmapInfo {
    BitmapInfo {
        header: BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -h, // negativ = øverste række først
            planes: 1,
            bit_count: 32,
            compression: BI_RGB,
            size_image: 0,
            x_pels_per_meter: 0,
            y_pels_per_meter: 0,
            clr_used: 0,
            clr_important: 0,
        },
        colors: [0],
    }
}

/// Blander tegnet `c` (via dets maske) med `fg` ind over baggrunden `bg` i cellen `rect`
/// (x0, y0, x1, y1). Er cellen mindre end masken, klippes masken.
fn blend_glyph(buf: &mut [u32], w: usize, rect: (usize, usize, usize, usize), glyphs: &mut GlyphCache, c: char, fg: [i32; 3], bg: [i32; 3]) {
    let (x0, y0, x1, y1) = rect;
    let (mw, mh) = (glyphs.cell.0 as usize, glyphs.cell.1 as usize);
    let mask = glyphs.mask(c);
    for r in 0..mh.min(y1 - y0) {
        for col in 0..mw.min(x1 - x0) {
            let a = mask[r * mw + col] as i32; // 0 = intet, 255 = fuld forgrundsfarve
            if a == 0 {
                continue;
            }
            // per kanal: bg * (1 - a) + fg * a
            let m = |k: usize| (bg[k] * (255 - a) + fg[k] * a) / 255;
            buf[(y0 + r) * w + x0 + col] = pack([m(0), m(1), m(2)]);
        }
    }
}

// ============================================================== GLYPHCACHE ==
// Kornstråene, CANARY-teksten og noderne er rigtige tegn (`|`, `¥`, `╗`, `♪` ...). Windows
// kan tegne dem med en font, men at kalde Windows for hvert af tusindvis af tegn 30 gange
// i sekundet er for langsomt. I stedet tegner vi hvert tegn ÉN gang i en lille skjult
// bitmap, gemmer hvor "tæt" hver pixel er (0..255), og blander masken ind i billedet selv.

/// Fonten tegnene tegnes med (findes på alle Windows 10/11).
const FONT_NAME: &str = "Consolas";

/// Husker masken for hvert tegn, der er tegnet indtil nu. Der laves en ny cache, når
/// cellestørrelsen ændres.
pub struct GlyphCache {
    /// Skjult tegnekontekst med en lille bitmap (én celle stor).
    dc: Handle,
    bitmap: Handle,
    old_bitmap: Handle,
    font: Handle,
    old_font: Handle,
    /// Bitmappens pixels (0x00RRGGBB), én celle stor.
    pixels: *mut u32,
    /// Cellestørrelsen (bredde, højde) i pixels som masker er lavet til.
    cell: (i32, i32),
    masks: HashMap<char, Vec<u8>>,
}

impl GlyphCache {
    /// Laver en cache til celler på `cw` x `ch` pixels. `None` hvis Windows ikke vil give os
    /// en bitmap.
    fn new(cw: i32, ch: i32) -> Option<GlyphCache> {
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return None;
            }
            // en bitmap på præcis én celle
            let info = bitmap_info(cw, ch);
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old_bitmap = SelectObject(dc, bitmap);

            // fonten: højden vælges så tegnet fylder cellens højde, og bredden så det fylder
            // cellens bredde. (Windows strækker fonten, så den passer, også i skæve celler.)
            let name = wide(FONT_NAME);
            let font = CreateFontW(
                -(ch * 85 / 100).max(1), cw, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                ANTIALIASED_QUALITY, FIXED_PITCH_MODERN, name.as_ptr(),
            );
            let old_font = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, 0x00FF_FFFF); // hvid tekst på sort: lysstyrken er masken

            Some(GlyphCache { dc, bitmap, old_bitmap, font, old_font, pixels: bits as *mut u32, cell: (cw, ch), masks: HashMap::new() })
        }
    }

    /// Masken for tegnet `c`: `bredde * højde` værdier (række for række), 0 = ingenting,
    /// 255 = fuld farve. Tegnes første gang tegnet bruges, derefter genbruges den.
    fn mask(&mut self, c: char) -> &[u8] {
        if !self.masks.contains_key(&c) {
            let mask = self.render(c);
            self.masks.insert(c, mask);
        }
        &self.masks[&c]
    }

    /// Tegner tegnet i den skjulte bitmap og læser lysstyrken ud pixel for pixel.
    fn render(&self, c: char) -> Vec<u8> {
        let n = (self.cell.0 * self.cell.1) as usize;
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, n).fill(0); // sort baggrund
            let mut buf = [0u16; 2]; // et tegn er højst to UTF-16-enheder
            let text = c.encode_utf16(&mut buf);
            TextOutW(self.dc, 0, 0, text.as_ptr(), text.len() as i32);
            GdiFlush(); // vent til Windows har tegnet færdigt, før vi læser
            // hvid på sort: blå kanal = hvor meget tegnet dækker pixlen
            std::slice::from_raw_parts(self.pixels, n).iter().map(|&p| (p & 0xFF) as u8).collect()
        }
    }
}

impl Drop for GlyphCache {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old_font);
            SelectObject(self.dc, self.old_bitmap);
            DeleteObject(self.font);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
