//! HJÆLPERE: små matematikfunktioner, en tilfældighedsgenerator og lys/himmel-udregninger.

use super::Rgb;
use super::settings::*;

// ================================================================== MATEMATIK ==

/// Begræns `x` til intervallet [lo, hi].
pub(super) fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    x.max(lo).min(hi)
}

/// Begræns til 0..1.
pub(super) fn c01(x: f64) -> f64 {
    clamp(x, 0.0, 1.0)
}

/// Blød overgang 0..1: starter og slutter roligt i stedet for med et knæk.
pub(super) fn smooth(x: f64) -> f64 {
    let x = c01(x);
    x * x * (3.0 - 2.0 * x)
}

/// Et hop, der falder og preller et par gange (0..1). Bruges til de faldende bogstaver.
pub(super) fn bounce(x: f64) -> f64 {
    // klassisk "bounce out"-kurve: fire parabler efter hinanden
    let (n, d) = (7.5625, 2.75);
    let mut x = c01(x);
    if x < 1.0 / d {
        return n * x * x; // første fald
    }
    if x < 2.0 / d {
        x -= 1.5 / d;
        return n * x * x + 0.75; // første prel
    }
    if x < 2.5 / d {
        x -= 2.25 / d;
        return n * x * x + 0.9375; // andet prel
    }
    x -= 2.625 / d;
    n * x * x + 0.984375 // lille sidste prel
}

pub(super) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Bland to farver: t = 0 giver `a`, t = 1 giver `b`.
pub(super) fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    // hver kanal for sig, afrundet til nærmeste heltal (+ 0.5)
    let m = |i: usize| (a[i] as f64 + (b[i] - a[i]) as f64 * t + 0.5) as i32;
    [m(0), m(1), m(2)]
}

/// Gennemsnit af to farver.
pub(super) fn avg(a: Rgb, b: Rgb) -> Rgb {
    [(a[0] + b[0]) >> 1, (a[1] + b[1]) >> 1, (a[2] + b[2]) >> 1]
}

/// Lille deterministisk tilfældighedsgenerator (xorshift64*), så marken ser ens ud hver
/// gang. (Vi bruger ikke den rigtige tilfældighed, så billedet ikke "hopper" ved resize.)
pub(super) struct Rng(pub(super) u64);

impl Rng {
    /// Tal i [0, 1).
    pub(super) fn random(&mut self) -> f64 {
        // xorshift: bland bits med skift og xor ...
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        // ... gang med en stor primtals-agtig konstant, og tag de 53 øverste bits
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Tal i [a, b).
    pub(super) fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    /// Heltal i [a, b] (begge ender med).
    pub(super) fn randint(&mut self, a: i32, b: i32) -> i32 {
        a + (self.random() * (b - a + 1) as f64) as i32
    }
    /// Et tilfældigt tegn fra `s`.
    pub(super) fn pick(&mut self, s: &str) -> char {
        let v: Vec<char> = s.chars().collect();
        v[(self.random() * v.len() as f64) as usize]
    }
}

// ===================================================================== LYS ==

/// Kornets farve set på afstand (`depth` 0 = langt væk, 1 = tæt på; `r` = modenhed 0..1).
pub(super) fn canopy(depth: f64, r: f64) -> Rgb {
    // først grøn og gylden hver for sig (mørkere tæt på), så bland efter modenhed
    mix(mix(CAN_G_FAR, CAN_G_NEAR, depth), mix(CAN_Y_FAR, CAN_Y_NEAR, depth), r)
}

/// Sollys og aftenrødme på jorden og kornet.
pub(super) fn shade(c: Rgb, light: f64, dawn: f64) -> Rgb {
    // først lysstyrken, så et orange skær oven på (jo mere `dawn`, jo mere skær)
    let l = |v: i32| (v as f64 * light) as i32;
    let c = [l(c[0]), l(c[1]), l(c[2])];
    mix(c, [l(255), l(150), l(90)], 0.30 * dawn)
}

/// Solens højde ved tiden `t`. Den stiger roligt gennem hele introen.
pub(super) fn sun_elevation(t: f64) -> f64 {
    lerp(SUN_START, SUN_END, smooth(t / T_END))
}

/// (lysstyrke, aftenrødme) ud fra solhøjden. Rødmen er aldrig under 0.45: det skal altid
/// være gyldent lys, ikke koldt dagslys.
pub(super) fn lighting(e: f64) -> (f64, f64) {
    let light = 0.55 + 0.45 * smooth((e - 0.05) / 0.3);
    let dawn = smooth(1.0 - (e - 0.15).abs() / 0.17).max(0.45);
    (light, dawn)
}

/// Himlens (farve i toppen, farve ved horisonten) ved solhøjden `e`.
pub(super) fn sky_at(e: f64) -> (Rgb, Rgb) {
    // find de to rækker i SKY, som `e` ligger imellem, og bland mellem dem
    for w in SKY.windows(2) {
        let ((e0, t0, h0), (e1, t1, h1)) = (w[0], w[1]);
        if e <= e1 {
            let k = smooth((e - e0) / (e1 - e0));
            return (mix(t0, t1, k), mix(h0, h1, k));
        }
    }
    (SKY[3].1, SKY[3].2) // højere end tabellen: brug den sidste række
}
