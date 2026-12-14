//! How headless pictures of the model are drawn: a renderer the host installs. The engine
//! describes what a picture shows ([`crate::view::scene`]); drawing it is a GPU job the engine
//! cannot do itself (the GPU crate sits above it), so the application, the CLI and the MCP
//! server install one ([`install`]) that draws with the viewport's own pipelines (or, as a last
//! resort the host chooses, the CPU rasterizer). Every picture names the renderer that drew it.
//! Without a renderer, a picture is an error and a save simply has no thumbnail.

use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use solidcraft_viewport::{Camera, Scene};

/// A picture: straight RGBA, rows top to bottom, and the renderer that drew it (`gpu`,
/// `gpu-software` or `cpu`).
pub struct Picture {
    pub rgba: Vec<u8>,
    pub renderer: &'static str,
}

/// A picture as PNG bytes, and the renderer that drew it.
pub struct Png {
    pub bytes: Vec<u8>,
    pub renderer: &'static str,
}

/// What a reply says when the CPU rasterizer drew the picture.
pub const CPU_WARNING: &str = "drawn by the CPU rasterizer (no GPU adapter qualified, or SOLIDCRAFT_GPU=cpu): surface analysis colours, highlights and legends are not drawn; `solidcraft-cli gpu` lists the adapters";

/// The warning that goes with a picture drawn by `renderer`, if any.
pub fn warning(renderer: &str) -> Option<&'static str> {
    (renderer == "cpu").then_some(CPU_WARNING)
}

/// Draws `scene` seen by `cam` at `width` × `height` pixels (`width * height * 4` bytes of RGBA),
/// or says why it could not.
pub type Renderer = dyn Fn(&Scene, &Camera, u32, u32) -> Result<Picture, String> + Send + Sync;

static RENDERER: RwLock<Option<Arc<Renderer>>> = RwLock::new(None);

/// Make `renderer` draw this process's headless pictures (replacing any installed before).
pub fn install(renderer: Arc<Renderer>) {
    if let Ok(mut r) = RENDERER.write() {
        *r = Some(renderer);
    }
    coming(false);
}

/// Whether a renderer is being set up, and the waiters for it ([`wait_for_renderer`]).
static COMING: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// The host is setting up a renderer that [`install`] will put in use (the desktop app compiles
/// its pipelines beside the window while the start page already shows), or (`false`) gave up on
/// it. Pictures drawn off the window thread meanwhile wait for it ([`wait_for_renderer`]).
pub fn coming(on: bool) {
    let (lock, ready) = &COMING;
    if let Ok(mut c) = lock.lock() {
        *c = on;
    }
    ready.notify_all();
}

/// For a thread drawing a picture: wait up to `within` for a renderer the host is still setting
/// up ([`coming`]). → whether one is installed. Returns at once when none is coming, so it never
/// waits where no renderer will be (a browser, a CLI without a GPU). Not for the window's thread.
pub fn wait_for_renderer(within: Duration) -> bool {
    let (lock, ready) = &COMING;
    let Ok(mut c) = lock.lock() else { return installed().is_some() };
    if *c && installed().is_none() {
        let end = Instant::now() + within;
        while *c && installed().is_none() {
            let Some(left) = end.checked_duration_since(Instant::now()) else { break };
            match ready.wait_timeout(c, left) {
                Ok((next, _)) => c = next,
                Err(_) => return installed().is_some(),
            }
        }
    }
    installed().is_some()
}

/// Pictures being drawn, and whether the process has stopped drawing them: a picture still on
/// the GPU when the process exits can crash inside the graphics driver as it is torn down.
struct Gate {
    state: Mutex<(usize, bool)>,
    done: Condvar,
}

/// A picture being drawn, counted until it is dropped (also when the renderer panics).
struct Drawing<'a>(&'a Gate);

impl Drop for Drawing<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.state.lock() {
            s.0 = s.0.saturating_sub(1);
        }
        self.0.done.notify_all();
    }
}

impl Gate {
    const fn new() -> Gate {
        Gate { state: Mutex::new((0, false)), done: Condvar::new() }
    }

    /// One more picture being drawn; none once closed.
    fn enter(&self) -> Result<Drawing<'_>, String> {
        let mut s = self.state.lock().map_err(|_| "the picture gate is poisoned".to_string())?;
        if s.1 {
            return Err("the app is closing: no more pictures are drawn".into());
        }
        s.0 += 1;
        Ok(Drawing(self))
    }

    /// No new pictures; waits up to `within` for those being drawn. → whether they all finished.
    fn close(&self, within: Duration) -> bool {
        let end = Instant::now() + within;
        let Ok(mut s) = self.state.lock() else { return false };
        s.1 = true;
        while s.0 > 0 {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            match self.done.wait_timeout(s, left) {
                Ok((next, _)) => s = next,
                Err(_) => return false,
            }
        }
        true
    }
}

