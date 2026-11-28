//! LAGENE: al tegning af ét billede, lag for lag (kaldes fra `Scene::render` i scene.rs).
//!
//! * HIMMEL   - himmel, sol (med stråler), skyer og trælinjen ved horisonten  (pixels)
//! * MARK     - jord med furer, jordklumper og kornstråene                     (pixels + tegn)
//! * TEKST    - den store CANARY-tekst                                         (tegn)
//! * FUGL     - fuglen, avner, sangnoder, "Tryk på ENTER" og farvel-glimtet     (oven på alt)

use super::bird::*;
use super::helpers::*;
use super::scene::Scene;
use super::settings::*;
use super::{Cell, Grid, Over, Rgb, FULL, HALF};

impl Scene {
    // ================================================================ HIMMEL ==
    /// Himlens farveforløb fra toppen til horisonten, med varm glød omkring solen.
    pub(super) fn sky(&self, e: f64, dawn: f64) -> Vec<Vec<Rgb>> {
        let (w, hp) = (self.w as usize, 2 * self.hy as usize);
        let (top, hor) = sky_at(e);
        // grundfarven: hver pixelrække er en blanding af top- og horisontfarven
        // (potensen 1.35 holder toppen blå længere, så horisonten fylder mindre)
        let mut rows: Vec<Vec<Rgb>> =
            (0..hp).map(|py| vec![mix(top, hor, (py as f64 / (hp.max(2) - 1) as f64).powf(1.35)); w]).collect();
        // varm glød: de nederste rækker over horisonten farves orange, mest lige under solen
        let sx = self.sun_pos(e).0;
        let span = w as f64 * 0.32; // glødens bredde
        let hx: Vec<f64> = (0..w).map(|x| (-((x as f64 - sx) / span).powi(2)).exp()).collect();
        let band = hp.min(36); // så mange pixelrækker får glød
        let warm = [255, 138, 70];
        for py in hp - band..hp {
            // jo tættere på horisonten, jo kraftigere glød (kvadratisk)
            let v = ((py - (hp - band)) as f64 / band as f64).powi(2) * dawn * 0.8;
            if v > 0.01 {
                let base = rows[py][0];
                rows[py] = hx.iter().map(|&k| mix(base, warm, v * k)).collect();
            }
        }
        rows
    }

    /// Solskiven med kantfarve, glød og lysstråler.
    pub(super) fn sun(&self, px: &mut [Vec<Rgb>], e: f64) {
        let (w, hp, r) = (self.w, 2 * self.hy, self.sun_r as f64);
        let (sx, sy) = self.sun_pos(e);
        let k = smooth(e / 0.5); // 0 = orange og lav, 1 = næsten hvid og høj
        let core = mix([255, 190, 110], [255, 252, 235], k); // midten
        let edge = mix([250, 130, 50], [255, 226, 140], k); // kanten er mere orange
        let glowc = mix([255, 160, 80], [255, 236, 190], k); // gløden udenom
        let gs = 0.85 - 0.42 * k; // glødens styrke
        let rg = r * (5.0 - 1.8 * k); // glødens rækkevidde
        // vi behøver kun gå igennem pixels i et kvadrat omkring solen
        let (y0, y1) = (((sy - rg) as i32).max(0), ((sy + rg) as i32 + 1).min(hp - 1));
        let (x0, x1) = (((sx - rg) as i32).max(0), ((sx + rg) as i32 + 1).min(w - 1));
        for py in y0..=y1 {
            let row = &mut px[py as usize];
            let dy = py as f64 + 0.5 - sy;
            for x in x0..=x1 {
                let dx = x as f64 + 0.5 - sx;
                let d = (dx * dx + dy * dy).sqrt(); // afstand fra solens midte
                let c = &mut row[x as usize];
                if d < r - 0.5 {
                    *c = mix(core, edge, (d / r).powi(3)); // selve skiven
                } else if d < r + 0.5 {
                    *c = mix(mix(*c, glowc, gs), edge, r + 0.5 - d); // blød kant
                } else if d < rg {
                    let g = 1.0 - (d - r) / (rg - r); // 1 ved skiven, 0 yderst
                    // stråler: glødens styrke varierer med vinklen omkring solen
                    let ray = (dy.atan2(dx) * 9.0 + 0.4).cos().max(0.0).powi(8);
                    *c = mix(*c, glowc, c01(gs * g * g * (1.0 + 1.2 * ray * g)));
                }
            }
        }
    }

