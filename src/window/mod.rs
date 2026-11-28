//! VINDUET: et helt almindeligt Windows-vindue med logoet som ikon, lavet direkte med Win32
//! (ingen eksterne crates). Det bruges af begge programmer, og `Mode` afgør hvad der vises:
//!
//! * `Mode::Canary` (programmet `canary`): introen (`intro/`) spilles, og bagefter starter
//!   verdenen (`world/`), hvor man går rundt og bygger med sten, jord, sand osv.
//! * `Mode::Sim` (programmet `canary-sim`): 3D-motoren (`engine/`) starter med det samme, med
//!   væskerne og kornene.
//!
//! # Filer
//! ```text
//! window/
//! ├── mod.rs      denne fil: opretter vinduet, tager imod tastetryk og driver animationen
//!                 (+ `Icons`, der gør src/icons/logo.png til vinduets ikon)
//! ├── win32.rs    de Windows-funktioner og -strukturer vi bruger
//! └── canvas.rs   bagbuffer, tegning af celler som pixels, og tegn-masker
//! ```
//!
//! # Sådan hænger det sammen
//! Vinduet beder Windows om en `WM_TIMER`-besked ca. hver 10. millisekund. Hver gang
//! kaldes `App::tick`, som (hvis der er gået nok tid) tegner næste billede:
//!   * i `Canary`: `Intro` giver et billede, som `Canvas` tegner og viser
//!   * i `Sim`: `Engine` simulerer og tegner 3D med OpenGL direkte i vinduet
//! Fordi det er en timer og ikke en løkke, bliver animationen ved at køre, mens man
//! trækker i kanten af vinduet, og billedet tilpasser sig live.
//!
//! I `Canary`: tast ENTER, når fuglen er landet, så flyver den væk, og verdenen starter (styring: se
//! `world/mod.rs`). I `Sim`: R genindlæser simulationerne, F skifter verden, og E viser partiklerne (se `engine/`).
//! Esc / Q lukker vinduet i begge.

mod canvas;
mod win32;

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use self::canvas::Canvas;
use self::win32::*;
use crate::engine::Engine;
use crate::intro::{enter_allowed, finished, Intro, FPS};
use crate::world::{Input, World};

/// Hvad vinduet viser: introen (programmet `canary`) eller simulationerne (programmet `canary-sim`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Canary,
    Sim,
}

impl Mode {
    /// Vinduets titel (motoren skifter den selv, mens den kører).
    fn title(self) -> &'static str {
        match self {
            Mode::Canary => "Canary",
            Mode::Sim => "Canary Sim",
        }
    }
}

/// Overskriften på fejl-dialogerne.
const ERROR_TITLE: &str = "Canary";
/// Navnet på vores vinduesklasse (skal bare være unikt i programmet).
const CLASS_NAME: &str = "CanaryWindow";
/// Logoet er bagt ind i programmet, så det ikke skal ligge ved siden af .exe-filen.
const LOGO_PNG: &[u8] = include_bytes!("../icons/logo.png");
/// Vinduet fylder så stor en del af skærmen, når det åbnes (i procent).
const START_SIZE_PERCENT: i32 = 75;
/// Id for vores timer (vi har kun én).
const TIMER_ID: usize = 1;
/// Timeren tikker så ofte (millisekunder). Windows runder til sin egen timer-opløsning.
const TIMER_MS: u32 = 10;
/// Billeder i sekundet i 3D-motoren (introen bruger `FPS` fra intro/settings.rs).
const ENGINE_FPS: f64 = 60.0;

// ===================================================================== APP ==
/// Alt der skal huskes mellem to billeder.
struct App {
    mode: Mode,
    hwnd: Handle,
    canvas: Canvas,
    intro: Intro,
    /// 3D-motoren. Findes kun i `Mode::Sim`.
    engine: Option<Engine>,
    /// Verdenen man går rundt i. Findes kun i `Mode::Canary`, efter introen.
    world: Option<World>,
    /// Sat, hvis verdenen ikke kunne starte (så vi ikke prøver igen og igen).
    world_failed: bool,
    /// Et materiale valgt med tasterne 1-5, som verdenen ikke har fået endnu.
    pending_select: Option<usize>,
    /// E blev trykket siden sidste billede (tag fat i trillebøren / slip den).
    pending_interact: bool,
    /// Er musen sat til midten af vinduet, så bevægelsen siden sidst kan måles?
    mouse_primed: bool,
    /// Hvornår introen startede (til at finde `t`, sekunder siden start).
    start: Instant,
    /// Hvornår sidste billede blev tegnet (til at holde 30 billeder i sekundet).
    last_draw: Instant,
    /// Hvornår ENTER blev trykket (None = endnu ikke).
    t_exit: Option<f64>,
}

