//! VÆSKE PÅ CPU'EN: Position Based Fluids (Macklin & Müller, 2013), 3D, med flere tråde.
//!
//! Motoren kører nu al simulation på grafikkortet (`sim/fluid_gpu.rs`). Denne CPU-udgave er den
//! samme algoritme, skrevet så den er lettere at læse og teste, og den leverer
//! startpositionerne (`initial_block`) til GPU-udgaven. Testene nederst tjekker metoden.
//!
//! # Idéen i korte træk
//! Vand er tusindvis af små partikler. Vand kan ikke presses sammen, så hver partikel skal
//! have den samme "tæthed" (antal naboer pr. rumfang) som hvilevand. Hvert tidsskridt:
//!
//! 1. Tyngdekraften trækker partiklerne, og vi gætter, hvor de ender (`pred`).
//! 2. Vi finder hver partikels naboer (et rumligt gitter gør det hurtigt).
//! 3. Gentag nogle gange: er en partikel for tæt på sine naboer, skubbes de fra hinanden.
//!    (Det er selve "tryk"-beregningen: `lambda` er hvor hårdt der skal skubbes.)
//! 4. Hastigheden bliver "hvor langt partiklen faktisk kom", og lidt viskositet jævner
//!    hastighederne ud, så vandet ikke bliver til sand.
//!
//! Alle længder er meter, tider er sekunder.
//!
//! # Tråde
//! Naboer og tryk beregnes for hver partikel for sig, så arbejdet deles ligeligt mellem
//! trådene. Imellem de enkelte faser (naboer -> lambda -> flytning ...) venter trådene på
//! hinanden ved en `Barrier`. Se `Buf` for hvorfor det er sikkert.

use std::f32::consts::PI;
use std::sync::Barrier;

use crate::engine::base::math::Vec3;

// ------------------------------------------------------------------ indstillinger --
/// Afstanden mellem partiklerne i hvilevand (= partiklernes "størrelse").
pub const SPACING: f32 = 0.027;
/// Kernens rækkevidde: partikler nærmere end dette påvirker hinanden (ca. 33 naboer).
const H: f32 = 2.0 * SPACING;
const H2: f32 = H * H;
/// Flest naboer vi gemmer pr. partikel.
const MAX_NEIGH: usize = 64;
/// Hvor mange gange trykket regnes om pr. delskridt. Flere = mere ukomprimerbart, men langsommere.
const ITERATIONS: usize = 3;
/// Delskridt pr. billede. Tiden pr. delskridt er `DT`.
const SUBSTEPS: usize = 2;
const DT: f32 = 1.0 / 60.0 / SUBSTEPS as f32;
const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
/// En partikel må højst flyttes så langt i ét trykskridt (sikkerhed mod enkelte partikler der
/// bliver skubbet vildt, f.eks. klemt i et hjørne).
const MAX_STEP: f32 = 0.3 * SPACING;
/// Ingen partikel bevæger sig hurtigere end dette (meter i sekundet). Vand der falder 1 meter
/// når ca. 4,5 m/s, så det her rammer aldrig noget ægte, kun fejl.
const MAX_SPEED: f32 = 12.0;
/// Afstanden fra væggen, hvor partiklernes midte må komme.
const WALL: f32 = 0.5 * SPACING;
/// Gør trykberegningen blødere (undgår division med næsten nul). Større = blødere vand.
const EPS_RELAX: f32 = 200.0 * (0.08 / H) * (0.08 / H); // skaleret med kernen
/// Fjerner at partikler klumper sig sammen (kunstigt "overfladetryk"), se paperet.
const S_CORR_K: f32 = 1.0e-4 * (H / 0.08) * (H / 0.08);
/// Hvor meget hastighederne jævnes ud mellem naboer (viskositet).
const VISCOSITY: f32 = 0.04;

// Kernerne (formler der siger, hvor meget en nabo betyder som funktion af afstanden).
// `POLY6` bruges til tæthed, `SPIKY` til tryk-retningen (den er stejl helt tæt på).
const POLY6: f32 = 315.0 / (64.0 * PI * H * H * H * H * H * H * H * H * H);
const SPIKY_GRAD: f32 = -45.0 / (PI * H * H * H * H * H * H);

/// Tæthedskernen som funktion af afstanden i anden (`r2`).
fn poly6(r2: f32) -> f32 {
    let d = H2 - r2;
    POLY6 * d * d * d
}

