//! FUGLEN og FLYVERUTER.
//!
//! 1. Pixel-art: fuglen er et lille gitter af farver (`BIRD_ART`). `build_bird_poses` laver
//!    alle stillinger ud fra det (sidder, blinker, synger, vinger op/ned), og `scale_sprite`
//!    gør den mindre, når den flyver væk.
//! 2. Ruter: `Path` er en glat kurve gennem nogle punkter (Catmull-Rom), så fuglen flyver
//!    i bløde buer i stedet for lige streger.

use std::collections::HashMap;

use super::helpers::c01;
use super::settings::bird_color;
use super::{Grid, Pt, Rgb};

// ============================================================ PIXEL-ART ==

/// Fuglen som pixel-art (32 pixels bred), lavet ud fra det originale logo. Fuglen kigger
/// mod venstre. Hvert bogstav er en farve, se `bird_color`. `.` = gennemsigtig.
pub(super) const BIRD_ART: [&str; 30] = [
    "........KKKK....................",
    "......KKLLLLKK..................",
    ".....KLLLLGGGGK.................",
    "....KGLGGGGGGGGK................",
    "...KGGGGGEeGGGGdK...............",
    "..KKKKGGGEEGGGGGK...............",
    ".KYYOOKGGGGGGGGGK...............",
    "KOOOOOOKGGGGPGGGdK..............",
    ".KoooooKGGGPPPGGGK..............",
    "..KKKKKGGGGGPGGGGdK.............",
    ".....KGGGGGGGGDdGGK.............",
    "....KGGGGGGGGDGdDddK............",
    "....KGGGGGGGDdGWGdDdK...........",
    "...KGLLGGGGDGWLWGGGDK...........",
    "...KLWLLGGdDLGWLWGGdK...........",
    "...KGLLWLGGDdWLLLWGGdK..........",
    "...KLWLLWLGddGWLWGGGDK..........",
    "....KLLWLLGGDdGGGGdGGDK.........",
    "....KGLLWLGGGDdGGdGDddK.........",
    ".....KGGGLGGGdDGGddGGdDK........",
    ".....KGGGGGGGGdDdGdDdGGdK.......",
    "......KGGGGGGGGdDdGddddGK.......",
    "......KdGGGGGGGGdDDdGGdDdK......",
    ".......KdddGGGGdddDDDdddDDK.....",
    "........KdddddddddddDDDDDDK.....",
    ".........KKKKKKKKKKKKdDDdDK.....",
    "...........RR....RR..KdDDdDK....",
    "..........RRr...RRr...KDdKdDK...",
    ".......tTTTRTt.tTTRTTt.KK.KdDK..",
    "......tT..T..TtT..T..T.....KKKK.",
];
/// Tom plads over fuglen, så udstrakte vinger kan være der.
pub(super) const PAD: usize = 8;
pub(super) const SPR_W: usize = 32;
pub(super) const SPR_H: usize = BIRD_ART.len() + PAD;
/// Fuglens "midtpunkt" i sprite-koordinater (bruges som ankerpunkt på flyveruten).
pub(super) const SPR_CX: f64 = 16.0;
pub(super) const SPR_CY: f64 = 19.0;
/// Næbspidsen (bruges til at placere sangnoderne).
pub(super) const BEAK: Pt = (0.0, 7.0 + PAD as f64);
/// Vingestillinger i rækkefølge under et vingeslag.
pub(super) const FLAP: [&str; 6] = ["up", "upmid", "fold", "down", "fold", "upmid"];
/// Vingestillinger pr. sekund (6 stillinger = ét vingeslag).
pub(super) const FLAP_RATE: f64 = 18.0;

/// Lav et sprite-gitter af tekstrækker (med `PAD` tomme rækker øverst).
fn grid(rows: &[Vec<u8>]) -> Grid {
    // øverst: tomme rækker, hvor de udstrakte vinger kan komme til at stå
    let mut g: Grid = vec![vec![None; SPR_W]; PAD];
    for r in rows {
        // hvert bogstav -> farve; rækken fyldes op til fuld bredde med gennemsigtigt
        let mut row: Vec<Option<Rgb>> = r.iter().map(|&c| bird_color(c)).collect();
        row.resize(SPR_W, None);
        g.push(row);
    }
    g
}

/// Overskriv en bid af en række med andre farvebogstaver (bruges til blink og åbent næb).
fn patch(rows: &mut [Vec<u8>], y: usize, x: usize, s: &str) {
    rows[y][x..x + s.len()].copy_from_slice(s.as_bytes());
}

/// Vingens omrids: (u langs vingen, v på tværs), i brøkdele af længden.
const WING_SHAPE: [Pt; 17] = [
    (0.00, 0.00), (0.30, -0.07), (0.60, -0.06), (0.85, 0.00), (1.00, 0.08),
    (0.93, 0.17), (0.86, 0.17), (0.82, 0.26), (0.72, 0.26), (0.68, 0.35),
    (0.57, 0.34), (0.52, 0.43), (0.40, 0.41), (0.34, 0.49), (0.20, 0.47),
    (0.12, 0.52), (0.00, 0.46),
];

