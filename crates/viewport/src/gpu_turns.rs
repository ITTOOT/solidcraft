//! Turns at a GPU whose device cannot be shared between threads, handed out by the host's window
//! thread. On OpenGL (wgpu's GL backend, which a virtual machine's or an old driver's adapter
//! gets) the device is one GL context: wgpu lends it to one thread at a time and gives up after a
//! second with a panic ("Could not lock adapter context"). Work on another thread that held it
//! long (a picture of a large design, the viewport's shader compile at startup) made the window
//! wait past that, or waited past it while the window uploaded a large design; one thread or the
//! other died. So there, GPU work off the window thread runs only while the window thread stands
//! still for it, between its frames ([`serve`]): the two never overlap on the GPU, whatever
//! either one costs.
//!
//! - A picture takes one turn for its whole draw ([`take`]).
//! - Long work takes turns for all of it ([`in_turns`]) and gives the GPU back between its steps
//!   ([`yield_turn`]), so the window draws a frame between them instead of standing still until
//!   all of it is done.
//!
//! Off (every other backend, [`set_on`]): every thread uses the GPU when it likes, as before.

use std::cell::Cell;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Wakes the host's window thread so it serves the threads waiting for a turn ([`set_wake`]).
pub type Wake = dyn Fn() + Send + Sync;

/// How often a thread waiting for its turn wakes the window thread again: a wake the window
/// missed (it was not idle yet, or no waker was set) is not a wait for ever.
const REWAKE: Duration = Duration::from_millis(250);

/// The turns one GPU's window thread hands out ([`TURNS`] for the process's window).
pub struct Turns {
    state: Mutex<TurnState>,
    changed: Condvar,
}

struct TurnState {
    /// The window thread hands out the turns; off: every thread uses the GPU when it likes.
    on: bool,
    /// The window thread, known from its first [`Turns::serve`]: it never waits for a turn.
    window: Option<std::thread::ThreadId>,
    /// Threads waiting for a turn.
    waiting: usize,
    /// A turn is handed out and not yet taken.
    granted: bool,
    /// A thread is using the GPU in its turn.
    drawing: bool,
    /// The app is closing: no more turns.
    closed: bool,
    wake: Option<Arc<Wake>>,
}

thread_local! {
    /// The [`Turns`] (its address) whose turn this thread holds for [`Turns::in_turns`]; 0: none.
    static HOLDING: Cell<usize> = const { Cell::new(0) };
}

/// A turn at the GPU; the window thread waits until it is dropped (also when the work panics).
pub struct Turn<'a>(&'a Turns);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// The turn [`Turns::in_turns`] holds for its work; given back when the work ends (or panics).
struct Scope<'a>(&'a Turns);

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        if HOLDING.get() == self.0.id() {
            HOLDING.set(0);
            self.0.release();
        }
    }
}

impl Default for Turns {
    fn default() -> Self {
        Self::new()
    }
}

impl Turns {
    pub const fn new() -> Turns {
        Turns {
            state: Mutex::new(TurnState { on: false, window: None, waiting: 0, granted: false, drawing: false, closed: false, wake: None }),
            changed: Condvar::new(),
        }
    }

    fn id(&self) -> usize {
        self as *const Turns as usize
    }

    /// Whether the window thread hands out turns: `true` where the GPU's device cannot be shared
    /// between threads (OpenGL).
    pub fn set_on(&self, on: bool) {
        if let Ok(mut s) = self.state.lock() {
            s.on = on;
        }
        self.changed.notify_all();
    }

    /// How a thread waiting for its turn wakes the (idle) window thread.
    pub fn set_wake(&self, wake: Arc<Wake>) {
        if let Ok(mut s) = self.state.lock() {
            s.wake = Some(wake);
        }
    }

    /// Waits for a turn and takes it. `Ok(false)` where none is needed: turns are off, this is
    /// the window thread, or this thread holds one already ([`Turns::in_turns`]); an error once
    /// closed.
    fn acquire(&self) -> Result<bool, String> {
        let me = std::thread::current().id();
        let poisoned = |_| "the GPU turns are poisoned".to_string();
        let mut s = self.state.lock().map_err(poisoned)?;
        if !s.on || s.window == Some(me) || HOLDING.get() == self.id() {
            return Ok(false);
        }
        s.waiting += 1;
        loop {
            if s.closed {
                s.waiting -= 1;
                return Err("the app is closing: the GPU is not lent any more".into());
            }
            if s.granted {
                s.granted = false;
                s.drawing = true;
                s.waiting -= 1;
                return Ok(true);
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

    fn release(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.drawing = false;
        }
        self.changed.notify_all();
    }

    /// For a thread about to use the GPU once (a picture): its turn, once the window thread
    /// hands it out. `None` where no turn is needed (see [`Turns::acquire`]); an error once
    /// closed.
    pub fn take(&self) -> Result<Option<Turn<'_>>, String> {
        Ok(self.acquire()?.then_some(Turn(self)))
    }

    /// Runs `work`, which uses the GPU in steps, in turns: it holds a turn from the start, and
    /// each [`Turns::yield_turn`] in it gives the GPU back to the window for a frame. Once closed
    /// (the app is exiting and waits for this work: its window draws no more), `work` runs
    /// without turns rather than never.
    pub fn in_turns<T>(&self, work: impl FnOnce() -> T) -> T {
        if !matches!(self.acquire(), Ok(true)) {
            return work();
        }
        HOLDING.set(self.id());
        let _scope = Scope(self);
        work()
    }

    /// Between two steps of work run [`Turns::in_turns`]: the window thread gets the GPU back
    /// (it draws a frame, and other threads waiting take their turns), then the work goes on in
    /// a turn of its own. Nothing on a thread that holds no such turn.
    pub fn yield_turn(&self) {
        if HOLDING.get() != self.id() {
            return;
        }
        HOLDING.set(0);
        self.release();
        if matches!(self.acquire(), Ok(true)) {
            HOLDING.set(self.id());
        }
    }

    /// For the window thread, between its frames: each thread waiting now uses the GPU in turn,
    /// and the window thread waits until it has. The first call names the window thread.
    pub fn serve(&self) {
        let Ok(mut s) = self.state.lock() else { return };
        s.window = Some(std::thread::current().id());
        // Only those waiting now: a frame is not held up by turns asked for while it waits.
        for _ in 0..s.waiting {
            if !s.on || s.closed || s.waiting == 0 {
                break;
            }
            s.granted = true;
            self.changed.notify_all();
            // Never given up on: the window using the GPU while the other thread still does is
            // the crash this prevents. The work bounds itself (a picture renderer gives up on a
            // picture that takes too long).
            while (s.granted && !s.closed) || s.drawing {
                s = match self.changed.wait(s) {
                    Ok(next) => next,
                    Err(_) => return,
                };
            }
        }
    }

    /// No more turns: the threads waiting for one get an error ([`Turns::take`]) or go on
    /// without one ([`Turns::in_turns`]).
    pub fn close(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.closed = true;
            s.granted = false;
        }
        self.changed.notify_all();
    }
}