/// Kernens gradient (retningen "væk fra naboen", stejlere jo tættere): `d` er forskellen
/// mellem partiklernes positioner og `r` deres afstand.
fn spiky_grad(d: Vec3, r: f32) -> Vec3 {
    if r < 1e-6 {
        return Vec3::ZERO; // samme sted: ingen retning
    }
    d * (SPIKY_GRAD * (H - r) * (H - r) / r)
}

// ---------------------------------------------------------------------- tråd-hjælp --
/// En rå peger til et array, som flere tråde kan skrive i på samme tid.
///
/// Det er sikkert her, fordi trådene følger to regler: (1) i hver fase skriver en tråd kun i
/// de pladser, den selv ejer (partikel `lo..hi`), og (2) mellem to faser, hvor der læses det,
/// andre har skrevet, står en `Barrier`. Derfor rører to tråde aldrig samme plads samtidig.
struct Buf<T>(*mut T);
unsafe impl<T> Sync for Buf<T> {}
unsafe impl<T> Send for Buf<T> {}

impl<T: Copy> Buf<T> {
    fn new(v: &mut [T]) -> Buf<T> {
        Buf(v.as_mut_ptr())
    }
    /// Læs plads `i`. Kalderen sikrer at `i` er inden for arrayet og ikke skrives lige nu.
    unsafe fn get(&self, i: usize) -> T {
        unsafe { *self.0.add(i) }
    }
    /// Skriv plads `i`. Kalderen sikrer at `i` er inden for arrayet og ejes af denne tråd.
    unsafe fn set(&self, i: usize, v: T) {
        unsafe { *self.0.add(i) = v }
    }
}

// ------------------------------------------------------------------------ væsken --
/// Hele væsken: partiklerne og alt der skal bruges til at flytte dem.
pub struct Fluid {
    /// Partiklernes positioner og hastigheder (det som tegnes).
    pub pos: Vec<Vec3>,
    pub vel: Vec<Vec3>,
    /// Hvor "skummende" hver partikel er (0..1): hurtig og med få naboer (sprøjt, bølgetoppe).
    /// Aftager langsomt, så skum bliver hængende et øjeblik. Bruges kun til tegningen.
    pub foam: Vec<f32>,
    /// Boksens størrelse (fra (0,0,0) til `size`).
    pub size: Vec3,
    /// Midlertidige data pr. partikel.
    pred: Vec<Vec3>,
    lambda: Vec<f32>,
    delta: Vec<Vec3>,
    vel_new: Vec<Vec3>,
    /// Naboer: `MAX_NEIGH` pladser pr. partikel, og hvor mange der er brugt.
    neigh: Vec<u32>,
    neigh_n: Vec<u32>,
    /// Det rumlige gitter: celle -> hvilke partikler der ligger i den.
    grid_dims: (usize, usize, usize),
    cell_start: Vec<u32>,
    cell_items: Vec<u32>,
    /// Tætheden hvilevand har (målt på et ideelt gitter af partikler).
    rho0: f32,
    threads: usize,
}

impl Fluid {
    /// En boks på `size` meter med en blok vand i den ene ende ("dam break").
    pub fn new(size: Vec3) -> Fluid {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
        let dims = (
            (size.x / H).ceil() as usize + 1,
            (size.y / H).ceil() as usize + 1,
            (size.z / H).ceil() as usize + 1,
        );
        let mut f = Fluid {
            pos: Vec::new(),
            vel: Vec::new(),
            foam: Vec::new(),
            size,
            pred: Vec::new(),
            lambda: Vec::new(),
            delta: Vec::new(),
            vel_new: Vec::new(),
            neigh: Vec::new(),
            neigh_n: Vec::new(),
            grid_dims: dims,
            cell_start: vec![0; dims.0 * dims.1 * dims.2 + 1],
            cell_items: Vec::new(),
            rho0: rest_density(),
            threads,
        };
        f.reset();
        f
    }

    /// Starter forfra: en blok vand i boksens venstre ende.
    pub fn reset(&mut self) {
        self.pos = initial_block(self.size, SPACING);
        let n = self.pos.len();
        self.vel = vec![Vec3::ZERO; n];
        self.foam = vec![0.0; n];
        self.pred = self.pos.clone();
        self.lambda = vec![0.0; n];
        self.delta = vec![Vec3::ZERO; n];
        self.vel_new = vec![Vec3::ZERO; n];
        self.neigh = vec![0; n * MAX_NEIGH];
        self.neigh_n = vec![0; n];
        self.cell_items = vec![0; n];
    }