    /// Skyer der driver hen over himlen. Overside lys, underside mørk.
    pub(super) fn clouds(&self, px: &mut [Vec<Rgb>], t: f64) {
        let (w, hp) = (self.w, 2 * self.hy);
        // ni nuancer fra lys til mørk; hver skypixel vælger en efter sin højde i skyen
        let shades: Vec<Rgb> = (0..9).map(|i| mix(CLOUD_HI, CLOUD_LO, i as f64 / 8.0)).collect();
        for cl in &self.clouds {
            let span = (w + 2 * cl.w) as f64;
            // skyen glider mod højre og dukker op igen i venstre side, når den er væk
            let cx = (cl.x0 + cl.v * t).rem_euclid(span) - cl.w as f64;
            for &(dx, dy, sh) in &cl.pix {
                let x = (cx + dx as f64) as i32;
                let y = cl.y + dy;
                if (0..w).contains(&x) && (0..hp).contains(&y) {
                    // skyen er næsten dækkende (alpha), så himlen lige skinner igennem
                    let c = &mut px[y as usize][x as usize];
                    *c = mix(*c, shades[(sh * 8.0) as usize], cl.alpha);
                }
            }
        }
    }

    /// Mørk trælinje ved horisonten med kantlys fra solen og lidt dis.
    pub(super) fn trees(&self, px: &mut [Vec<Rgb>], haze: Rgb, e: f64) {
        let hp = 2 * self.hy;
        let sx = self.sun_pos(e).0;
        for (x, &ht) in self.trees.iter().enumerate() {
            // træer nær solen får gyldent kantlys
            let near_sun = (-((x as f64 - sx) / (0.25 * self.w as f64)).powi(2)).exp();
            for k in 0..ht {
                let py = (hp - 1 - k) as usize; // fra horisonten og opad
                // jo højere oppe i trækronen, jo mere kantlys, og jo mere dis
                let up = (k + 1) as f64 / ht as f64;
                let leaf = mix(TREE, TREE_RIM, 0.55 * near_sun * up * up);
                let c = mix(leaf, haze, 0.18 + 0.22 * up);
                let z = self.noise[py][x] / 2; // lidt løv-tekstur
                px[py][x] = c.map(|v| (v + z).clamp(0, 255));
            }
        }
    }

