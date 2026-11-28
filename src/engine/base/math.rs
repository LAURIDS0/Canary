//! MATEMATIK til 3D: vektorer og 4x4-matricer.
//!
//! Kun det motoren har brug for lige nu. Matricer ligger i "column-major" rækkefølge, som
//! OpenGL forventer: element (række r, kolonne c) ligger på plads `c * 4 + r`.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// En 3D-vektor (eller et punkt).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    /// Samme retning, længde 1 (nulvektoren giver nulvektoren).
    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l > 1e-12 { self * (1.0 / l) } else { Vec3::ZERO }
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Vec3) {
        *self = *self + o;
    }
}

/// En 4x4-matrix (column-major, klar til at sende til OpenGL).
#[derive(Clone, Copy, Debug)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    /// Perspektiv-projektion: `fov_y` er synsvinklen lodret (radianer), `aspect` er bredde/højde.
    /// Alt mellem `near` og `far` foran kameraet kommer med.
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fov_y * 0.5).tan();
        let mut m = [0.0; 16];
        m[0] = f / aspect;
        m[5] = f;
        m[10] = (far + near) / (near - far);
        m[11] = -1.0; // gør w til afstanden foran kameraet (perspektiv-divisionen)
        m[14] = 2.0 * far * near / (near - far);
        Mat4(m)
    }

    /// Kamera-matrix: kameraet står i `eye` og kigger på `target`; `up` er "op".
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
        let f = (target - eye).normalized(); // fremad
        let s = f.cross(up).normalized(); // højre
        let u = s.cross(f); // op (rettet til, så de tre står vinkelret)
        let mut m = [0.0; 16];
        m[0] = s.x;
        m[4] = s.y;
        m[8] = s.z;
        m[1] = u.x;
        m[5] = u.y;
        m[9] = u.z;
        m[2] = -f.x;
        m[6] = -f.y;
        m[10] = -f.z;
        m[12] = -s.dot(eye); // flyt verden, så kameraet står i origo
        m[13] = -u.dot(eye);
        m[14] = f.dot(eye);
        m[15] = 1.0;
        Mat4(m)
    }

    /// `self * o`: først `o`, så `self` (som i den sædvanlige matrix-notation).
    pub fn mul(&self, o: &Mat4) -> Mat4 {
        let (a, b) = (&self.0, &o.0);
        let mut r = [0.0; 16];
        for c in 0..4 {
            for row in 0..4 {
                r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
            }
        }
        Mat4(r)
    }

    /// Den modsatte drejning af en kamera-matrix (kun rotationen, ingen flytning): omregner
    /// en retning set fra kameraet til en retning i verden. (For en ren rotation er den
    /// inverse bare den transponerede.)
    pub fn rotation_inverse(&self) -> Mat4 {
        let m = &self.0;
        let mut r = [0.0; 16];
        for c in 0..3 {
            for row in 0..3 {
                r[c * 4 + row] = m[row * 4 + c]; // byt række og kolonne
            }
        }
        r[15] = 1.0;
        Mat4(r)
    }

    /// Drejer en retning (ignorerer flytning). Bruges til at omregne lysets retning.
    pub fn transform_dir(&self, v: Vec3) -> Vec3 {
        let m = &self.0;
        Vec3::new(
            m[0] * v.x + m[4] * v.y + m[8] * v.z,
            m[1] * v.x + m[5] * v.y + m[9] * v.z,
            m[2] * v.x + m[6] * v.y + m[10] * v.z,
        )
    }
}