    pub fn len(&self) -> usize {
        self.pos.len()
    }

    /// Hvor "dybt i vandet" partikel `i` er (0 = alene i luften, 1 = fuld af naboer). Bruges til
    /// at tegne isolerede partikler som små dråber i stedet for store kugler.
    pub fn support(&self, i: usize) -> f32 {
        (self.neigh_n[i] as f32 / 30.0).min(1.0)
    }

    /// Flytter væsken ét billede frem (1/60 sekund).
    pub fn step(&mut self) {
        self.sort_particles();
        for _ in 0..SUBSTEPS {
            self.substep();
        }
        self.update_foam();
    }

    /// Sorterer partiklerne efter hvor de er i rummet (celle for celle). Partikler der ligger
    /// tæt på hinanden i rummet kommer så også tæt på hinanden i hukommelsen, og det gør
    /// naboopslagene meget hurtigere (processoren får det den skal bruge fra sin cache).
    /// Ingen partikel har et "navn", så rækkefølgen er ligegyldig for simulationen og tegningen.
    fn sort_particles(&mut self) {
        let dims = self.grid_dims;
        let cells = dims.0 * dims.1 * dims.2;
        // counting sort på cellenummeret (samme metode som `build_grid`)
        let mut start = vec![0u32; cells + 1];
        for p in &self.pos {
            start[cell_of(*p, dims) + 1] += 1;
        }
        for c in 0..cells {
            start[c + 1] += start[c];
        }
        let mut order = vec![0u32; self.pos.len()]; // order[ny plads] = gammelt indeks
        for (i, p) in self.pos.iter().enumerate() {
            let c = cell_of(*p, dims);
            order[start[c] as usize] = i as u32;
            start[c] += 1;
        }
        // flyt det der skal huskes mellem billeder; resten genberegnes hvert delskridt
        self.pos = order.iter().map(|&i| self.pos[i as usize]).collect();
        self.vel = order.iter().map(|&i| self.vel[i as usize]).collect();
        self.foam = order.iter().map(|&i| self.foam[i as usize]).collect();
    }

    /// Opdaterer skummet: partikler der bevæger sig hurtigt og har få naboer (altså sprøjter
    /// eller sidder yderst på en bølge) bliver skummende. Skum aftager langsomt igen.
    fn update_foam(&mut self) {
        for i in 0..self.pos.len() {
            let speed = self.vel[i].length();
            // 1 = luftbåren (få naboer), 0 = dybt inde i vandet (ca. 33 naboer)
            let airy = ((30.0 - self.neigh_n[i] as f32) / 20.0).clamp(0.0, 1.0);
            let target = ((speed - 1.0) * 0.5).clamp(0.0, 1.0) * (0.3 + 0.7 * airy);
            self.foam[i] = (self.foam[i] * 0.985).max(target);
        }
    }

    /// Ét delskridt, se oversigten øverst i filen.
    fn substep(&mut self) {
        let n = self.pos.len();

        // 1) tyngdekraft og gæt på hvor partiklerne ender (alt holdes inden for boksen)
        for i in 0..n {
            self.vel[i] += GRAVITY * DT;
            self.pred[i] = clamp_to_box(self.pos[i] + self.vel[i] * DT, self.size);
        }

        // 2) ordn partiklerne i gitterceller, så naboer kan findes hurtigt
        self.build_grid();

        // 3) resten er tungt og deles mellem trådene
        let t = self.threads.min(n.max(1));
        let barrier = Barrier::new(t);
        let ctx = Ctx {
            n,
            size: self.size,
            rho0: self.rho0,
            dims: self.grid_dims,
            pos: Buf::new(&mut self.pos),
            vel: Buf::new(&mut self.vel),
            pred: Buf::new(&mut self.pred),
            lambda: Buf::new(&mut self.lambda),
            delta: Buf::new(&mut self.delta),
            vel_new: Buf::new(&mut self.vel_new),
            neigh: Buf::new(&mut self.neigh),
            neigh_n: Buf::new(&mut self.neigh_n),
            cell_start: Buf::new(&mut self.cell_start),
            cell_items: Buf::new(&mut self.cell_items),
        };
        std::thread::scope(|s| {
            for tid in 0..t {
                let (ctx, barrier) = (&ctx, &barrier);
                // SAFETY: se `Buf`; `worker` følger reglerne om ejerskab og barrierer
                s.spawn(move || unsafe { worker(ctx, barrier, tid, t) });
            }
        });
    }