/// The turns the process's window thread hands out.
pub static TURNS: Turns = Turns::new();

/// [`Turns::set_on`] for the process's window.
pub fn set_on(on: bool) {
    TURNS.set_on(on);
}

/// [`Turns::set_wake`] for the process's window.
pub fn set_wake(wake: Arc<Wake>) {
    TURNS.set_wake(wake);
}

/// [`Turns::take`] for the process's window.
pub fn take() -> Result<Option<Turn<'static>>, String> {
    TURNS.take()
}

/// [`Turns::in_turns`] for the process's window.
pub fn in_turns<T>(work: impl FnOnce() -> T) -> T {
    TURNS.in_turns(work)
}

/// [`Turns::yield_turn`] for the process's window.
pub fn yield_turn() {
    TURNS.yield_turn();
}

/// [`Turns::serve`] for the process's window.
pub fn serve() {
    TURNS.serve();
}

/// [`Turns::close`] for the process's window.
pub fn close() {
    TURNS.close();
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Instant;

    use super::*;

    /// OpenGL's one context (the Whole site design on a virtual machine, 2026-12-13): a picture
    /// thread draws only while the window thread stands still for it, never beside the window's
    /// own GPU work, and the window thread is not let go until the picture is drawn.
    #[test]
    fn on_opengl_a_picture_thread_draws_only_while_the_window_thread_waits_for_it() {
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

    /// The viewport's shader compile at startup (OpenGL on a virtual machine): it runs beside the
    /// start page for many seconds. In turns, each of its steps uses the GPU only while the window
    /// stands still, and the window draws a frame between two steps instead of freezing until
    /// all of them are done. A picture drawn inside it needs no second turn (it would wait for
    /// the window, which waits for it).
    #[test]
    fn long_gpu_work_in_turns_gives_the_window_a_frame_between_its_steps() {
        const STEPS: usize = 5;
        let turns = Arc::new(Turns::new());
        turns.set_on(true);
        turns.serve();
        let window_busy = Arc::new(AtomicBool::new(true));
        let overlapped = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let compile = {
            let (turns, window_busy, overlapped, done) = (Arc::clone(&turns), Arc::clone(&window_busy), Arc::clone(&overlapped), Arc::clone(&done));
            std::thread::spawn(move || {
                turns.in_turns(|| {
                    for step in 0..STEPS {
                        if step > 0 {
                            turns.yield_turn();
                        }
                        if window_busy.load(Ordering::SeqCst) {
                            overlapped.store(true, Ordering::SeqCst);
                        }
                        assert!(turns.take().unwrap().is_none(), "work in turns draws a picture in the turn it holds");
                        std::thread::sleep(Duration::from_millis(20));
                        done.fetch_add(1, Ordering::SeqCst);
                    }
                });
            })
        };
        // Each frame: serve (the compile does one step), then the window's own GPU work.
        let mut frames = 0;
        let deadline = Instant::now() + Duration::from_secs(20);
        while done.load(Ordering::SeqCst) < STEPS && Instant::now() < deadline {
            window_busy.store(false, Ordering::SeqCst);
            let before = done.load(Ordering::SeqCst);
            turns.serve();
            let after = done.load(Ordering::SeqCst);
            assert!(after - before <= 1, "one step a frame, then the window draws: {before} -> {after}");
            window_busy.store(true, Ordering::SeqCst);
            frames += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        compile.join().unwrap();
        assert_eq!(done.load(Ordering::SeqCst), STEPS);
        assert!(frames >= STEPS, "the window drew between the steps ({frames} frames)");
        assert!(!overlapped.load(Ordering::SeqCst), "no step overlapped the window's GPU work");
        // The turn is given back when the work ends: a picture after it is drawn in a turn of its
        // own, and serving it returns.
        let picture = {
            let turns = Arc::clone(&turns);
            std::thread::spawn(move || turns.take().map(|t| t.is_some()))
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !picture.is_finished() && Instant::now() < deadline {
            turns.serve();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(picture.join().unwrap(), Ok(true));
        // The app closing waits for such work (its window draws no more): the rest runs without
        // turns instead of never.
        turns.close();
        let late = {
            let turns = Arc::clone(&turns);
            std::thread::spawn(move || {
                turns.in_turns(|| {
                    turns.yield_turn();
                    7
                })
            })
        };
        assert_eq!(late.join().unwrap(), 7);
    }
}
