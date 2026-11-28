//! SCENEN: landskabet for ét gitter og tegningen af ét billede.
//!
//! * `Scene::layout` bygger landskabet (korn, skyer, træer, rute for fuglen ...) og kaldes
//!   hver gang gitterets størrelse ændres. Den virker for alle gitterstørrelser mellem
//!   `MIN_COLS x MIN_ROWS` og `MAX_COLS x MAX_ROWS`: alt placeres ud fra gitterets mål.
//! * `Scene::render(t, t_exit)` tegner ét billede ved tiden `t`, lag for lag nedefra og op.
//!   Selve lagene ligger i `layers.rs`:
//!
//!   | lag | funktioner                                | hvad                           |
//!   |-----|-------------------------------------------|--------------------------------|
//!   | 1   | `sky`, `sun`, `clouds`, `trees`, `field`  | pixels: himmel, sol, mark ...  |
//!   | 2   | `clods`, `grain`, `text`                  | tegn: jordklumper, strå, tekst |
//!   | 3   | `bird_state`, `draw_bird`, `particles` ...| fuglen og effekter oven på     |
//!
//! Hver tegnecelle er to "pixels" over hinanden (tegnet `▀`: forgrund = øverste pixel,
//! baggrund = nederste). Lag 1 er pixels, lag 2 er rigtige tegn (`|`, `¥`, `█` ...) oven på,
//! og fuglen tegnes til sidst som pixels hen over det hele.

use std::collections::HashMap;

use super::bird::*;
use super::helpers::*;
use super::layers::{glyph, glyph_w, WORD};
use super::settings::*;
use super::{Cell, Grid, Over, Pt, HALF};

/// Én kornplante. Alt der skal være tilfældigt, vælges én gang i `make_plant`.
pub(super) struct Plant {
    pub(super) x: i32,
    /// Rækken hvor strået står (nederste tegn).
    pub(super) y: i32,
    /// Hvilken række i marken: 0 = bagerst, større = tættere på.
    pub(super) k: i32,
    /// Fuld højde i tegn og antal tegn i akset.
    pub(super) h: i32,
    pub(super) nh: i32,
    /// Forsinkelse af vækst og modning, så ikke alle planter følger hinanden.
    pub(super) dg: f64,
    pub(super) dr: f64,
    /// Hvor meget strået svajer i vinden.
    pub(super) amp: f64,
    /// Lille tilfældig lysforskel (0..4).
    pub(super) jq: i32,
    /// Tegnene i akset, øverst først.
    pub(super) head: Vec<char>,
    /// Har planten avner (de fine hår øverst)?
    pub(super) awn: bool,
    pub(super) sprout: char,
    /// Evt. et blad: (hvor højt på strået, retning -1/+1).
    pub(super) leaf: Option<(i32, i32)>,
    /// De helt forreste strå tegnes brede (`\|/`).
    pub(super) wide: bool,
}

pub(super) struct Cloud {
    /// Startposition, fart (kolonner/sekund), bredde og gennemsigtighed.
    pub(super) x0: f64,
    pub(super) y: i32,
    pub(super) v: f64,
    pub(super) w: i32,
    pub(super) alpha: f64,
    /// Skyens pixels: (dx, dy, skygge 0..1 hvor 1 = underside).
    pub(super) pix: Vec<(i32, i32, f64)>,
}

/// Landskabet for ét gitter. `render(t)` tegner ét billede.
pub(super) struct Scene {
    /// Fuglens stillinger (bygget én gang i `Intro::new`).
    pub(super) poses: HashMap<&'static str, Grid>,
    /// Gitterets størrelse i celler, og rækken hvor horisonten ligger.
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) hy: i32,
    /// Tekstens placering og bogstavernes x-forskydning (tegn, x).
    pub(super) text_y: i32,
    pub(super) text_x: i32,
    pub(super) letters: Vec<(char, i32)>,
    /// Fuglens skala (1.0 = original størrelse) og solens radius i pixels.
    pub(super) bs: f64,
    pub(super) sun_r: i32,
    /// Antal rækker i marken.
    pub(super) nrows: i32,
    pub(super) plants: Vec<Plant>,
    /// Jordklumper: (kolonne, række, tegn, lys?). Giver jorden tekstur, før kornet dækker.
    pub(super) clods: Vec<(i32, i32, char, bool)>,
    /// Tilfældig lysforskel pr. pixel (jordkorn, løv).
    pub(super) noise: Vec<Vec<i32>>,
    /// Trælinjens højde i pixels for hver kolonne.
    pub(super) trees: Vec<i32>,
    pub(super) clouds: Vec<Cloud>,
    /// Hvor fuglen lander (øverste pixelrække af spriten og midtpunktet).
    pub(super) land_top: i32,
    pub(super) land: Pt,
    /// Fuglens flyverute op til teksten ...
    pub(super) path: Path,
    /// ... og ruten væk fra teksten op mod øverste venstre hjørne, når der trykkes ENTER.
    pub(super) exit_path: Path,
    /// Tidspunkt og sted hvor fuglen bryder gennem kornet.
    pub(super) t_burst: f64,
    pub(super) burst_at: Pt,
    /// Avner der flyver op ved udbruddet: (vx, vy, levetid, tegn, forsinkelse).
    pub(super) particles: Vec<(f64, f64, f64, char, f64)>,
}