    /// Lægger partiklernes indeks i celler af størrelse `H` ("counting sort").
    fn build_grid(&mut self) {
        let dims = self.grid_dims;
        let cells = dims.0 * dims.1 * dims.2;
        self.cell_start.iter_mut().for_each(|c| *c = 0);
        // tæl hvor mange der er i hver celle (+1 forskudt, så prefix-summen giver startpladser)
        for p in &self.pred {
            self.cell_start[cell_of(*p, dims) + 1] += 1;
        }
        for c in 0..cells {
            self.cell_start[c + 1] += self.cell_start[c];
        }
        // læg partiklerne ind; `fill` husker hvor langt hver celle er fyldt
        let mut fill = self.cell_start.clone();
        for (i, p) in self.pred.iter().enumerate() {
            let c = cell_of(*p, dims);
            self.cell_items[fill[c] as usize] = i as u32;
            fill[c] += 1;
        }
    }
}

/// Alt trådene deler, i ét hug (kun rå pegere og små tal, så det kan sendes til trådene).
struct Ctx {
    n: usize,
    size: Vec3,
    rho0: f32,
    dims: (usize, usize, usize),
    pos: Buf<Vec3>,
    vel: Buf<Vec3>,
    pred: Buf<Vec3>,
    lambda: Buf<f32>,
    delta: Buf<Vec3>,
    vel_new: Buf<Vec3>,
    neigh: Buf<u32>,
    neigh_n: Buf<u32>,
    cell_start: Buf<u32>,
    cell_items: Buf<u32>,
}

/// Det hver tråd gør: de partikler `tid` ejer (`lo..hi`) gennem alle faserne.
/// Mellem faserne står en barriere, så alle er færdige, før næste fase læser deres resultater.
unsafe fn worker(c: &Ctx, barrier: &Barrier, tid: usize, threads: usize) {
    unsafe {
        let (lo, hi) = (c.n * tid / threads, c.n * (tid + 1) / threads);

        // fase 1: find naboer (partikler tættere end H) ud fra de gættede positioner
        for i in lo..hi {
            find_neighbors(c, i);
        }
        barrier.wait();

        // fase 2: tryk-iterationerne
        for _ in 0..ITERATIONS {
            // 2a: hvor hårdt skal hver partikel skubbes (lambda)?
            for i in lo..hi {
                c.lambda.set(i, compute_lambda(c, i));
            }
            barrier.wait();
            // 2b: hvor meget skal hver partikel flyttes?
            for i in lo..hi {
                c.delta.set(i, compute_delta(c, i));
            }
            barrier.wait();
            // 2c: flyt dem (og hold dem inden for boksen)
            for i in lo..hi {
                let mut d = c.delta.get(i);
                if d.length_sq() > MAX_STEP * MAX_STEP {
                    d = d.normalized() * MAX_STEP; // kort flytningen ned, men behold retningen
                }
                c.pred.set(i, clamp_to_box(c.pred.get(i) + d, c.size));
            }
            barrier.wait();
        }

        // fase 3: ny hastighed = hvor langt partiklen faktisk kom
        for i in lo..hi {
            c.vel_new.set(i, (c.pred.get(i) - c.pos.get(i)) * (1.0 / DT));
        }
        barrier.wait();

        // fase 4: viskositet (jævn hastigheden ud med naboerne) og gem den nye position
        for i in lo..hi {
            let (pi, vi) = (c.pred.get(i), c.vel_new.get(i));
            let mut dv = Vec3::ZERO;
            for k in 0..c.neigh_n.get(i) as usize {
                let j = c.neigh.get(i * MAX_NEIGH + k) as usize;
                let r2 = (pi - c.pred.get(j)).length_sq();
                if r2 < H2 {
                    dv += (c.vel_new.get(j) - vi) * (poly6(r2) / c.rho0);
                }
            }
            let mut v = vi + dv * VISCOSITY;
            if v.length_sq() > MAX_SPEED * MAX_SPEED {
                v = v.normalized() * MAX_SPEED;
            }
            c.vel.set(i, v);
            c.pos.set(i, pi);
        }
    }
}