    // ================================================================== MARK ==
    /// Markens pixelrækker. Jorden har furer i perspektiv, der løber mod et forsvindingspunkt
    /// ved horisonten. Efterhånden som kornet gror, dækker kornfarven jorden.
    pub(super) fn field(&self, px: &mut Vec<Vec<Rgb>>, g: f64, r: f64, light: f64, dawn: f64, haze: Rgb) {
        let hp = 2 * self.hy as usize; // første pixelrække under horisonten
        let n = 2 * self.h as usize - hp; // antal pixelrækker i marken
        let vx = 0.62 * self.w as f64; // forsvindingspunktets kolonne
        const FURROW_K: f64 = 3.6; // furernes tæthed
        let r = smooth(r);
        let cov = smooth((g - 0.15) / 0.75); // hvor meget kornet dækker jorden (0..1)
        for i in 0..n {
            let f = i as f64 / (n.max(2) - 1) as f64; // 0 = langt væk, 1 = tæt på
            // rækkens grundfarve: jord, der gradvist erstattes af kornfarve efterhånden som det gror
            let soil = mix(SOIL_FAR, SOIL_NEAR, f.powf(0.8));
            let base = shade(mix(soil, canopy(f, r), cov), light, dawn);
            let base = mix(base, haze, 0.35 * (1.0 - f).powi(2)); // dis langt væk
            // furer i perspektiv: afstanden fra horisonten (+4 så de fjerneste rækker ikke eksploderer)
            let d = i as f64 + 4.0;
            // furernes kontrast: væk når kornet dækker, og tonet ud mod horisonten
            let amp = (1.0 - cov) * smooth(i as f64 / 10.0) * 0.30;
            let row = (0..self.w as usize)
                .map(|x| {
                    // sinus af "sidelæns afstand i verden" (x delt med dybden) giver furer
                    // der konvergerer mod forsvindingspunktet
                    let ridge = if amp > 0.0 {
                        ((x as f64 - vx) * FURROW_K / d * std::f64::consts::TAU).sin()
                    } else {
                        0.0
                    };
                    let k = 1.0 + amp * ridge; // lysere på ryggene, mørkere i furerne
                    let z = self.noise[hp + i][x]; // jordkorn
                    base.map(|v| ((v as f64 * k) as i32 + z).clamp(0, 255))
                })
                .collect();
            px.push(row);
        }
    }

    /// Jordklumper som små tegn. Forsvinder, når kornet har dækket jorden.
    pub(super) fn clods(&self, ov: &mut [Vec<Over>], px: &[Vec<Rgb>], g: f64, light: f64) {
        if smooth((g - 0.15) / 0.75) >= 0.95 {
            return; // jorden er dækket, ingen klumper at se
        }
        for &(x, y, ch, lit) in &self.clods {
            // klumpens farve udledes af jorden under den (gennemsnit af de to pixels)
            let bg = avg(px[2 * y as usize][x as usize], px[2 * y as usize + 1][x as usize]);
            // lyse klumper fanger solen, mørke ligger i skygge
            let col = if lit { mix(bg, [255, 205, 150], 0.30 * light) } else { mix(bg, BLACK, 0.35) };
            ov[y as usize][x as usize] = Some((ch, col, None));
        }
    }

    /// Farver til én plante: ([strå, aks, avner], strå-gradient fra skygge til lys).
    /// Tallene `rq`, `lq`, `dq` er afrundede (modenhed, lys, aftenrødme).
    fn plant_pal(&self, k: i32, jq: i32, rq: i32, lq: i32, dq: i32) -> ([Rgb; 3], [Rgb; 8]) {
        let depth = k as f64 / (self.nrows - 1) as f64; // 0 = bagerst, 1 = forrest
        let (r, light, dawn, j) = (rq as f64 / 12.0, lq as f64 / 24.0, dq as f64 / 8.0, (jq - 2) as f64 / 2.0);
        let out = [STALK, HEAD, AWN].map(|(g, y)| {
            let mut c = mix(g, y, r); // grøn -> gylden efter modenhed
            // lille tilfældig lysforskel pr. plante (-1..1): lysere eller mørkere
            c = if j > 0.0 { mix(c, WHITE, 0.14 * j) } else { mix(c, BLACK, -0.18 * j) };
            c = mix(c, [190, 200, 214], (1.0 - depth) * 0.15); // lidt dis langt væk
            if k == self.nrows - 1 {
                c = mix(c, [126, 70, 0], 0.22); // de forreste strå står mod himlen
            }
            shade(c, light, dawn)
        });
        // strået bliver mørkere nede i skyggen mellem planterne
        let dark = shade(mix(canopy(depth, r), BLACK, 0.42), light, dawn);
        let grad = std::array::from_fn(|i| mix(dark, out[0], (i as f64 / 7.0).powf(1.2)));
        (out, grad)
    }