impl Scene {
    // ................................................................ layout ..
    /// Bygger landskabet til et gitter på `w` x `h` celler (mindst `MIN_COLS x MIN_ROWS`).
    pub(super) fn layout(poses: &HashMap<&'static str, Grid>, w: i32, h: i32) -> Scene {
        debug_assert!(w >= MIN_COLS && h >= MIN_ROWS, "gitteret er mindre end MIN_COLS x MIN_ROWS");
        let ph = 2 * h; // højde i pixels (to pixels pr. celle)
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ 1729); // fast frø: samme mark hver gang

        // -- inddeling: himmel foroven, mark forneden (en fjerdedel til en tredjedel)
        let fh = ((h as f64 * if h >= 34 { 0.30 } else { 0.25 }).round() as i32).max(5);
        let hy = h - fh; // horisontens række
        let lift = ((h as f64 * 0.1).round() as i32).max(2); // så højt de forreste strå rager op

        // -- tekst: centreret, lige over kornet
        let text_h = glyph(WORD.chars().next().unwrap()).len() as i32;
        let text_y = (hy - lift - text_h - 2).max(1);
        let text_w: i32 = WORD.chars().map(glyph_w).sum();
        let text_x = (w - text_w).div_euclid(2); // kan blive negativ i meget smalle vinduer
        let mut letters = Vec::new(); // hvert bogstav og dets afstand fra tekstens venstre kant
        let mut x = 0;
        for ch in WORD.chars() {
            letters.push((ch, x));
            x += glyph_w(ch);
        }

        // -- fuglens størrelse: den skal kunne sidde over teksten uden at komme uden for
        //    skærmen, og må højst fylde knap en tredjedel af bredden
        let bs = clamp(((2 * text_y - 1) as f64 / 30.0).min(w as f64 * 0.3 / SPR_W as f64), 0.3, 1.0);
        let bs = (bs * 96.0).round() / 96.0; // samme trin som sprite-skaleringen
        let sun_r = ((ph as f64 * 0.055) as i32).max(3);

        let mut s = Scene {
            poses: poses.clone(),
            w,
            h,
            hy,
            text_y,
            text_x,
            letters,
            bs,
            sun_r,
            nrows: 0,
            plants: Vec::new(),
            clods: Vec::new(),
            noise: Vec::new(),
            trees: Vec::new(),
            clouds: Vec::new(),
            land_top: 0,
            land: (0.0, 0.0),
            path: Path::new(&[(0.0, 0.0), (1.0, 1.0)]), // rigtige ruter bygges længere nede
            exit_path: Path::new(&[(0.0, 0.0), (1.0, 1.0)]),
            t_burst: T_BIRD + 0.3,
            burst_at: (0.3 * w as f64, 2.0 * hy as f64),
            particles: Vec::new(),
        };

        // -- kornet: en række planter for hver række i marken (bagerst -> forrest) ...
        let n = h - 1 - hy; // antal rækker nedenfor horisonten
        s.nrows = n + 1;
        for k in 0..n {
            let depth = k as f64 / (n - 1).max(1) as f64; // 0 = langt væk, 1 = tæt på
            let y = hy + 1 + k;
            for x in 0..w {
                // enkelte huller i rækken (flere langt væk)
                if rng.random() > 0.9 - 0.15 * depth {
                    continue;
                }
                // planter tæt på er højere end dem langt væk
                let ph_ = (((2.0 + 4.2 * depth) * rng.uniform(0.85, 1.18)).round() as i32).max(2);
                let p = s.make_plant(&mut rng, x, y, k, ph_, if ph_ <= 3 { 1 } else { 2 }, 0.35 + 1.1 * depth);
                s.plants.push(p);
            }
        }
        // ... og til sidst nogle få høje strå helt forrest, der rager op mod himlen
        let mut last = -9;
        for x in 0..w {
            if x - last < 3 || rng.random() > 0.2 {
                continue; // højst ét højt strå pr. tre kolonner, og kun hver femte gang
            }
            last = x;
            let ph_ = h - (hy - lift) + rng.randint(-1, 2);
            let mut p = s.make_plant(&mut rng, x, h - 1, n, ph_, 4, 2.6);
            p.wide = true;
            p.head = vec!['|'; p.nh as usize];
            if p.awn {
                p.head[0] = rng.pick("'\""); // avnerne øverst
            }
            s.plants.push(p);
        }