/// Fylder partikel `i`s nabolist: alle andre partikler nærmere end `H`.
unsafe fn find_neighbors(c: &Ctx, i: usize) {
    unsafe {
        let p = c.pred.get(i);
        let (cx, cy, cz) = cell_coords(p, c.dims);
        let mut count = 0;
        // kig i cellen og de 26 naboceller omkring den (celler er H store, så det er nok)
        'outer: for z in cz.saturating_sub(1)..=(cz + 1).min(c.dims.2 - 1) {
            for y in cy.saturating_sub(1)..=(cy + 1).min(c.dims.1 - 1) {
                for x in cx.saturating_sub(1)..=(cx + 1).min(c.dims.0 - 1) {
                    let cell = (z * c.dims.1 + y) * c.dims.0 + x;
                    for s in c.cell_start.get(cell)..c.cell_start.get(cell + 1) {
                        let j = c.cell_items.get(s as usize) as usize;
                        if j != i && (p - c.pred.get(j)).length_sq() < H2 {
                            if count == MAX_NEIGH {
                                break 'outer; // fuldt: tag de første
                            }
                            c.neigh.set(i * MAX_NEIGH + count, j as u32);
                            count += 1;
                        }
                    }
                }
            }
        }
        c.neigh_n.set(i, count as u32);
    }
}

/// Trykket for partikel `i`: hvor hårdt skal den (og naboerne) skubbes, for at tætheden
/// bliver som i hvilevand? (negativ = skub fra hinanden)
unsafe fn compute_lambda(c: &Ctx, i: usize) -> f32 {
    unsafe {
        let pi = c.pred.get(i);
        let mut rho = poly6(0.0); // partiklen tæller selv med
        let mut grad_i = Vec3::ZERO; // hvordan tætheden ændres, hvis `i` selv flytter sig
        let mut sum_sq = 0.0; // og hvis hver nabo flytter sig
        for k in 0..c.neigh_n.get(i) as usize {
            let j = c.neigh.get(i * MAX_NEIGH + k) as usize;
            let d = pi - c.pred.get(j);
            let r2 = d.length_sq();
            if r2 >= H2 {
                continue; // har flyttet sig ud af rækkevidde siden naboerne blev fundet
            }
            rho += poly6(r2);
            let g = spiky_grad(d, r2.sqrt()) * (1.0 / c.rho0);
            grad_i += g;
            sum_sq += g.length_sq();
        }
        sum_sq += grad_i.length_sq();
        // C > 0 betyder "for tæt". Er det tyndere end vand (C < 0), gør vi ingenting
        // (vand trækker ikke i sig selv).
        let constraint = (rho / c.rho0 - 1.0).max(0.0);
        -constraint / (sum_sq + EPS_RELAX)
    }
}

/// Hvor meget partikel `i` skal flyttes: summen af skub fra alle naboerne.
unsafe fn compute_delta(c: &Ctx, i: usize) -> Vec3 {
    unsafe {
        let pi = c.pred.get(i);
        let li = c.lambda.get(i);
        let w_dq = poly6(0.04 * H2); // kernen ved 0.2 H, bruges til at normalisere overfladetrykket
        let mut delta = Vec3::ZERO;
        for k in 0..c.neigh_n.get(i) as usize {
            let j = c.neigh.get(i * MAX_NEIGH + k) as usize;
            let d = pi - c.pred.get(j);
            let r2 = d.length_sq();
            if r2 >= H2 {
                continue;
            }
            // kunstigt overfladetryk: hindrer at partikler klumper (st = -k (W/W(dq))^4)
            let ratio = poly6(r2) / w_dq;
            let s_corr = -S_CORR_K * ratio * ratio * ratio * ratio;
            delta += spiky_grad(d, r2.sqrt()) * (li + c.lambda.get(j) + s_corr);
        }
        delta * (1.0 / c.rho0)
    }
}

// ---------------------------------------------------------------- små hjælpefunktioner --
/// Holder et punkt inden for boksen (med lidt afstand til væggene).
fn clamp_to_box(p: Vec3, size: Vec3) -> Vec3 {
    Vec3::new(p.x.clamp(WALL, size.x - WALL), p.y.clamp(WALL, size.y - WALL), p.z.clamp(WALL, size.z - WALL))
}

/// Gitterets koordinater (x, y, z) for et punkt.
fn cell_coords(p: Vec3, dims: (usize, usize, usize)) -> (usize, usize, usize) {
    let f = |v: f32, n: usize| ((v / H).max(0.0) as usize).min(n - 1);
    (f(p.x, dims.0), f(p.y, dims.1), f(p.z, dims.2))
}

/// Gitterets cellenummer for et punkt.
fn cell_of(p: Vec3, dims: (usize, usize, usize)) -> usize {
    let (x, y, z) = cell_coords(p, dims);
    (z * dims.1 + y) * dims.0 + x
}