static GATE: Gate = Gate::new();

/// Wakes the host's window thread so it serves the picture threads waiting for a turn
/// ([`wake_for_turns`]).
pub type Wake = dyn Fn() + Send + Sync;

/// Turns at the GPU that the host's window thread hands out, where the device cannot be shared
/// between threads ([`turns_from_window`]). On OpenGL (wgpu's GL backend, which a virtual
/// machine's or an old driver's adapter gets) the device is one GL context: wgpu lends it to one
/// thread at a time and gives up after a second with a panic ("Could not lock adapter context").
/// A picture of a large design drawn off the window thread held it past that while the window
/// uploaded the same design, and the window's upload waited past it while the picture drew; one
/// thread or the other died. So there a picture thread draws only while the window thread stands
/// still for it, between the window's frames ([`serve_turns`]): the two never overlap on the GPU,
/// whatever either one costs.
struct Turns {
    state: Mutex<TurnState>,
    changed: Condvar,
}

struct TurnState {
    /// The window thread hands out the turns; off: every thread draws when it likes.
    on: bool,
    /// The window thread, known from its first [`Turns::serve`]: it draws its own pictures at once.
    window: Option<std::thread::ThreadId>,
    /// Picture threads waiting for a turn.
    waiting: usize,
    /// A turn is handed out and not yet taken.
    granted: bool,
    /// A picture thread is drawing in its turn.
    drawing: bool,
    /// The app is closing: no more turns.
    closed: bool,
    wake: Option<Arc<Wake>>,
}

/// A picture thread's turn at the GPU; the window thread waits until it is dropped (also when the
/// renderer panics).
struct Turn<'a>(&'a Turns);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.state.lock() {
            s.drawing = false;
        }
        self.0.changed.notify_all();
    }
}

/// How often a picture thread waiting for its turn wakes the window thread again: a wake the
/// window missed (it was not idle yet, or no waker was set) is not a wait for ever.
const REWAKE: Duration = Duration::from_millis(250);

impl Turns {
    const fn new() -> Turns {
        Turns {
            state: Mutex::new(TurnState { on: false, window: None, waiting: 0, granted: false, drawing: false, closed: false, wake: None }),
            changed: Condvar::new(),
        }
    }

    fn set_on(&self, on: bool) {
        if let Ok(mut s) = self.state.lock() {
            s.on = on;
        }
        self.changed.notify_all();
    }

    fn set_wake(&self, wake: Arc<Wake>) {
        if let Ok(mut s) = self.state.lock() {
            s.wake = Some(wake);
        }
    }

    /// For a thread about to draw: its turn, once the window thread hands it out. `None` where no
    /// turn is needed (turns are off, or this is the window thread); an error once closed.
    fn take(&self) -> Result<Option<Turn<'_>>, String> {
        let me = std::thread::current().id();
        let poisoned = |_| "the GPU turns are poisoned".to_string();
        let mut s = self.state.lock().map_err(poisoned)?;
        if !s.on || s.window == Some(me) {
            return Ok(None);
        }
        s.waiting += 1;
        loop {
            if s.closed {
                s.waiting -= 1;
                return Err("the app is closing: no more pictures are drawn".into());
            }
            if s.granted {
                s.granted = false;
                s.drawing = true;
                s.waiting -= 1;
                return Ok(Some(Turn(self)));
            }
            // Wake the window thread outside the lock: waking it may take a lock of its own.
            let wake = s.wake.clone();
            drop(s);
            if let Some(wake) = wake {
                wake();
            }
            s = self.state.lock().map_err(poisoned)?;
            if !s.closed && !s.granted {
                s = self.changed.wait_timeout(s, REWAKE).map_err(|_| "the GPU turns are poisoned".to_string())?.0;
            }
        }
    }

    /// For the window thread, between its frames: each picture thread waiting now draws in turn,
    /// and the window thread waits until it has. The first call names the window thread.
    fn serve(&self) {
        let Ok(mut s) = self.state.lock() else { return };
        s.window = Some(std::thread::current().id());
        // Only those waiting now: a frame is not held up by pictures asked for while it waits.
        for _ in 0..s.waiting {
            if !s.on || s.closed || s.waiting == 0 {
                break;
            }
            s.granted = true;
            self.changed.notify_all();
            // Never given up on: the window drawing while the picture thread still draws is the
            // crash this prevents. The renderer gives up on a picture that takes too long.
            while (s.granted && !s.closed) || s.drawing {
                s = match self.changed.wait(s) {
                    Ok(next) => next,
                    Err(_) => return,
                };
            }
        }
    }

    /// No more turns: the threads waiting for one get an error instead.
    fn close(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.closed = true;
            s.granted = false;
        }
        self.changed.notify_all();
    }
}

