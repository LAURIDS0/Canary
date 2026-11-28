//! INTRO: selve animationen (platformsuafhængig: den tegner ingenting på skærmen).
//!
//! # Hvad sker der?
//! En pløjet mark i aftensol (gyldent lys, trælinje ved horisonten, solen lavt til højre).
//! Kornet spirer og gror, modner fra grønt til gyldent, og det rasler i kornet. Så brager
//! kanariefuglen op, og en limegrøn CANARY-tekst falder ind over marken. Fuglen lander på
//! teksten, blinker og synger. Efter 5 sekunder venter scenen på ENTER og lever videre:
//! fuglen synger og blinker i ring, vinden blæser i kornet, skyerne driver, og en glans
//! glider over teksten. Tryk ENTER, så letter fuglen og flyver op mod øverste venstre
//! hjørne, mindre og mindre. Bagefter toner hele scenen ud, og canvas er helt tomt.
//!
//! # Filer
//! ```text
//! intro/
//! ├── mod.rs        denne fil: typer og `Intro`, den lille indgang som vinduet bruger
//! ├── settings.rs   tidslinje, gittergrænser og farver (ret tempo og udseende her)
//! ├── helpers.rs    matematik, tilfældighed, lys og himmelfarver
//! ├── bird.rs       fuglens pixel-art og stillinger + flyveruter
//! ├── scene.rs      opbygning af landskabet (`layout`) og tegning af ét billede (`render`)
//! └── layers.rs     de enkelte lag: himmel, mark, tekst, fugl og effekter
//! ```
//!
//! # Sådan bruges den
//! Vinduet (`crate::window`) kalder `Intro::frame(kolonner, rækker, t, t_exit)` ca. 30 gange
//! i sekundet og får et gitter af [`Cell`]s tilbage, som det tegner. `t` er sekunder siden
//! start, og `t_exit` er tidspunktet, ENTER blev trykket (hvis det er sket).

mod bird;
mod helpers;
mod layers;
mod scene;
mod settings;

use std::collections::HashMap;

use self::bird::build_bird_poses;
use self::helpers::smooth;
use self::scene::{blank_frame, fade_to_blank, Scene};
use self::settings::{EXIT_DUR, FADE_DUR};

pub use self::settings::{enter_allowed, finished, FPS, MAX_COLS, MAX_ROWS, MIN_COLS, MIN_ROWS, TARGET_COLS};

// ====================================================================== TYPER ==
/// En farve `[rød, grøn, blå]`, hver 0..255.
pub type Rgb = [i32; 3];
/// Pixel-billede af fuglen: `None` = gennemsigtig.
type Grid = Vec<Vec<Option<Rgb>>>;
/// En tegnecelle: (tegn, forgrundsfarve, baggrundsfarve). Et billede er et gitter af dem.
pub type Cell = (char, Rgb, Rgb);
/// Et tegn lagt oven på pixels: (tegn, farve, evt. egen baggrund). `None` som baggrund
/// betyder "brug pixelfarven nedenunder".
type Over = Option<(char, Rgb, Option<Rgb>)>;
/// Et punkt (x, y). x = kolonne, y = pixelrække (to pr. tegnrække).
type Pt = (f64, f64);

/// Øverste halvdel = forgrund, nederste halvdel = baggrund. Himmel og jord er lavet af
/// dette tegn, så hver celle bliver to pixels over hinanden.
pub const HALF: char = '▀';
pub const FULL: char = '█';

// ====================================================================== INTRO ==
/// Hele introen. Husker landskabet og bygger det igen, når gitterets størrelse ændres.
pub struct Intro {
    /// Fuglens stillinger, bygget én gang.
    poses: HashMap<&'static str, Grid>,
    /// Landskabet (None før første billede).
    scene: Option<Scene>,
    /// Gitterstørrelsen landskabet blev bygget til.
    size: (i32, i32),
}

impl Intro {
    pub fn new() -> Intro {
        Intro { poses: build_bird_poses(), scene: None, size: (0, 0) }
    }

    /// Tegner ét billede som et gitter af `rows` rækker med `cols` celler. Virker for alle
    /// gitterstørrelser (er de under minimum, rundes de op til `MIN_COLS x MIN_ROWS`).
    ///
    /// * `t`      - sekunder siden introen startede.
    /// * `t_exit` - tidspunktet hvor der blev trykket ENTER (None = endnu ikke).
    pub fn frame(&mut self, cols: i32, rows: i32, t: f64, t_exit: Option<f64>) -> Vec<Vec<Cell>> {
        let (cols, rows) = (cols.max(MIN_COLS), rows.max(MIN_ROWS));

        // sekunder siden fuglen forsvandt (negativ = den er der endnu, eller ENTER er ikke
        // trykket). Når den er væk, toner scenen ud til et tomt canvas.
        let gone = t_exit.map_or(-1.0, |te| t - te - EXIT_DUR);
        if gone >= FADE_DUR {
            return blank_frame(cols, rows); // helt tomt: ingen grund til at tegne scenen
        }

        // byg landskabet igen, hvis gitterets størrelse er ændret siden sidst
        if self.scene.is_none() || (cols, rows) != self.size {
            self.size = (cols, rows);
            self.scene = Some(Scene::layout(&self.poses, cols, rows));
        }
        let mut frame = self.scene.as_ref().unwrap().render(t, t_exit);
        if gone > 0.0 {
            fade_to_blank(&mut frame, smooth(gone / FADE_DUR));
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::settings::*;
    use super::*;

    /// Tegner billeder gennem hele forløbet i mange gitterstørrelser (også meget høje, brede
    /// og små), så indeksfejl ville gå i panik her.
    #[test]
    fn renders_whole_timeline_in_all_sizes() {
        let sizes = [
            (MIN_COLS, MIN_ROWS), // mindste gitter
            (MIN_COLS, MAX_ROWS), // højt og smalt
            (MAX_COLS, MIN_ROWS), // lavt og bredt
            (MAX_COLS, MAX_ROWS), // største gitter
            (120, 40),
            (97, 31), // skæve tal
        ];
        for (w, h) in sizes {
            let mut intro = Intro::new();
            // hele introen, ventetiden, og med en ENTER-flugt trykket midt i ventetiden
            for i in 0..=200 {
                let t = T_END * 2.0 * i as f64 / 200.0;
                for te in [None, Some(T_END + 0.4)] {
                    let out = intro.frame(w, h, t, te);
                    assert_eq!((out.len(), out[0].len()), (h as usize, w as usize));
                }
            }
            // selve flugten og udtoningen, i små skridt
            let te = T_END + 0.4;
            for i in 0..=80 {
                intro.frame(w, h, te + (EXIT_DUR + FADE_DUR + 0.2) * i as f64 / 80.0, Some(te));
            }
        }
    }

    /// Efter outroen er canvas helt tomt, og et for lille gitter rundes op i stedet for at crashe.
    #[test]
    fn blank_after_outro() {
        let mut intro = Intro::new();
        let te = T_END + 0.4;
        let late = intro.frame(100, 30, te + EXIT_DUR + FADE_DUR + 1.0, Some(te));
        assert!(late.iter().flatten().all(|&c| c == (' ', BLANK, BLANK)));
        // før ENTER er scenen aldrig tom
        let before = intro.frame(100, 30, T_END, None);
        assert!(before.iter().flatten().any(|&c| c != (' ', BLANK, BLANK)));
        // et mikroskopisk gitter bliver til minimumsgitteret
        let tiny = intro.frame(5, 5, 1.0, None);
        assert_eq!((tiny.len(), tiny[0].len()), (MIN_ROWS as usize, MIN_COLS as usize));
    }
}