    /// Kornstrå: gror, modner og svajer i vinden (+ rasler, hvor fuglen kommer op).
    pub(super) fn grain(&self, ov: &mut [Vec<Over>], t: f64, g: f64, ripe: f64, rustle: f64, light: f64, dawn: f64) {
        if g <= 0.0 {
            return; // intet er spiret endnu
        }
        let w = self.w;
        // vind pr. kolonne: to langsomme bølger + et vindstød der løber hen over marken
        let gx = (t * 40.0).rem_euclid((w + 80) as f64) - 40.0; // vindstødets kolonne
        let mut wind: Vec<f64> = (0..w)
            .map(|x| {
                let x = x as f64;
                0.42 * (1.9 * t + 0.17 * x).sin()
                    + 0.18 * (0.8 * t - 0.06 * x + 1.3).sin()
                    + 0.85 * (-((x - gx) / 11.0).powi(2)).exp()
            })
            .collect();
        // det rasler i kornet, lige hvor fuglen bryder op: ekstra hurtig vind i et smalt bælte
        if rustle > 0.01 {
            let bx = self.burst_at.0;
            for x in ((bx - 14.0) as i32).max(0)..((bx + 15.0) as i32).min(w) {
                let xf = x as f64;
                wind[x as usize] += rustle * 1.5 * (-((xf - bx) / 5.0).powi(2)).exp() * (t * 30.0 + xf * 1.9).sin();
            }
        }
        let sprout = shade(SPROUT, light, dawn);
        // afrundede værdier, så planter med næsten samme farve får samme palet
        let (lq, dq) = ((light * 24.0 + 0.5) as i32, (dawn * 8.0 + 0.5) as i32);
        for p in &self.plants {
            // `gr` = planten vækst 0..1 (hver plante starter lidt forskudt)
            let mut gr = (g - p.dg) / 0.7;
            if gr <= 0.0 {
                continue; // denne plante er ikke spiret endnu
            }
            let y0 = p.y;
            if gr < 0.1 {
                ov[y0 as usize][p.x as usize] = Some((p.sprout, sprout, None)); // lige spiret
                continue;
            }
            gr = gr.min(1.0);
            let r = smooth((ripe - p.dr) / 0.65); // denne plantes modenhed
            let (pal, grad) = self.plant_pal(p.k, p.jq, (r * 12.0 + 0.5) as i32, lq, dq);
            let hc = ((p.h as f64 * gr.powf(0.85) + 0.5) as i32).max(1); // nuværende højde
            // aksets længde vokser først, når strået er højt nok
            let mut nh = if gr < 0.55 { 0 } else if gr < 0.8 { 1 } else { p.nh };
            if nh >= hc {
                nh = if hc > 1 { hc - 1 } else { 0 };
            }
            let sw = p.amp * wind[p.x as usize] * (hc as f64 / p.h as f64); // svaj foroven
            let den = (hc - 1).max(1) as f64;
            // bladet vises først, når strået er højt nok til at have plads til det
            let leaf = p.leaf.filter(|l| gr > 0.3 && l.0 < hc - nh);
            let mut prev = 0; // forrige rækkes sidelæns forskydning (til at vælge / \ |)
            for i in 0..hc {
                let yy = y0 - i; // rækken (nedefra og op)
                if yy < 0 {
                    break;
                }
                let row = &mut ov[yy as usize];
                let f = i as f64 / den; // 0 = foden, 1 = toppen
                let off = (sw * f * f).round() as i32; // jo højere oppe, jo mere svaj
                let x = p.x + off;
                if let Some((li, ld)) = leaf {
                    let lx = x + ld;
                    if i == li && (0..w).contains(&lx) {
                        row[lx as usize] = Some((if ld > 0 { '/' } else { '\\' }, grad[(f * 7.0) as usize], None));
                    }
                }
                if (0..w).contains(&x) {
                    let (ch, mut col);
                    if i >= hc - nh {
                        // aks og avner (øverste del)
                        let j = (hc - 1 - i) as usize; // 0 = allerøverst
                        ch = p.head[j.min(p.head.len() - 1)];
                        col = if j == 0 && p.awn && nh == p.nh { pal[2] } else { pal[1] };
                        if p.wide && ch == '|' {
                            // bredt aks tæt på: \|/
                            if x > 0 {
                                row[x as usize - 1] = Some(('\\', col, None));
                            }
                            if x + 1 < w {
                                row[x as usize + 1] = Some(('/', col, None));
                            }
                            col = pal[0];
                        }
                    } else {
                        // selve strået: tegnet hælder, hvor strået bøjer
                        ch = if off > prev { '/' } else if off < prev { '\\' } else { '|' };
                        col = if hc > 3 { grad[(f * 7.0) as usize] } else { pal[0] };
                    }
                    row[x as usize] = Some((ch, col, None));
                }
                prev = off;
            }
        }
    }