static TURNS: Turns = Turns::new();

/// The host says whether its window thread hands out the GPU to the threads that draw pictures
/// (`true` on OpenGL, whose one context cannot be shared: see [`Turns`]). While on, a picture drawn
/// off the window thread waits for [`serve_turns`].
pub fn turns_from_window(on: bool) {
    TURNS.set_on(on);
}

/// How a picture thread waiting for its turn wakes the host's (idle) window thread.
pub fn wake_for_turns(wake: Arc<Wake>) {
    TURNS.set_wake(wake);
}

/// For the window thread, each frame before its own GPU work: let each picture thread waiting
/// for the GPU draw, and wait for it ([`turns_from_window`]). Also for a window thread that
/// blocks on a thread that may draw a picture (a save writing its thumbnail): it serves while it
/// waits, or the two would wait for each other.
pub fn serve_turns() {
    TURNS.serve();
}

/// For a process about to exit: no more pictures are drawn, and those being drawn are waited
/// for, up to `within`. → whether they all finished. Threads still waiting for their turn at the
/// GPU ([`turns_from_window`]) are refused at once.
pub fn close(within: Duration) -> bool {
    TURNS.close();
    GATE.close(within)
}

/// The installed renderer, if any.
pub fn installed() -> Option<Arc<Renderer>> {
    RENDERER.read().ok().and_then(|r| r.clone())
}

/// `scene` drawn by the installed renderer.
pub fn rgba(scene: &Scene, cam: &Camera, width: u32, height: u32) -> Result<Picture, String> {
    rgba_with(installed().as_deref(), scene, cam, width, height)
}

/// `scene` drawn by the installed renderer, as PNG.
pub fn png(scene: &Scene, cam: &Camera, width: u32, height: u32) -> Result<Png, String> {
    png_with(installed().as_deref(), scene, cam, width, height)
}

/// [`rgba`] with `renderer` instead of the installed one.
pub fn rgba_with(renderer: Option<&Renderer>, scene: &Scene, cam: &Camera, width: u32, height: u32) -> Result<Picture, String> {
    let renderer = renderer.ok_or("no renderer is installed to draw pictures in this process")?;
    // Off the window thread on OpenGL: wait for a turn at the GPU (see `Turns`).
    let turn = TURNS.take()?;
    let drawing = GATE.enter()?;
    let picture = renderer(scene, cam, width, height);
    drop(drawing);
    drop(turn);
    let picture = picture?;
    if picture.rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(format!("the renderer returned {} bytes for {width} × {height} pixels", picture.rgba.len()));
    }
    if let Some(w) = warning(picture.renderer) {
        log::warn!("{w}");
    }
    Ok(picture)
}

/// [`png`] with `renderer` instead of the installed one.
pub fn png_with(renderer: Option<&Renderer>, scene: &Scene, cam: &Camera, width: u32, height: u32) -> Result<Png, String> {
    let Picture { rgba, renderer } = rgba_with(renderer, scene, cam, width, height)?;
    let bytes = solidcraft_viewport::png(width as usize, height as usize, rgba).ok_or_else(|| "PNG encoding failed".to_string())?;
    Ok(Png { bytes, renderer })
}