        // -- jordklumper: små tegn på de rækker, hvor jorden er (7 % af cellerne)
        for y in hy..h {
            for x in 0..w {
                if rng.random() < 0.07 {
                    s.clods.push((x, y, rng.pick(",.:;'`"), rng.random() < 0.4));
                }
            }
        }
        // tilfældig lysforskel pr. pixel, så jorden og løvet ikke ser plastik-agtigt glat ud
        s.noise = (0..ph).map(|_| (0..w).map(|_| rng.randint(-7, 7)).collect()).collect();

        // -- trælinje: overlappende runde trækroner, lavere helt henne ved solen
        let tree_max = (ph as f64 * 0.085).round().max(3.0);
        let sun_x = 0.82 * w as f64;
        let mut crown = vec![0.0f64; w as usize]; // højde af trækronerne pr. kolonne
        for _ in 0..(w / 5).max(8) {
            let cx = rng.uniform(0.0, w as f64); // midte, bredde og højde på ét træ
            let r = rng.uniform(2.0, 6.0);
            let ht = tree_max * rng.uniform(0.35, 1.0);
            for x in ((cx - r) as i32).max(0)..(((cx + r) as i32) + 1).min(w) {
                // halvcirkel-profil; overlappende træer: det højeste vinder
                let k = (1.0 - ((x as f64 - cx) / r).powi(2)).max(0.0).sqrt();
                crown[x as usize] = crown[x as usize].max(ht * k);
            }
        }
        s.trees = crown
            .iter()
            .enumerate()
            .map(|(x, &c)| {
                // et gab i trælinjen omkring solen, så den kan titte frem
                let dip = 1.0 - 0.75 * (-((x as f64 - sun_x) / (0.1 * w as f64)).powi(2)).exp();
                (c.max(tree_max * 0.25) * dip).round() as i32
            })
            .collect();

        // -- skyer
        let ck = clamp(h as f64 / 40.0, 0.5, 1.4); // skala efter gitterets højde
        for _ in 0..(w / 30).max(3) {
            let cw = (rng.randint(14, 24) as f64 * ck) as i32; // skyens halve bredde
            let cy = rng.uniform(5.0, (hy as f64).max(6.0)) as i32;
            let x0 = rng.uniform(0.0, (w + 2 * cw) as f64);
            let v = rng.uniform(1.2, 2.6); // fart i kolonner/sekund
            let alpha = rng.uniform(0.78, 0.92);
            // en sky er nogle få overlappende, let fladtrykte cirkler
            let np = rng.randint(4, 6);
            let puffs: Vec<(f64, f64, f64)> = (0..np)
                .map(|_| {
                    let a = rng.uniform(-cw as f64 / 2.0, cw as f64 / 2.0);
                    let b = rng.uniform(-1.5, 1.0) * ck;
                    (a, b, rng.uniform(2.5, 4.8) * ck)
                })
                .collect();
            // gør cirklerne til pixels; `dy` bestemmer skyggen (øverst lys, nederst mørk)
            let mut pix = Vec::new();
            for dy in -7..=2 {
                for dx in -cw..=cw {
                    let hit = puffs.iter().any(|&(px, py, r)| {
                        (dx as f64 - px).powi(2) + ((dy as f64 - py) * 1.25).powi(2) <= r * r
                    });
                    if hit {
                        pix.push((dx, dy, c01((dy as f64 + 5.0) / 8.0)));
                    }
                }
            }
            s.clouds.push(Cloud { x0, y: cy, v, w: cw, alpha, pix });
        }