    // ================================================================= TEKST ==
    /// CANARY: bogstaverne falder ind ét ad gangen, og en glans glider hen over dem.
    pub(super) fn text(&self, ov: &mut [Vec<Over>], t: f64) {
        if t < T_TEXT {
            return; // endnu ikke begyndt at falde
        }
        let (w, h) = (self.w, self.h);
        // teksten giver lidt efter, lige når fuglen lander (en tiendedel sekund)
        let dip = 0.0 <= t - T_LAND && t - T_LAND < 0.1;
        let (dip_lo, dip_hi) = (self.land.0 - 9.0 * self.bs, self.land.0 + 7.0 * self.bs);
        // glansen glider mod højre (90 kolonner/sekund), første gang lige før landingen,
        // og kommer igen hver `SHINE_PERIOD` sekunder
        let shine = if t >= T_LAND - 0.3 { ((t - T_LAND + 0.3) % SHINE_PERIOD) * 90.0 - 10.0 } else { -999.0 };
        for (i, &(ch, lx)) in self.letters.iter().enumerate() {
            let p = (t - T_TEXT - i as f64 * LETTER_GAP) / LETTER_FALL; // 0..1 gennem faldet
            if p <= 0.0 {
                continue; // dette bogstav er ikke begyndt at falde
            }
            let g = glyph(ch);
            let x0 = self.text_x + lx;
            // bogstavets lodrette position: preller ned fra oven (`bounce`)
            let mut ty = self.text_y - ((1.0 - bounce(p)) * (self.text_y + 7) as f64).round() as i32;
            if dip && (x0 as f64) < dip_hi && (x0 + glyph_w(ch)) as f64 > dip_lo {
                ty += 1; // bogstaverne under fuglen giver lidt efter
            }
            for (r, line) in g.iter().enumerate() {
                let y = ty + r as i32;
                if !(0..h).contains(&y) {
                    continue; // uden for skærmen
                }
                // farven løber fra lys lime foroven til mørkere forneden
                let face = mix(TEXT_TOP, TEXT_BOT, r as f64 / (g.len() - 1) as f64);
                for (c, gc) in line.chars().enumerate() {
                    let x = x0 + c as i32;
                    if gc == ' ' || !(0..w).contains(&x) {
                        continue;
                    }
                    let col = if gc == FULL {
                        // bogstavets flade: glansen lyser op, hvor den lige er (skråt, `r * 0.9`)
                        let s = 1.0 - ((lx + c as i32) as f64 - shine - r as f64 * 0.9).abs() / 3.5;
                        if s > 0.0 { mix(face, TEXT_GLINT, 0.8 * s) } else { face }
                    } else {
                        TEXT_SHADOW // kantstregerne (╗ ═ ║ ...) er skygge
                    };
                    ov[y as usize][x as usize] = Some((gc, col, None));
                }
            }
        }
    }