/// Ligger punktet (x, y) inden i polygonen? (klassisk "ray casting": tæl hvor mange
/// kanter en vandret streg fra punktet krydser. Ulige antal = inde.)
fn inside(poly: &[Pt], x: f64, y: f64) -> bool {
    let mut ins = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            ins = !ins;
        }
        j = i;
    }
    ins
}

/// Tegner en udstrakt vinge fra skulderen (sx, sy), drejet til vinklen `angle` (grader).
fn add_wing(grid: &mut Grid, sx: f64, sy: f64, angle: f64, length: f64) {
    let a = angle.to_radians();
    let (ux, uy) = (a.cos(), -a.sin()); // u: retning langs vingen
    let (vx, vy) = if uy < 0.0 { (-uy, ux) } else { (uy, -ux) }; // v: peger bagud mod halen
    let (h, w) = (grid.len(), grid[0].len());

    // 1) find de pixels, der ligger inden i vingens omrids (omregnet til vingens egne u/v)
    let mut cells: Vec<Option<Pt>> = vec![None; w * h];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 + 0.5 - sx, y as f64 + 0.5 - sy);
            let u = (dx * ux + dy * uy) / length;
            let v = (dx * vx + dy * vy) / length;
            if (-0.1..=1.05).contains(&u) && (-0.1..=0.55).contains(&v) && inside(&WING_SHAPE, u, v) {
                cells[y * w + x] = Some((u, v));
            }
        }
    }

    // 2) farv dem: kontur ved kanten, lysere forkant, mørke skel mellem svingfjerene
    for y in 0..h {
        for x in 0..w {
            let Some((u, v)) = cells[y * w + x] else { continue };
            // er en af de fire nabopixels uden for vingen? Så er det en kant
            let mut edge = false;
            for (ex, ey) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x as i32 + ex, y as i32 + ey);
                let inb = nx >= 0 && nx < w as i32 && ny >= 0 && ny < h as i32;
                if !inb || cells[ny as usize * w + nx as usize].is_none() {
                    if u < 0.12 && inb && grid[ny as usize][nx as usize].is_some() {
                        continue; // ingen kant hvor vingen sidder fast på kroppen
                    }
                    edge = true;
                    break;
                }
            }
            let col = if edge {
                b'K'
            } else if v < 0.05 {
                b'L' // forkanten er lysest
            } else if v < 0.16 {
                b'G'
            } else if (u * 7.0).rem_euclid(1.0) < 0.16 && u > 0.3 {
                b'D' // skel mellem svingfjerene
            } else if v < 0.27 {
                b'd'
            } else {
                b'D'
            };
            grid[y][x] = bird_color(col);
        }
    }
}

/// Bygger alle fuglens stillinger: "perch" (sidder), "blink", "sing" (åbent næb),
/// "fold" (flyver, vinger ind) og "up" / "upmid" / "down" (vinger ude).
pub(super) fn build_bird_poses() -> HashMap<&'static str, Grid> {
    let rows: Vec<Vec<u8>> = BIRD_ART.iter().map(|r| r.as_bytes().to_vec()).collect();
    let mut poses = HashMap::new();
    poses.insert("perch", grid(&rows));

    // blink: øjet erstattes af lysegrøn og en kontur-streg
    let mut blink = rows.clone();
    patch(&mut blink, 4, 9, "GG");
    patch(&mut blink, 5, 9, "KK");
    poses.insert("blink", grid(&blink));

    // sang: næbbet åbnes (rød mund i midten)
    let mut sing = rows.clone();
    patch(&mut sing, 8, 1, "KrrrrrK");
    patch(&mut sing, 9, 1, "KooooK");
    patch(&mut sing, 10, 2, "KKKK");
    poses.insert("sing", grid(&sing));

    // I luften: uden ben og kviste (R r T t -> gennemsigtig), med vinger tegnet på
    let body: Vec<Vec<u8>> = rows
        .iter()
        .map(|r| r.iter().map(|&c| if b"RrTt".contains(&c) { b'.' } else { c }).collect())
        .collect();
    poses.insert("fold", grid(&body));
    for (name, ang, ln) in [("up", 74.0, 20.0), ("upmid", 30.0, 21.0), ("down", -66.0, 20.0)] {
        let mut g = grid(&body);
        add_wing(&mut g, 13.0, 12.0 + PAD as f64, ang, ln);
        poses.insert(name, g);
    }
    poses
}