        // -- fuglens ruter (x = kolonne, y = pixelrække). Først op af kornet, i en sløjfe
        //    over himlen og ned på teksten ...
        let (wf, phf, hyf) = (w as f64, ph as f64, hy as f64);
        let sh = (SPR_H as f64 * bs).round() as i32; // spritens højde i pixels
        s.land_top = 2 * text_y - sh; // fuglen sidder lige oven på teksten
        s.land = (text_x as f64 + text_w as f64 / 2.0, s.land_top as f64 + SPR_CY * bs);
        let (lx, ly) = s.land;
        s.path = Path::new(&[
            (0.30 * wf, phf + 24.0), // start: lidt under skærmens nederste kant
            (0.31 * wf, 2.0 * hyf - 6.0), // lige ved horisonten
            (0.40 * wf, 0.28 * phf),
            (0.57 * wf, 0.17 * phf), // højeste punkt
            (0.77 * wf, 0.30 * phf),
            (0.66 * wf, ly - 0.07 * phf),
            (lx, ly), // landing
        ]);
        // ... og når der trykkes ENTER: op mod øverste venstre hjørne
        s.exit_path = Path::new(&[
            (lx, ly),
            (lx - 0.14 * wf, ly + 0.02 * phf), // et lille hop ned og væk fra teksten
            (0.24 * wf, ly - 0.03 * phf),
            (0.09 * wf, 0.08 * phf),
            (0.02 * wf, 0.03 * phf),
        ]);