/// For tests: a stand-in for the renderer the hosts install, a flat picture whose first byte
/// counts the scene's meshes.
#[cfg(test)]
pub(crate) fn install_test_renderer() {
    install(Arc::new(|scene: &Scene, _: &Camera, w: u32, h: u32| {
        let mut rgba = vec![200; (w * h * 4) as usize];
        if let Some(first) = rgba.first_mut() {
            *first = scene.meshes.len() as u8;
        }
        Ok(Picture { rgba, renderer: "gpu" })
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_renderer_a_picture_is_an_error_not_a_crash() {
        let e = png_with(None, &Scene::default(), &Camera::default(), 16, 16).err().unwrap();
        assert!(e.contains("no renderer"), "{e}");
    }

    #[test]
    fn a_renderer_that_returns_the_wrong_size_is_an_error() {
        let short: &Renderer = &|_, _, _, _| Ok(Picture { rgba: vec![0; 3], renderer: "gpu" });
        assert!(rgba_with(Some(short), &Scene::default(), &Camera::default(), 2, 2).is_err());
        let plain: &Renderer = &|_, _, w, h| Ok(Picture { rgba: vec![255; (w * h * 4) as usize], renderer: "cpu" });
        let png = png_with(Some(plain), &Scene::default(), &Camera::default(), 2, 2).unwrap();
        assert!(png.bytes.starts_with(b"\x89PNG"));
        assert_eq!(png.renderer, "cpu");
        assert_eq!((warning("cpu"), warning("gpu"), warning("gpu-software")), (Some(CPU_WARNING), None, None));
    }

    /// The desktop app shows its start page while its renderer is still being set up: a picture
    /// asked for meanwhile, off the window's thread, waits for it instead of failing (#1210).
    #[test]
    fn a_picture_thread_waits_for_a_renderer_that_is_coming() {
        coming(true);
        let installer = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            install_test_renderer();
        });
        assert!(wait_for_renderer(Duration::from_secs(10)), "the renderer installed meanwhile is found");
        installer.join().unwrap();
        assert!(!*COMING.0.lock().unwrap(), "installing it ends the wait for everyone");
        // Nothing coming: no wait at all, whatever is installed.
        let t = Instant::now();
        let _ = wait_for_renderer(Duration::from_secs(10));
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    /// OpenGL's one context (the Whole site design on a virtual machine, 2026-12-13): a picture
    /// thread draws only while the window thread stands still for it, never beside the window's
    /// own GPU work, and the window thread is not let go until the picture is drawn.
    #[test]
    fn on_opengl_a_picture_thread_draws_only_while_the_window_thread_waits_for_it() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let turns = Arc::new(Turns::new());
        turns.set_on(true);
        let woken = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&woken);
        turns.set_wake(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        // The window thread names itself and draws its own pictures without waiting.
        turns.serve();
        assert!(turns.take().unwrap().is_none(), "the window thread needs no turn");
        let window_busy = Arc::new(AtomicBool::new(true));
        let overlapped = Arc::new(AtomicBool::new(false));
        let drawn = Arc::new(AtomicBool::new(false));
        let (asked, waiting) = std::sync::mpsc::channel();
        let picture = {
            let (turns, window_busy, overlapped, drawn) = (Arc::clone(&turns), Arc::clone(&window_busy), Arc::clone(&overlapped), Arc::clone(&drawn));
            std::thread::spawn(move || {
                let _ = asked.send(());
                let turn = turns.take().unwrap();
                assert!(turn.is_some(), "a picture thread draws in a turn");
                overlapped.store(window_busy.load(Ordering::SeqCst), Ordering::SeqCst);
                // A long draw: the window thread must still be waiting when it ends.
                std::thread::sleep(Duration::from_millis(100));
                drawn.store(true, Ordering::SeqCst);
                drop(turn);
            })
        };
        waiting.recv().unwrap();
        // The window's own frame goes on; the picture thread asks it to serve meanwhile.
        let deadline = Instant::now() + Duration::from_secs(10);
        while woken.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(woken.load(Ordering::SeqCst) > 0, "the waiting picture thread wakes the window");
        assert!(!drawn.load(Ordering::SeqCst), "no picture is drawn during the window's frame");
        window_busy.store(false, Ordering::SeqCst);
        turns.serve();
        assert!(drawn.load(Ordering::SeqCst), "serving returns only once the picture is drawn");
        picture.join().unwrap();
        assert!(!overlapped.load(Ordering::SeqCst), "the picture never overlapped the window's GPU work");
        // Nothing waiting: serving returns at once.
        turns.serve();
        // Closing refuses a thread still waiting for its turn instead of leaving it waiting.
        let late = {
            let turns = Arc::clone(&turns);
            std::thread::spawn(move || turns.take().map(|t| t.is_some()))
        };
        std::thread::sleep(Duration::from_millis(20));
        turns.close();
        assert!(late.join().unwrap().is_err());
        // Turns off (every backend but OpenGL): every thread draws at once.
        let free = Turns::new();
        assert!(std::thread::scope(|s| s.spawn(|| free.take().unwrap().is_none()).join().unwrap()));
    }

    #[test]
    fn closing_waits_for_pictures_being_drawn_and_refuses_new_ones() {
        let gate = Arc::new(Gate::new());
        let (started, go) = std::sync::mpsc::channel();
        let drawer = Arc::clone(&gate);
        let thread = std::thread::spawn(move || {
            let drawing = drawer.enter();
            let _ = started.send(());
            std::thread::sleep(Duration::from_millis(200));
            drop(drawing);
        });
        go.recv().unwrap();
        let t = Instant::now();
        assert!(gate.close(Duration::from_secs(10)));
        assert!(t.elapsed() >= Duration::from_millis(100), "it waited for the picture");
        assert!(gate.enter().is_err());
        thread.join().unwrap();
        // A picture that does not finish in time: closing gives up and says so.
        let stuck = Gate::new();
        let drawing = stuck.enter().unwrap();
        assert!(!stuck.close(Duration::from_millis(20)));
        drop(drawing);
        assert!(stuck.close(Duration::ZERO));
    }
}