    // ================================================================== FUGL ==
    /// Hvor og hvordan fuglen ser ud ved tiden `t` (None = ikke kommet endnu, eller væk).
    pub(super) fn bird_state(&self, t: f64, t_exit: Option<f64>) -> Option<BirdState> {
        if t < T_BIRD {
            return None; // fuglen er ikke kommet endnu
        }
        // -- ENTER er trykket: fuglen letter og flyver op mod øverste venstre hjørne,
        //    mindre og mindre, til den forsvinder
        if let Some(te) = t_exit {
            let tau = (t - te) / EXIT_DUR; // 0..1 gennem udflugten
            if tau >= 1.0 {
                return None; // væk
            }
            let s = self.bs * (1.0 - tau).powf(1.5); // fuglen skrumper
            if s * 30.0 < 1.2 {
                return None; // så lille at den ikke længere kan tegnes
            }
            let (cx, cy) = self.exit_path.at(tau.powf(1.25)); // lidt langsom start
            let name = FLAP[((t - te) * FLAP_RATE) as usize % FLAP.len()];
            return Some((self.sprite(name, false, s), (cx - SPR_CX * s).round() as i32, (cy - SPR_CY * s).round() as i32, false));
        }
        // -- i luften
        if t < T_LAND {
            let tau = (t - T_BIRD) / FLIGHT;
            let (cx, cy) = self.flight_pos(t);
            // kig lidt frem og tilbage i tid for at se, hvilken vej fuglen flyver
            let (ax, _) = self.flight_pos(t - 0.02);
            let (bx, _) = self.flight_pos(t + 0.02);
            let flip = bx - ax > 0.0; // flyver mod højre -> spejlvend (spriten kigger mod venstre)
            let behind = cy + 14.0 * self.bs > 2.0 * (self.hy - 4) as f64; // stadig nede i kornet
            // vingeslag, men glid med vingerne halvt ude lige før landingen
            let name = if tau > 0.9 { "upmid" } else { FLAP[(t * FLAP_RATE) as usize % FLAP.len()] };
            let s = self.bs;
            return Some((self.sprite(name, flip, s), (cx - SPR_CX * s).round() as i32, (cy - SPR_CY * s).round() as i32, behind));
        }
        // -- sidder på teksten og venter: synger (åbent næb i takt med noderne) og blinker,
        //    og det gentager sig i ring
        let idle = t - T_LAND; // sekunder siden landingen
        let cyc = (idle - SONG_START).rem_euclid(SONG_PERIOD); // sekunder inde i sangen
        let name = if idle >= SONG_START && cyc < 0.9 && cyc % 0.3 < 0.15 {
            "sing" // tre toner, hver en femtedel sekund med åbent næb
        } else if idle > 0.15 && (idle - 0.15) % 1.8 < 0.1 {
            "blink"
        } else {
            "perch"
        };
        let left = (self.land.0 - SPR_CX * self.bs).round() as i32;
        let top = self.land_top + if idle < 0.1 { 2 } else { 0 }; // lille dyk ved landingen
        Some((self.sprite(name, false, self.bs), left, top, false))
    }

    /// Tegner fuglens pixels oven på billedet (to pixels pr. tegnecelle).
    pub(super) fn draw_bird(&self, frame: &mut [Vec<Cell>], ov: &[Vec<Over>], bird: BirdState) {
        let (sp, left, top, behind) = bird;
        let (sh, sw) = (sp.len() as i32, sp[0].len() as i32);
        // gå kun igennem de celler (rækker), som spriten dækker
        for cy in top.div_euclid(2).max(0)..((top + sh - 1).div_euclid(2) + 1).min(self.h) {
            let r0 = 2 * cy - top; // spritens række for cellens øverste pixel
            let px_at = |r: i32, i: usize| if (0..sh).contains(&r) { sp[r as usize][i] } else { None };
            for i in 0..sw as usize {
                let cx = left + i as i32;
                if !(0..self.w).contains(&cx) {
                    continue;
                }
                let (a, b) = (px_at(r0, i), px_at(r0 + 1, i)); // øverste og nederste pixel
                if a.is_none() && b.is_none() {
                    continue; // intet af fuglen i denne celle
                }
                let cell = &mut frame[cy as usize][cx as usize];
                let (ch, fg, bg) = *cell;
                if behind && ov[cy as usize][cx as usize].is_some() {
                    // fuglen er bag stråene: den skinner igennem som baggrund
                    let c = match (a, b) {
                        (Some(a), Some(b)) => avg(a, b),
                        (Some(x), None) | (None, Some(x)) => avg(x, bg),
                        (None, None) => unreachable!(),
                    };
                    *cell = (ch, fg, c);
                    continue;
                }
                // find de to pixelfarver, der lå under fuglen (hvor fuglen ikke dækker)
                let (ut, ub) = match ch {
                    FULL => (fg, fg),
                    HALF => (fg, bg),
                    _ => (bg, bg),
                };
                *cell = (HALF, a.unwrap_or(ut), b.unwrap_or(ub));
            }
        }
    }