/// Skalerer et sprite med faktor `s`. Hver ny pixel er middelværdien af 3x3 prøver i det
/// gamle billede, så fuglen ser blød ud, når den bliver lille.
pub(super) fn scale_sprite(grid: &Grid, s: f64) -> Grid {
    let (h, w) = (grid.len(), grid[0].len());
    let nw = ((w as f64 * s).round() as usize).max(1);
    let nh = ((h as f64 * s).round() as usize).max(1);
    if nw == w && nh == h {
        return grid.clone(); // ingen skalering nødvendig
    }
    let (fx, fy) = (w as f64 / nw as f64, h as f64 / nh as f64);
    const OFF: [f64; 3] = [0.17, 0.5, 0.83]; // hvor i den nye pixel vi prøver
    (0..nh)
        .map(|j| {
            // de tre gamle rækker, denne nye række dækker
            let srows = OFF.map(|oy| &grid[(((j as f64 + oy) * fy) as usize).min(h - 1)]);
            (0..nw)
                .map(|i| {
                    let (mut sum, mut n) = ([0; 3], 0);
                    for ox in OFF {
                        let xx = (((i as f64 + ox) * fx) as usize).min(w - 1);
                        for src in &srows {
                            if let Some(c) = src[xx] {
                                (0..3).for_each(|k| sum[k] += c[k]);
                                n += 1;
                            }
                        }
                    }
                    // mindst 5 af 9 prøver skal være fugl, ellers er pixlen gennemsigtig
                    if n >= 5 { Some(sum.map(|v| v / n)) } else { None }
                })
                .collect()
        })
        .collect()
}

// ================================================================= RUTER ==

/// Ét punkt på en centripetal Catmull-Rom-kurve mellem p1 og p2 (u = 0..1).
fn cr_point(p0: Pt, p1: Pt, p2: Pt, p3: Pt, u: f64) -> Pt {
    // "tid" mellem punkterne vokser med kvadratroden af afstanden (det er det centripetale)
    let nxt = |ti: f64, a: Pt, b: Pt| ti + (b.0 - a.0).hypot(b.1 - a.1).max(1e-4).sqrt();
    let t0 = 0.0;
    let t1 = nxt(t0, p0, p1);
    let t2 = nxt(t1, p1, p2);
    let t3 = nxt(t2, p2, p3);
    let tt = t1 + (t2 - t1) * u;
    // lineær blanding mellem to punkter svarende til tiderne ta og tb
    let lp = |a: Pt, b: Pt, ta: f64, tb: f64| {
        let k = (tt - ta) / (tb - ta);
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    };
    // Barrys og Goldmans pyramide: bland tre gange, hver gang med færre punkter
    let (a1, a2, a3) = (lp(p0, p1, t0, t1), lp(p1, p2, t1, t2), lp(p2, p3, t2, t3));
    let (b1, b2) = (lp(a1, a2, t0, t2), lp(a2, a3, t1, t3));
    lp(b1, b2, t1, t2)
}

/// En glat kurve gennem nogle punkter, hvor man kan slå op på "hvor langt på ruten" (0..1)
/// med jævn fart.
pub(super) struct Path {
    /// Mange tætte punkter langs kurven.
    p: Vec<Pt>,
    /// Samlet længde fra start til hvert punkt i `p`.
    cum: Vec<f64>,
    total: f64,
}

impl Path {
    pub(super) fn new(pts: &[Pt]) -> Path {
        const PER_SEG: usize = 48; // punkter pr. stykke mellem to kontrolpunkter
        let n = pts.len();
        // forlæng enderne, så kurven også er glat helt ude i start og slut
        let mut ext = vec![(2.0 * pts[0].0 - pts[1].0, 2.0 * pts[0].1 - pts[1].1)];
        ext.extend_from_slice(pts);
        ext.push((2.0 * pts[n - 1].0 - pts[n - 2].0, 2.0 * pts[n - 1].1 - pts[n - 2].1));
        // tegn kurven som mange små punkter
        let mut p = Vec::new();
        for i in 1..ext.len() - 2 {
            for k in 0..PER_SEG {
                p.push(cr_point(ext[i - 1], ext[i], ext[i + 1], ext[i + 2], k as f64 / PER_SEG as f64));
            }
        }
        p.push(pts[n - 1]);
        // læg afstandene sammen, så vi kan finde "x procent af vejen"
        let mut cum = vec![0.0];
        for w in p.windows(2) {
            cum.push(cum[cum.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        let last = cum[cum.len() - 1];
        Path { p, cum, total: if last > 0.0 { last } else { 1.0 } }
    }

    /// Punktet `u` (0..1) af vejen ad ruten.
    pub(super) fn at(&self, u: f64) -> Pt {
        let s = c01(u) * self.total; // ønsket afstand fra start
        // binær søgning efter det første punkt, der er længere væk end `s`
        let i = self.cum.partition_point(|&c| c < s);
        if i == 0 {
            return self.p[0];
        }
        if i >= self.p.len() {
            return self.p[self.p.len() - 1];
        }
        // bland lineært mellem de to nabopunkter
        let (s0, s1) = (self.cum[i - 1], self.cum[i]);
        let k = if s1 > s0 { (s - s0) / (s1 - s0) } else { 0.0 };
        let (a, b) = (self.p[i - 1], self.p[i]);
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    }
}