impl App {
    /// Kaldes af timeren. Tegner et nyt billede, hvis der er gået nok tid siden sidst.
    fn tick(&mut self) {
        // timeren tikker oftere end vi vil tegne: spring over, hvis det er for tidligt
        let fps = if self.engine.is_some() || self.world.is_some() { ENGINE_FPS } else { FPS };
        let min_gap = Duration::from_secs_f64(0.9 / fps);
        if self.last_draw.elapsed() >= min_gap {
            self.draw();
        }
    }

    /// Tegner et billede nu, og viser det i vinduet.
    fn draw(&mut self) {
        let dt = self.last_draw.elapsed().as_secs_f32().min(0.05); // sekunder siden sidste billede
        self.last_draw = Instant::now();
        // verdenen man går rundt i har overtaget vinduet
        if self.world.is_some() {
            let input = self.read_input();
            let mut r = Rect::default();
            unsafe { GetClientRect(self.hwnd, &mut r) };
            let result = self.world.as_mut().map(|w| w.frame(r.right - r.left, r.bottom - r.top, dt, &input));
            match result {
                Some(Ok(Some(title))) => unsafe {
                    SetWindowTextW(self.hwnd, wide(&title).as_ptr());
                },
                Some(Err(message)) => {
                    self.world = None;
                    self.world_failed = true;
                    unsafe { ShowCursor(1) };
                    show_error(&message);
                }
                _ => {}
            }
            return;
        }
        // 3D-motoren har overtaget vinduet: den simulerer og tegner selv
        if let Some(engine) = self.engine.as_mut() {
            let mut r = Rect::default();
            unsafe { GetClientRect(self.hwnd, &mut r) };
            match engine.frame(r.right - r.left, r.bottom - r.top) {
                Ok(Some(title)) => unsafe {
                    SetWindowTextW(self.hwnd, wide(&title).as_ptr());
                },
                Ok(None) => {}
                // grafikkortet kunne ikke det motoren bad om
                Err(message) => self.engine_failed(&message),
            }
            return;
        }
        let t = self.start.elapsed().as_secs_f64();
        // `sync` tilpasser bagbufferen til vinduets størrelse og giver gitterets størrelse
        // (eller None, mens vinduet er minimeret)
        if let Some((cols, rows)) = self.canvas.sync() {
            let frame = self.intro.frame(cols, rows, t, self.t_exit);
            self.canvas.draw(&frame);
            self.canvas.present();
        }
        // introen er færdig (og canvas er tomt): gå ind i verdenen
        if self.mode == Mode::Canary && !self.world_failed && finished(t, self.t_exit) {
            self.start_world();
        }
    }

    /// Starter verdenen i vinduet. Går noget galt (f.eks. for gammel grafikdriver), vises en
    /// fejlbesked, og vinduet bliver stående med det tomme canvas.
    fn start_world(&mut self) {
        // OpenGL tegner i vinduets egen tegnekontekst (vinduesklassen har CS_OWNDC)
        let dc = unsafe { GetDC(self.hwnd) };
        match World::new(dc) {
            Ok(world) => {
                self.world = Some(world);
                self.mouse_primed = false;
                unsafe { ShowCursor(0) }; // musen styrer blikket, så markøren skjules
            }
            Err(message) => {
                self.world_failed = true;
                show_error(&message);
            }
        }
    }

