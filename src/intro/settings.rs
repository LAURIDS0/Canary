//! INDSTILLINGER: alt du vil rette for at ændre tempo og udseende, samlet ét sted.
//!
//! 1. TIDSLINJE  - hvornår sker hvad (sekunder fra start)
//! 2. GITTER     - hvor stort/småt billedet må være
//! 3. FARVER     - alle paletter (himmel, jord, korn, tekst, fugl)
//!
//! Tidslinjen ser sådan ud:
//! ```text
//!  0s          2.1     2.8  3.0         4.0      5.0 ........ ENTER ........ +1.4s +0.6s
//!  |---grow----|-ripe--|bird|----text---|land    |  venter (synger, blinker)  |outro|fade| tomt
//! ```

use super::Rgb;

// ================================================================ 1. TIDSLINJE ==

/// Billeder pr. sekund. Højere = blødere, men mere tegnearbejde for computeren.
pub const FPS: f64 = 30.0;
/// Introen er HELT færdig her (må ikke blive over 5.0). Herefter står scenen og venter på
/// ENTER, mens fuglen blinker og synger i ring.
pub(super) const T_END: f64 = 5.0;

/// Kornet spirer og gror i dette tidsrum.
pub(super) const T_GROW0: f64 = 0.45;
pub(super) const T_GROW1: f64 = 2.10;
/// Kornet modner fra grønt til gyldent.
pub(super) const T_RIPE0: f64 = 1.70;
pub(super) const T_RIPE1: f64 = 2.80;
/// Det begynder at rasle i kornet, lige før fuglen kommer op.
pub(super) const T_RUSTLE: f64 = 2.15;
/// Fuglen letter fra marken.
pub(super) const T_BIRD: f64 = 2.55;
/// Hvor længe flyveturen op til teksten varer.
pub(super) const FLIGHT: f64 = 1.45;
/// Fuglen lander på teksten.
pub(super) const T_LAND: f64 = T_BIRD + FLIGHT;
/// CANARY begynder at falde ind (hvert bogstav falder `LETTER_GAP` efter det forrige).
pub(super) const T_TEXT: f64 = 2.85;
pub(super) const LETTER_GAP: f64 = 0.08;
pub(super) const LETTER_FALL: f64 = 0.70;

// ---- mens scenen venter på ENTER (gentages i ring) ----------------------
/// Fuglen begynder at synge så mange sekunder efter landingen, og sangen gentages hver
/// `SONG_PERIOD` sekunder (første del af perioden synger den, resten af tiden blinker den).
pub(super) const SONG_START: f64 = 0.3;
pub(super) const SONG_PERIOD: f64 = 2.4;
/// Glansen over teksten glider igennem hver `SHINE_PERIOD` sekunder.
pub(super) const SHINE_PERIOD: f64 = 3.0;

// ---- ENTER: fuglen flyver væk, og scenen toner ud til et tomt canvas ------
/// Tidligst så lang tid efter landingen tæller ENTER.
pub(super) const ENTER_AFTER: f64 = 0.3;
/// Hvor længe fuglen flyver op mod øverste venstre hjørne og bliver mindre og mindre.
pub(super) const EXIT_DUR: f64 = 1.4;
/// Efter fuglen er væk, toner hele scenen ud til `BLANK` på så lang tid.
pub(super) const FADE_DUR: f64 = 0.6;

/// Solens højde over horisonten ved start og slut (0 = nede, 1 = højt på himlen).
/// Lavt = gyldent aftenlys som på billedet.
pub(super) const SUN_START: f64 = 0.14;
pub(super) const SUN_END: f64 = 0.26;

// Compile-tids-tjek, så ingen retter tidslinjen forkert.
const _: () = assert!(T_END <= 5.0);
const _: () = assert!(T_LAND + 0.5 < T_END, "fuglen skal nå at sidde lidt før slut");
const _: () = assert!(T_TEXT + 5.0 * LETTER_GAP + LETTER_FALL <= T_LAND + 0.1);

/// Er hele forløbet slut (fuglen er væk, og scenen er toner ud til et tomt canvas)?
pub fn finished(t: f64, t_exit: Option<f64>) -> bool {
    t_exit.is_some_and(|te| t > te + EXIT_DUR + FADE_DUR)
}

/// Kan ENTER tælle nu? (Tidligst lidt efter fuglen er landet.)
pub fn enter_allowed(t: f64) -> bool {
    t >= T_LAND + ENTER_AFTER
}

// ================================================================== 2. GITTER ==
// Billedet er et gitter af celler. Vinduet vælger gitterets størrelse ud fra vinduets
// størrelse, men altid inden for disse grænser. Dermed virker animationen i alle
// vinduesstørrelser: små vinduer får små celler, og meget høje eller brede vinduer får
// strakte celler i stedet for et gitter, der er for stort til at tegne hurtigt.