        // -- udbruddet: find hvornår fuglen bryder gennem kornet (nærmer sig horisonten)
        //    og lad lidt avner flyve op derfra
        for i in 0..200 {
            let tb = T_BIRD + i as f64 * 0.005;
            let (cx, cy) = s.flight_pos(tb);
            if cy < 2.0 * hyf + 6.0 {
                s.t_burst = tb;
                s.burst_at = (cx, 2.0 * hyf + 2.0);
                break;
            }
        }
        for _ in 0..22 {
            let pt = (
                rng.uniform(-16.0, 16.0), // vandret fart
                rng.uniform(-30.0, -12.0), // lodret fart (op)
                rng.uniform(0.7, 1.4),    // levetid
                rng.pick(",'`.*"),
                rng.uniform(-0.1, 0.15), // lille forsinkelse
            );
            s.particles.push(pt);
        }
        s
    }

    /// Vælger alle tilfældige egenskaber for én plante.
    fn make_plant(&self, rng: &mut Rng, x: i32, y: i32, k: i32, h: i32, nh: i32, amp: f64) -> Plant {
        let nh = nh.min(h - 1); // aksets længde kan ikke være længere end strået
        let dg = rng.uniform(0.0, 0.3); // forsinkelse af væksten
        // forsinkelse af modningen: lidt tilfældig, lidt bølgeformet hen over marken
        let dr = clamp(rng.uniform(0.0, 0.22) + 0.12 * (0.5 + 0.5 * (x as f64 * 0.11 + k as f64).sin()), 0.0, 0.35);
        let jq = rng.randint(0, 4);
        let awn = nh >= 2 && rng.random() < 0.8;
        // aksets tegn, øverst først: korte strå får ét tegn, lange får ¥ og evt. avner
        let head = if nh == 1 {
            vec![rng.pick(if (k as f64) < self.nrows as f64 * 0.3 { "'\":;" } else { "¥¥Y" })]
        } else {
            let mut hd = vec!['¥'; nh as usize];
            if awn {
                hd[0] = rng.pick("'\"");
            }
            hd
        };
        // et blad på siden af høje strå (60 % af dem)
        let leaf = if h >= 6 && rng.random() < 0.6 {
            let a = rng.randint(2, (h / 2).max(2));
            Some((a, if rng.random() < 0.5 { -1 } else { 1 }))
        } else {
            None
        };
        Plant { x, y, k, h, nh, dg, dr, amp, jq, head, awn, sprout: rng.pick(".,"), leaf, wide: false }
    }

    // ................................................................ hjælp ..
    /// Solens midtpunkt (x, y i pixels) ved solhøjden `e`.
    pub(super) fn sun_pos(&self, e: f64) -> Pt {
        let hp = 2.0 * self.hy as f64; // horisontens pixelrække
        let r = self.sun_r as f64;
        // lavt: lige under horisonten; højt: nær toppen
        (self.w as f64 * 0.82, lerp(hp + r + 1.0, r + 4.0, e))
    }

    /// Fuglens position ved tiden `t`: jævn fart op af kornet og rundt, og så en blid
    /// opbremsning til landingen.
    pub(super) fn flight_pos(&self, t: f64) -> Pt {
        let tau = c01((t - T_BIRD) / FLIGHT); // 0..1 gennem flyveturen
        let c = 0.7; // andel af turen med jævn fart
        let u = if tau < c {
            tau
        } else {
            // de sidste 30 %: farten falder jævnt til 0 (en parabel)
            let d = tau - c;
            c + d - d * d / (2.0 * (1.0 - c))
        };
        self.path.at(u / (c + (1.0 - c) / 2.0)) // gør u til 0..1 af hele ruten
    }

    /// Fuglens stilling skaleret med `s` og evt. spejlvendt.
    pub(super) fn sprite(&self, name: &str, flip: bool, s: f64) -> Grid {
        let sp = scale_sprite(&self.poses[name], (s * 96.0).round() / 96.0);
        if flip { sp.into_iter().map(|r| r.into_iter().rev().collect()).collect() } else { sp }
    }

    // ................................................................ render ..
    /// Tegner ét billede ved tiden `t` (sekunder). Lagene tegnes nedefra og op.
    /// `t_exit` er tidspunktet, hvor der blev trykket ENTER (None = ikke trykket endnu).
    pub(super) fn render(&self, t: f64, t_exit: Option<f64>) -> Vec<Vec<Cell>> {
        let (w, h) = (self.w as usize, self.h as usize);
        // alt der afhænger af tiden udregnes først, og sendes så til lagene
        let e = sun_elevation(t);
        let (light, dawn) = lighting(e);
        let grow = c01((t - T_GROW0) / (T_GROW1 - T_GROW0)); // 0 = bar jord, 1 = fuldt udvokset
        let ripe = c01((t - T_RIPE0) / (T_RIPE1 - T_RIPE0)); // 0 = grønt, 1 = gyldent
        // hvor meget det rasler i kornet: op før fuglen, ned igen når den er brudt igennem
        let rustle = smooth((t - T_RUSTLE) / 0.25) * (1.0 - smooth((t - self.t_burst - 0.1) / 0.35));

        // lag 1: pixels (himmel, sol, skyer, træer, mark)
        let (_, haze) = sky_at(e); // horisontens farve bruges som "dis" over træer og mark
        let mut px = self.sky(e, dawn);
        self.sun(&mut px, e);
        self.clouds(&mut px, t);
        self.trees(&mut px, haze, e);
        self.field(&mut px, grow, ripe, light, dawn, haze);

        // lag 2: tegn oven på pixels (jordklumper, korn, tekst)
        let mut ov: Vec<Vec<Over>> = vec![vec![None; w]; h];
        self.clods(&mut ov, &px, grow, light);
        self.grain(&mut ov, t, grow, ripe, rustle, light, dawn);
        self.text(&mut ov, t);

        // sæt pixels og tegn sammen til celler: et tegn har sin egen forgrundsfarve og
        // pixelfarven nedenunder (gennemsnittet af de to pixels) som baggrund
        let mut frame: Vec<Vec<Cell>> = (0..h)
            .map(|y| {
                let (top, bot) = (&px[2 * y], &px[2 * y + 1]);
                (0..w)
                    .map(|x| match ov[y][x] {
                        Some((c, f, b)) => (c, f, b.unwrap_or_else(|| avg(top[x], bot[x]))),
                        None => (HALF, top[x], bot[x]),
                    })
                    .collect()
            })
            .collect();

        // lag 3: fuglen og effekter oven på det hele
        if let Some(b) = self.bird_state(t, t_exit) {
            self.draw_bird(&mut frame, &ov, b);
        }
        self.particles(&mut frame, t);
        self.notes(&mut frame, t, t_exit);
        self.hint(&mut frame, t, t_exit);
        self.farewell(&mut frame, t, t_exit);
        frame
    }
}

/// Et helt tomt billede (alle celler i `BLANK`-farven).
pub(super) fn blank_frame(cols: i32, rows: i32) -> Vec<Vec<Cell>> {
    vec![vec![(' ', BLANK, BLANK); cols as usize]; rows as usize]
}

/// Fader et billede mod `BLANK`: k = 0 uændret, k = 1 helt tomt.
pub(super) fn fade_to_blank(frame: &mut [Vec<Cell>], k: f64) {
    for cell in frame.iter_mut().flatten() {
        // tegn og placering bevares; kun farverne blandes mod baggrunden
        cell.1 = mix(cell.1, BLANK, k);
        cell.2 = mix(cell.2, BLANK, k);
    }
}