    /// Samler hvad spilleren gør: taster og museknapper aflæses direkte, og musens bevægelse
    /// måles ved at sætte den tilbage til midten af vinduet hvert billede. Kun når vinduet er aktivt.
    fn read_input(&mut self) -> Input {
        let mut input = Input { select: self.pending_select.take(), interact: std::mem::take(&mut self.pending_interact), ..Input::default() };
        if unsafe { GetForegroundWindow() } != self.hwnd {
            self.mouse_primed = false; // musen er et andet sted: mål ikke bevægelse af den
            return input;
        }
        let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
        input.forward = down(VK_W) as i32 as f32 - down(VK_S) as i32 as f32;
        input.strafe = down(VK_D) as i32 as f32 - down(VK_A) as i32 as f32;
        input.jump = down(VK_SPACE);
        input.sprint = down(VK_SHIFT);
        input.dig = down(VK_LBUTTON);
        input.place = down(VK_RBUTTON);
        // musen: hvor langt er den flyttet fra vinduets midte? Sæt den så tilbage dertil.
        unsafe {
            let mut r = Rect::default();
            GetClientRect(self.hwnd, &mut r);
            let mut centre = Point { x: r.right / 2, y: r.bottom / 2 };
            ClientToScreen(self.hwnd, &mut centre);
            let mut p = Point::default();
            GetCursorPos(&mut p);
            if self.mouse_primed {
                input.look = ((p.x - centre.x) as f32, (p.y - centre.y) as f32);
            }
            SetCursorPos(centre.x, centre.y);
            self.mouse_primed = true;
        }
        input
    }

    /// Starter 3D-motoren i vinduet (bruges af `Mode::Sim`).
    fn start_engine(&mut self) {
        // OpenGL tegner i vinduets egen tegnekontekst (vinduesklassen har CS_OWNDC)
        let dc = unsafe { GetDC(self.hwnd) };
        match Engine::new(dc) {
            Ok(engine) => self.engine = Some(engine),
            Err(message) => self.engine_failed(&message),
        }
    }

    /// Motoren kunne ikke starte eller køre (f.eks. for gammel grafikdriver): vis fejlen, og luk
    /// vinduet, for uden motor er der intet at vise i simulations-programmet.
    fn engine_failed(&mut self, message: &str) {
        self.engine = None;
        show_error(message);
        unsafe { DestroyWindow(self.hwnd) };
    }

    /// ENTER er trykket: send fuglen afsted (hvis den er landet, og ikke allerede afsted).
    fn press_enter(&mut self) {
        let t = self.start.elapsed().as_secs_f64();
        if self.t_exit.is_none() && enter_allowed(t) {
            self.t_exit = Some(t);
        }
    }
}

thread_local! {
    /// Programmets tilstand. Windows kalder `wnd_proc` uden at give os noget med, så
    /// tilstanden ligger her, hvor `wnd_proc` kan finde den.
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Kører `f` på programmets tilstand, hvis den findes og ikke allerede er i brug.
fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        // `try_borrow_mut`: skulle Windows kalde os midt i en tegning, så spring over
        if let Ok(mut app) = cell.try_borrow_mut() {
            if let Some(app) = app.as_mut() {
                f(app);
            }
        }
    });
}

