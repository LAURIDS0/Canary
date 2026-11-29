//! ARME OG HÆNDER: det man ser af sig selv, når man holder om trillebørens håndtag.
//!
//! Hver arm er to led (overarm og underarm i en arbejdsjakkes ærme) fra skulderen til håndleddet, og et sæt læderhandsker: en
//! håndflade oven på håndtaget, fire fingre der folder sig rundt om det, og en tommel. Albuen findes med den almindelige
//! to-led-regel (leddenes længder ligger fast, og albuen peger nedad og lidt udad), så armene bøjer sig naturligt, når
//! håndtagene løftes, sænkes eller svajer med skridtene.
//!
//! Alt bygges af kugler og kegler i lav opløsning, nye hvert billede (ca. 15.000 hjørner), og tegnes med trillebørens egen shader.

use crate::engine::base::math::Vec3;

const SIDES: usize = 9;

/// Hjørner à 20 bytes som i trillebørens model: f32 x y z, i8 nx ny nz glans, u8 r g b 0.
pub struct Mesh {
    pub data: Vec<u8>,
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Mesh {
    pub fn new() -> Mesh {
        Mesh { data: Vec::with_capacity(20 * 16000) }
    }

    pub fn vertices(&self) -> i32 {
        (self.data.len() / 20) as i32
    }

    fn vert(&mut self, p: Vec3, n: Vec3, color: [f32; 3], gloss: f32) {
        for v in [p.x, p.y, p.z] {
            self.data.extend_from_slice(&v.to_le_bytes());
        }
        for v in [n.x, n.y, n.z] {
            self.data.push((v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8);
        }
        self.data.push((gloss.clamp(0.0, 1.0) * 127.0).round() as i8 as u8);
        self.data.extend_from_slice(&[byte(color[0]), byte(color[1]), byte(color[2]), 0]);
    }

    /// En kugle (lav opløsning).
    pub fn sphere(&mut self, c: Vec3, r: f32, color: [f32; 3], gloss: f32) {
        let (slices, stacks) = (8usize, 5usize);
        let pt = |i: usize, j: usize| {
            let (th, ph) = (std::f32::consts::TAU * i as f32 / slices as f32, std::f32::consts::PI * j as f32 / stacks as f32);
            let n = Vec3::new(ph.sin() * th.cos(), ph.cos(), ph.sin() * th.sin());
            (c + n * r, n)
        };
        for j in 0..stacks {
            for i in 0..slices {
                let (a, b, cc, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
                for t in [a, b, cc, a, cc, d] {
                    self.vert(t.0, t.1, color, gloss);
                }
            }
        }
    }

    /// En kegle (cylinder med to radier) mellem to punkter, uden ender (dem lukker kuglerne i leddene).
    pub fn tube(&mut self, p0: Vec3, p1: Vec3, r0: f32, r1: f32, color: [f32; 3], gloss: f32) {
        let axis = p1 - p0;
        if axis.length_sq() < 1e-10 {
            return;
        }
        let a = axis.normalized();
        let helper = if a.y.abs() < 0.9 { Vec3::new(0.0, 1.0, 0.0) } else { Vec3::new(1.0, 0.0, 0.0) };
        let u = a.cross(helper).normalized();
        let v = a.cross(u);
        let ring = |k: usize| {
            let th = std::f32::consts::TAU * k as f32 / SIDES as f32;
            u * th.cos() + v * th.sin()
        };
        for k in 0..SIDES {
            let (n0, n1) = (ring(k), ring(k + 1));
            let (a0, a1, b0, b1) = (p0 + n0 * r0, p0 + n1 * r0, p1 + n0 * r1, p1 + n1 * r1);
            for (p, n) in [(a0, n0), (b0, n0), (b1, n1), (a0, n0), (b1, n1), (a1, n1)] {
                self.vert(p, n, color, gloss);
            }
        }
    }

    /// Et led: kegle og en kugle i slutningen.
    pub fn limb(&mut self, p0: Vec3, p1: Vec3, r0: f32, r1: f32, color: [f32; 3], gloss: f32) {
        self.tube(p0, p1, r0, r1, color, gloss);
        self.sphere(p1, r1, color, gloss);
    }
}

const SLEEVE: [f32; 3] = [0.13, 0.20, 0.31];
const CUFF: [f32; 3] = [0.09, 0.14, 0.22];
const LEATHER: [f32; 3] = [0.42, 0.28, 0.14];
const LEATHER_DARK: [f32; 3] = [0.32, 0.21, 0.10];

/// To-led-armen: skulder, håndled, ledlængder og en retning, albuen peger i.
fn elbow(shoulder: Vec3, wrist: Vec3, upper: f32, fore: f32, pole: Vec3) -> (Vec3, Vec3) {
    let mut d = wrist - shoulder;
    let reach = d.length().min(upper + fore - 0.002).max(0.05);
    let dir = d.normalized();
    d = dir * reach;
    let wrist = shoulder + d;
    let x = (upper * upper - fore * fore + reach * reach) / (2.0 * reach);
    let y = (upper * upper - x * x).max(0.0).sqrt();
    let side = (pole - dir * pole.dot(dir)).normalized();
    (shoulder + dir * x + side * y, wrist)
}

/// Armene og handskerne til begge hænder. `grip` er de to håndtags midte (venstre, højre) i verden, `along` retningen
/// håndtagene løber (fremad), `up` trillebørens op-retning, `body` fødderne, `back` retningen bagud fra kroppen, `right` kroppens højre side,
/// og `sway` hvordan skuldrene følger skridtene (til siden, op).
pub fn build(grips: [Vec3; 2], along: Vec3, up: Vec3, lat: Vec3, body: Vec3, right: Vec3, sway: (f32, f32)) -> Mesh {
    let mut m = Mesh::new();
    for (&side, &g) in [-1.0f32, 1.0].iter().zip(&grips) {
        // lat peger mod højre side af trillebøren; indad mod midten er derfor modsat sidens fortegn
        let inward = lat * (-side);
        let r = 0.038 + 0.011; // håndtagets radius og en fingers
        // håndfladen ligger oven på håndtaget; fingrene folder sig rundt (over, ind og under)
        let palm = g + up * (r + 0.004) + inward * 0.006;
        m.sphere(palm, 0.040, LEATHER, 0.15);
        m.tube(palm - along * 0.036, palm + along * 0.036, 0.040, 0.040, LEATHER, 0.15);
        m.sphere(palm - along * 0.036, 0.040, LEATHER, 0.15);
        m.sphere(palm + along * 0.036, 0.040, LEATHER, 0.15);
        for f in 0..4 {
            let x = (f as f32 - 1.5) * 0.026;
            let len = [0.9, 1.0, 0.97, 0.82][f];
            let mut prev: Option<Vec3> = None;
            for k in 0..=4 {
                let th = 0.30 + 2.7 * (k as f32 / 4.0) * len;
                let p = g + along * x + up * (r * th.cos()) + inward * (r * th.sin());
                if let Some(q) = prev {
                    m.limb(q, p, 0.0115, 0.0115, if f % 2 == 0 { LEATHER } else { LEATHER_DARK }, 0.12);
                } else {
                    m.sphere(p, 0.0115, LEATHER, 0.12);
                }
                prev = Some(p);
            }
        }
        // tommelen går den anden vej rundt og mødes med fingrene
        let mut prev: Option<Vec3> = None;
        for k in 0..=3 {
            let th = -0.25 - 1.9 * (k as f32 / 3.0);
            let p = g + along * 0.052 + up * (r * th.cos()) + inward * (r * th.sin()) - inward * 0.012;
            if let Some(q) = prev {
                m.limb(q, p, 0.0125, 0.0125, LEATHER_DARK, 0.12);
            } else {
                m.sphere(p, 0.0125, LEATHER_DARK, 0.12);
            }
            prev = Some(p);
        }
        // håndled og arm: skulderen sidder på kroppen, albuen peger ned og lidt udad
        let wrist = palm - along * 0.075 + up * 0.012;
        // (skulderen sidder lidt bag kameraet, så overarmen forsvinder ud af billedets kant i stedet for at ende midt i det)
        let back = Vec3::new(-right.z, 0.0, right.x);
        let shoulder = body + Vec3::new(0.0, 1.32 + sway.1, 0.0) + right * (side * 0.21 + sway.0) + back * 0.20;
        let (el, wr) = elbow(shoulder, wrist, 0.30, 0.29, Vec3::new(0.0, -1.0, 0.0) + right * side * 0.55);
        m.limb(wr, wr - (wr - palm).normalized() * 0.0, 0.031, 0.031, CUFF, 0.1); // manchet
        m.limb(wr, el, 0.029, 0.034, SLEEVE, 0.05);
        m.limb(el, shoulder, 0.034, 0.040, SLEEVE, 0.05);
        // handsken fortsætter lidt op på underarmen
        m.tube(wr, wr + (el - wr).normalized() * 0.06, 0.033, 0.033, LEATHER, 0.15);
    }
    m
}