    /// Lægger et tegn med gennemsigtighed `alpha` oven på cellen (til avner, noder osv.).
    fn put(&self, frame: &mut [Vec<Cell>], x: i32, y: i32, ch: char, col: Rgb, alpha: f64) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            let cell = &mut frame[y as usize][x as usize];
            let (c0, f0, b0) = *cell;
            // baggrunden under tegnet: for en halv-celle er det gennemsnittet af de to pixels
            let bg = match c0 {
                HALF => avg(f0, b0),
                FULL => f0,
                _ => b0,
            };
            *cell = (ch, mix(bg, col, alpha), bg);
        }
    }

    /// Avner der flyver op, da fuglen bryder gennem kornet.
    pub(super) fn particles(&self, frame: &mut [Vec<Cell>], t: f64) {
        let dt = t - self.t_burst; // sekunder siden udbruddet
        if !(0.0..=1.6).contains(&dt) {
            return;
        }
        let (x0, y0) = self.burst_at;
        for &(vx, vy, life, ch, delay) in &self.particles {
            let d = dt - delay;
            if d < 0.0 || d > life {
                continue; // ikke begyndt endnu, eller væk igen
            }
            let x = x0 + vx * d;
            let py = y0 + vy * d + 0.5 * 34.0 * d * d; // tyngdekraft trækker dem ned igen
            let a = 1.0 - smooth((d - life * 0.6) / (life * 0.4)); // toner ud mod slutningen
            self.put(frame, x.round() as i32, (py / 2.0).floor() as i32, ch, [250, 214, 120], a);
        }
    }

    /// Sangnoder der stiger op fra næbbet i takt med sangen (en ny sang hver `SONG_PERIOD`).
    /// Efter ENTER synges der ikke flere noder, men de allerede sungne svæver væk.
    pub(super) fn notes(&self, frame: &mut [Vec<Cell>], t: f64, t_exit: Option<f64>) {
        let start = T_LAND + SONG_START;
        if t < start {
            return;
        }
        // næbbets position i gitteret: noderne starter lige foran det
        let bx = (self.land.0 - SPR_CX * self.bs + BEAK.0 * self.bs).round() as i32;
        let by = (self.land_top + (BEAK.1 * self.bs) as i32).div_euclid(2);
        let song = start + ((t - start) / SONG_PERIOD).floor() * SONG_PERIOD; // denne sangs start
        for j in 0..3 {
            let t0 = song + j as f64 * 0.3; // tidspunktet noden bliver sunget (som åbent næb)
            let d = t - t0; // sekunder siden noden blev sunget
            if !(0.0..=1.4).contains(&d) || t_exit.is_some_and(|te| t0 > te) {
                continue;
            }
            // noden svæver op og til venstre og vugger lidt fra side til side
            let x = bx as f64 - 1.0 - d * 5.0 + (d * 6.0 + j as f64).sin() * 0.8;
            let y = by as f64 - d * 4.5;
            let a = 1.0 - smooth((d - 0.8) / 0.6); // toner ud
            let ch = if j % 2 == 0 { '♪' } else { '♫' };
            self.put(frame, x.round() as i32, y.round() as i32, ch, [255, 206, 70], a);
        }
    }

    /// Et lille glimt, hvor fuglen forsvandt i hjørnet.
    pub(super) fn farewell(&self, frame: &mut [Vec<Cell>], t: f64, t_exit: Option<f64>) {
        let Some(te) = t_exit else { return };
        let tau = (t - te) / EXIT_DUR;
        if !(0.8..=1.25).contains(&tau) {
            return; // kun lige før og efter fuglen forsvinder
        }
        let (x, y) = self.exit_path.at(tau.min(1.0).powf(1.25));
        // glimtet vokser fra en prik til en stjerne og toner så ud igen
        let ch = if tau < 0.9 { '·' } else if tau < 1.0 { '+' } else if tau < 1.12 { '*' } else { '·' };
        let a = 1.0 - smooth((tau - 1.1) / 0.15);
        self.put(frame, x.round() as i32, (y / 2.0).floor() as i32, ch, [255, 248, 210], a);
    }

    /// "Tryk på ENTER" nederst; tones ind og pulserer let. Forsvinder, når der er trykket.
    pub(super) fn hint(&self, frame: &mut [Vec<Cell>], t: f64, t_exit: Option<f64>) {
        if t < T_LAND + 0.1 || t_exit.is_some() {
            return;
        }
        let a = smooth((t - T_LAND - 0.1) / 0.4); // tones ind efter landingen
        let pulse = 0.8 + 0.2 * (t * 3.2).sin(); // lyser og dæmpes rolig
        let msg: Vec<char> = "  Press ENTER  ".chars().collect();
        let y = (self.h - 1) as usize; // nederste række
        let x0 = (self.w - msg.len() as i32).div_euclid(2); // centreret
        for (i, &ch) in msg.iter().enumerate() {
            let x = x0 + i as i32;
            if (0..self.w).contains(&x) {
                let cell = &mut frame[y][x as usize];
                let (c0, f0, b0) = *cell;
                let under = if c0 == HALF { avg(f0, b0) } else { b0 };
                // mørk baggrund bag teksten, så den kan læses over marken
                let bg = mix(under, [24, 16, 8], 0.75 * a);
                *cell = (ch, mix(bg, [255, 238, 196], a * pulse), bg);
            }
        }
    }
}