/// Et "tilfældigt" tal 0..1 ud fra et heltal (så blokken ser ens ud hver gang).
fn hash(n: usize) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// Startpositionerne: en blok vand (højst 0.8 x 0.85 x 0.85 meter) i boksens ene ende, som et
/// gitter af partikler `spacing` fra hinanden. Bruges af både CPU- og GPU-solveren.
pub fn initial_block(size: Vec3, spacing: f32) -> Vec<Vec3> {
    let block = Vec3::new(0.8f32.min(size.x * 0.45), 0.85f32.min(size.y * 0.8), 0.85f32.min(size.z - 0.1));
    let (nx, ny, nz) = ((block.x / spacing) as usize, (block.y / spacing) as usize, (block.z / spacing) as usize);
    let mut pos = Vec::with_capacity(nx * ny * nz);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                // et regelmæssigt gitter med en bitte lille tilfældig rystelse, så
                // partiklerne ikke ligger i perfekte rækker (de ville klistre sammen)
                let jitter = |s: usize| (hash(s) - 0.5) * 0.1 * spacing;
                let id = (k * ny + j) * nx + i;
                let wall = 0.5 * spacing;
                pos.push(Vec3::new(
                    wall + (i as f32 + 0.5) * spacing + jitter(id * 3),
                    wall + (j as f32 + 0.5) * spacing + jitter(id * 3 + 1),
                    wall + (k as f32 + 0.5) * spacing + jitter(id * 3 + 2),
                ));
            }
        }
    }
    pos
}

/// Tætheden i hvilevand: summen af kernen over et ideelt gitter af partikler `SPACING` fra hinanden.
fn rest_density() -> f32 {
    let reach = (H / SPACING).ceil() as i32;
    let mut rho = 0.0;
    for z in -reach..=reach {
        for y in -reach..=reach {
            for x in -reach..=reach {
                let r2 = ((x * x + y * y + z * z) as f32) * SPACING * SPACING;
                if r2 < H2 {
                    rho += poly6(r2); // inkl. partiklen selv (x = y = z = 0)
                }
            }
        }
    }
    rho
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Dam break i to sekunder: ingen NaN, alt inden for boksen, og væsken er stadig næsten
    /// ukomprimerbar (tætheden tæt på hvilevands). Udskriver også hvor hurtigt det går.
    #[test]
    fn dam_break_is_stable() {
        let mut f = Fluid::new(Vec3::new(2.0, 1.2, 1.0));
        let n = f.len();
        assert!(n > 5000, "for få partikler: {n}");

        let t0 = Instant::now();
        for _ in 0..120 {
            f.step();
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 120.0;
        println!("{n} partikler, {} tråde: {ms:.1} ms pr. billede", f.threads);

        let size = f.size;
        for (p, v) in f.pos.iter().zip(&f.vel) {
            assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite(), "NaN i position");
            assert!(v.length().is_finite() && v.length() < 20.0, "vilde hastigheder: {}", v.length());
            assert!(p.x >= 0.0 && p.x <= size.x && p.y >= 0.0 && p.y <= size.y && p.z >= 0.0 && p.z <= size.z);
        }

        // målt tæthed for hver 20. partikel (brute force; det er en test)
        let mut ratios = Vec::new();
        for i in (0..n).step_by(20) {
            let mut rho = poly6(0.0);
            for j in 0..n {
                let r2 = (f.pos[i] - f.pos[j]).length_sq();
                if j != i && r2 < H2 {
                    rho += poly6(r2);
                }
            }
            ratios.push(rho / f.rho0);
        }
        let avg = ratios.iter().sum::<f32>() / ratios.len() as f32;
        let max = ratios.iter().cloned().fold(0.0, f32::max);
        println!("tæthed i forhold til hvile: gennemsnit {avg:.2}, største {max:.2}");
        assert!(avg < 1.15 && max < 1.6, "væsken er for sammenpresset: {avg} / {max}");
    }

    /// Væsken hviler i bunden og forbliver stille (ingen eksplosioner af fejl i trykket).
    #[test]
    fn settles_down() {
        let mut f = Fluid::new(Vec3::new(1.0, 1.0, 1.0));
        for _ in 0..360 {
            f.step();
        }
        let ke = f.vel.iter().map(|v| v.length_sq()).sum::<f32>() / f.len() as f32;
        println!("gennemsnitlig bevægelsesenergi efter 6 s: {ke:.4}");
        assert!(ke < 1.0, "væsken kommer ikke til ro: {ke}");
    }
}