/// Mindste gitter (kolonner x rækker). Under det kan scenen ikke bygges.
pub const MIN_COLS: i32 = 60;
pub const MIN_ROWS: i32 = 22;
/// Største gitter. Større vinduer får større celler.
pub const MAX_COLS: i32 = 240;
pub const MAX_ROWS: i32 = 80;
/// Så mange kolonner vil vi helst have, når vinduet er pænt stort (bestemmer cellestørrelsen).
pub const TARGET_COLS: i32 = 140;

// ================================================================== 3. FARVER ==
// Alle farver er `[rød, grøn, blå]` med værdier 0..255.

/// Det tomme canvas efter outroen. Skift farven her, hvis du vil have en anden baggrund.
pub const BLANK: Rgb = [0, 0, 0];

// ---- himmel -------------------------------------------------------------
/// (solhøjde, farve i toppen, farve ved horisonten). Der blandes mellem rækkerne.
pub(super) const SKY: [(f64, Rgb, Rgb); 4] = [
    (0.10, [22, 30, 76], [196, 104, 92]),
    (0.18, [46, 74, 146], [255, 168, 96]),
    (0.32, [64, 122, 206], [248, 214, 170]),
    (1.00, [38, 116, 226], [142, 196, 246]),
];
/// Skyer: lys overside og mørk underside (varm, ligesom på billedet).
pub(super) const CLOUD_HI: Rgb = [255, 214, 172];
pub(super) const CLOUD_LO: Rgb = [142, 122, 152];
/// Trælinjen ved horisonten: løv og "kantlys" fra solen.
pub(super) const TREE: Rgb = [26, 36, 20];
pub(super) const TREE_RIM: Rgb = [120, 98, 44];

// ---- jord og korn -------------------------------------------------------
/// Jordens farve langt væk og tæt på.
pub(super) const SOIL_FAR: Rgb = [150, 112, 78];
pub(super) const SOIL_NEAR: Rgb = [96, 60, 34];
/// Kornstrå: (grøn, gylden). Strå, aks og avner har hver deres par.
pub(super) const STALK: (Rgb, Rgb) = ([70, 150, 44], [206, 140, 36]);
pub(super) const HEAD: (Rgb, Rgb) = ([128, 204, 64], [255, 212, 84]);
pub(super) const AWN: (Rgb, Rgb) = ([176, 228, 124], [255, 236, 168]);
pub(super) const SPROUT: Rgb = [112, 196, 72];
/// Kornmarken set på afstand: grøn og gylden, langt væk og tæt på.
pub(super) const CAN_G_FAR: Rgb = [104, 156, 72];
pub(super) const CAN_G_NEAR: Rgb = [38, 88, 26];
pub(super) const CAN_Y_FAR: Rgb = [214, 170, 96];
pub(super) const CAN_Y_NEAR: Rgb = [150, 94, 22];
pub(super) const WHITE: Rgb = [255, 255, 255];
pub(super) const BLACK: Rgb = [0, 0, 0];

// ---- tekst --------------------------------------------------------------
pub(super) const TEXT_TOP: Rgb = [196, 255, 72]; // limegrøn som logoet: lys foroven ...
pub(super) const TEXT_BOT: Rgb = [84, 196, 14]; // ... mørkere forneden
pub(super) const TEXT_SHADOW: Rgb = [24, 98, 10]; // skyggekanten (╗ ╝ ═ ║ ...)
pub(super) const TEXT_GLINT: Rgb = [250, 255, 220]; // glans der glider hen over teksten

/// Fuglens palet: ét bogstav i `BIRD_ART` (se bird.rs) = én farve.
pub(super) fn bird_color(c: u8) -> Option<Rgb> {
    Some(match c {
        b'K' => [22, 40, 6],     // kontur
        b'D' => [48, 102, 4],    // mørkegrøn
        b'd' => [85, 160, 6],    // grøn
        b'G' => [130, 221, 8],   // lysegrøn (hovedfarve)
        b'L' => [168, 236, 80],  // lys
        b'W' => [222, 252, 178], // lyseste (bryst, vingekant)
        b'O' => [255, 160, 45],  // næb
        b'o' => [170, 82, 3],    // næb, skygge
        b'Y' => [255, 214, 130], // næbspids
        b'P' => [255, 88, 148],  // lyserød kind
        b'E' => [20, 12, 18],    // øje
        b'e' => [238, 238, 244], // øjets glimt
        b'R' => [180, 68, 98],   // ben
        b'r' => [105, 42, 56],   // ben, skygge / åbent næb
        b'T' => [205, 165, 105], // kviste
        b't' => [115, 92, 58],   // kviste, skygge
        _ => return None,        // alt andet (.) er gennemsigtigt
    })
}