/// Fuglen klar til tegning: (sprite, venstre kolonne, øverste pixelrække, bag_kornet).
pub(super) type BirdState = (Grid, i32, i32, bool);

// ================================================================ BOGSTAVERNE ==
/// Ordet der falder ind. Bogstaverne er tegnet i `glyph` (kun disse 5 bogstaver findes).
pub(super) const WORD: &str = "CANARY";

/// Ét bogstav som 6 rækker blok-tegn. `█` er bogstavets flade, de øvrige (`╗ ╝ ═ ║ ...`)
/// bliver tegnet i skyggefarve.
pub(super) fn glyph(c: char) -> [&'static str; 6] {
    match c {
        'C' => [" ██████╗", "██╔════╝", "██║     ", "██║     ", "╚██████╗", " ╚═════╝"],
        'A' => [" █████╗ ", "██╔══██╗", "███████║", "██╔══██║", "██║  ██║", "╚═╝  ╚═╝"],
        'N' => ["███╗   ██╗", "████╗  ██║", "██╔██╗ ██║", "██║╚██╗██║", "██║ ╚████║", "╚═╝  ╚═══╝"],
        'R' => ["██████╗ ", "██╔══██╗", "██████╔╝", "██╔══██╗", "██║  ██║", "╚═╝  ╚═╝"],
        _ => ["██╗   ██╗", "╚██╗ ██╔╝", " ╚████╔╝ ", "  ╚██╔╝  ", "   ██║   ", "   ╚═╝   "], // Y
    }
}

/// Bogstavets bredde i tegn.
pub(super) fn glyph_w(c: char) -> i32 {
    glyph(c)[0].chars().count() as i32
}