// ================================================================= VINDUET ==
/// Windows kalder denne med alle beskeder til vinduet. Vi tager kun de få vi bryder os om.
extern "system" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        // timeren tikker: tegn næste billede
        WM_TIMER => {
            with_app(|app| app.tick());
            0
        }
        // størrelsen ændres (brugeren trækker i kanten): tegn med det samme i den nye størrelse,
        // så billedet følger med uden at hakke
        WM_SIZE => {
            with_app(|app| app.draw());
            0
        }
        WM_KEYDOWN => {
            match wparam {
                VK_RETURN => with_app(|app| app.press_enter()),
                VK_R => with_app(|app| app.engine.iter_mut().for_each(|e| e.restart())),
                // E viser partiklerne (og skjuler dem igen), F skifter verden
                VK_E => with_app(|app| {
                    app.pending_interact = true;
                    app.engine.iter_mut().for_each(|e| e.toggle_particles())
                }),
                VK_F => with_app(|app| app.engine.iter_mut().for_each(|e| e.toggle_world())),
                // Tab skifter også verden; 1 og 2 vælger direkte
                VK_TAB => with_app(|app| app.engine.iter_mut().for_each(|e| e.toggle_world())),
                // 1-5: vælg materiale i verdenen (og i simulationerne vælger 1 og 2 verden)
                0x31..=0x35 => with_app(|app| {
                    let digit = wparam - 0x31;
                    app.pending_select = Some(digit);
                    if digit < 2 {
                        app.engine.iter_mut().for_each(|e| e.set_world(digit));
                    }
                }),
                VK_ESCAPE | VK_Q => unsafe {
                    DestroyWindow(hwnd);
                },
                _ => {}
            }
            0
        }
        // musen styrer 3D-kameraet: træk for at dreje, hjulet zoomer
        WM_LBUTTONDOWN => {
            // `lparam` rummer musens x (nederste 16 bit) og y (øverste 16 bit)
            let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
            with_app(|app| {
                if let Some(e) = app.engine.as_mut() {
                    e.mouse_down(x, y);
                    unsafe { SetCapture(hwnd) }; // følg musen, også hvis den forlader vinduet
                }
            });
            0
        }
        WM_LBUTTONUP => {
            with_app(|app| app.engine.iter_mut().for_each(|e| e.mouse_up()));
            unsafe { ReleaseCapture() };
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
            with_app(|app| app.engine.iter_mut().for_each(|e| e.mouse_move(x, y)));
            0
        }
        WM_MOUSEWHEEL => {
            // hjulets udslag ligger i øverste 16 bit af `wparam`; 120 = ét klik
            let notches = (wparam >> 16) as i16 as f32 / 120.0;
            with_app(|app| app.engine.iter_mut().for_each(|e| e.wheel(notches)));
            0
        }
        // Vi tegner selv hele vinduet: ingen baggrundsfarve (ellers flimrer det) ...
        WM_ERASEBKGND => 1,
        // ... og når Windows beder om en gentegning (f.eks. efter et andet vindue har dækket
        // os), viser vi bare bagbufferen igen.
        WM_PAINT => {
            // (under 3D tegner motoren selv hvert billede; at blitte bagbufferen ville flimre)
            with_app(|app| {
                if app.engine.is_none() && app.world.is_none() {
                    app.canvas.present();
                }
            });
            unsafe { ValidateRect(hwnd, null()) };
            0
        }
        // Vinduet er lukket: stop timeren og afslut beskedløkken.
        WM_DESTROY => {
            // musemarkøren er skjult i verdenen: vis den igen
            with_app(|app| {
                if app.world.is_some() {
                    unsafe { ShowCursor(1) };
                }
            });
            unsafe {
                KillTimer(hwnd, TIMER_ID);
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Åbner vinduet i den givne tilstand og kører, til det lukkes. Returnerer så.
pub fn run(mode: Mode) -> Result<(), String> {
    unsafe {
        SetProcessDPIAware(); // ellers sløres vinduet på skærme med skalering
        timeBeginPeriod(1); // gør Windows' timere præcise, så billederne kommer jævnt
    }
    let result = open_and_run(mode);
    unsafe { timeEndPeriod(1) };
    result
}

/// Viser en fejlbesked i en dialogboks (programmet har ingen konsol at skrive til).
pub fn show_error(message: &str) {
    unsafe { MessageBoxW(0, wide(message).as_ptr(), wide(ERROR_TITLE).as_ptr(), MB_ICONERROR) };
}

fn open_and_run(mode: Mode) -> Result<(), String> {
    let (class, title) = (wide(CLASS_NAME), wide(mode.title()));
    let icons = Icons::load(LOGO_PNG); // None = standardikon, ikke en fejl

    unsafe {
        let instance = GetModuleHandleW(null());

        // 1) vinduesklassen: ikon, pil som markør, og ingen baggrund
        let class_def = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            style: CS_OWNDC, // vinduet beholder sin egen tegnekontekst (OpenGL kræver det)
            lpfn_wnd_proc: Some(wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: instance,
            h_icon: icons.as_ref().map_or(0, |i| i.big),
            h_cursor: LoadCursorW(0, IDC_ARROW),
            hbr_background: 0,
            lpsz_menu_name: null(),
            lpsz_class_name: class.as_ptr(),
            h_icon_sm: icons.as_ref().map_or(0, |i| i.small),
        };
        if RegisterClassExW(&class_def) == 0 {
            return Err("Kunne ikke registrere vinduesklassen.".into());
        }

        // 2) selve vinduet: en del af skærmen, midt på skærmen, med titel og knapper
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let mut frame = Rect { left: 0, top: 0, right: sw * START_SIZE_PERCENT / 100, bottom: sh * START_SIZE_PERCENT / 100 };
        AdjustWindowRect(&mut frame, WS_OVERLAPPEDWINDOW, 0); // klientområde -> hele vinduet
        let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            ((sw - w) / 2).max(0),
            ((sh - h) / 2).max(0),
            w,
            h,
            0,
            0,
            instance,
            null_mut(),
        );
        if hwnd == 0 {
            return Err(format!("Kunne ikke åbne vinduet ({}).", mode.title()));
        }

        // 3) programmets tilstand lægges klar, FØR vinduet vises og timeren starter
        let now = Instant::now();
        APP.with(|cell| {
            *cell.borrow_mut() = Some(App {
                mode,
                hwnd,
                canvas: Canvas::new(hwnd),
                intro: Intro::new(),
                engine: None,
                world: None,
                world_failed: false,
                pending_select: None,
                pending_interact: false,
                mouse_primed: false,
                start: now,
                last_draw: now,
                t_exit: None,
            });
        });
        ShowWindow(hwnd, SW_SHOW);
        // simulations-programmet starter motoren med det samme (ingen intro)
        if mode == Mode::Sim {
            with_app(|app| app.start_engine());
        }
        SetTimer(hwnd, TIMER_ID, TIMER_MS, 0);

        // 4) beskedløkken: Windows leverer tastetryk, timer-tik og "luk vinduet" hertil.
        //    `GetMessageW` venter, til der er en besked, og giver 0 ved WM_QUIT.
        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // 5) ryd op: tilstanden (bagbuffer osv.) og ikonerne
        APP.with(|cell| cell.borrow_mut().take());
        if let Some(i) = &icons {
            i.destroy();
        }
    }
    Ok(())
}

// ==================================================================== IKON ==
/// Vinduets to ikoner (store til proceslinjen, små til titellinjen), lavet ud fra
/// `logo.png`. Windows kan ikke selv læse PNG til et ikon, men GDI+ (som følger med
/// Windows) kan. Vi læser PNG-bytes fra hukommelsen (filen er bagt ind i programmet).
struct Icons {
    big: Handle,
    small: Handle,
}

impl Icons {
    /// Læser et PNG-billede og laver ikoner ud af det. `None` hvis noget går galt
    /// (så får vinduet bare standardikonet).
    fn load(png: &[u8]) -> Option<Icons> {
        unsafe {
            // 1) start GDI+
            let input = GdiplusStartupInput {
                gdiplus_version: 1,
                debug_event_callback: null_mut(),
                suppress_background_thread: 0,
                suppress_external_codecs: 0,
            };
            let mut token = 0usize;
            if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
                return None;
            }

            // 2) PNG-bytes -> hukommelsesstrøm -> bitmap
            let stream = SHCreateMemStream(png.as_ptr(), png.len() as u32);
            let mut icons = None;
            if !stream.is_null() {
                let mut image: *mut c_void = null_mut();
                if GdipCreateBitmapFromStream(stream, &mut image) == 0 {
                    // 3) bitmap -> ikon i de to størrelser Windows bruger
                    let big = make_icon(image, GetSystemMetrics(SM_CXICON));
                    let small = make_icon(image, GetSystemMetrics(SM_CXSMICON));
                    GdipDisposeImage(image);
                    if big != 0 && small != 0 {
                        icons = Some(Icons { big, small });
                    }
                }
                release(stream);
            }
            GdiplusShutdown(token);
            icons
        }
    }

    fn destroy(&self) {
        unsafe {
            DestroyIcon(self.big);
            DestroyIcon(self.small);
        }
    }
}

/// Skalerer billedet til `size` x `size` pixels og laver et ikon (med gennemsigtighed).
unsafe fn make_icon(image: *mut c_void, size: i32) -> Handle {
    unsafe {
        let mut thumb: *mut c_void = null_mut();
        let size = size.max(16) as u32;
        if GdipGetImageThumbnail(image, size, size, &mut thumb, null_mut(), null_mut()) != 0 {
            return 0;
        }
        let mut icon: Handle = 0;
        GdipCreateHICONFromBitmap(thumb, &mut icon);
        GdipDisposeImage(thumb);
        icon
    }
}

/// Frigiver en COM-strøm (`IUnknown::Release` er tredje funktion i dens vtable).
unsafe fn release(stream: *mut c_void) {
    unsafe {
        let vtable = *(stream as *const *const unsafe extern "system" fn(*mut c_void) -> u32);
        (*vtable.add(2))(stream);
    }
}
