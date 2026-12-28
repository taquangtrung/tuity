//! The event loop. [`Driver`] is the loop's body over any input source and
//! writer: it takes inputs and messages, and each [`Driver::turn`] draws a
//! frame when something asked for one and the frame interval has passed,
//! then says when it next needs to run; [`Driver::finish`] flushes the last
//! frame and effects once the app quits. [`run`] wraps it with a real
//! terminal session and input reader. With the `event-stream` feature,
//! `run_async` does the same inside an async app, on any async runtime.

#[cfg(feature = "event-stream")]
mod async_run;

use std::io::{self, Stdout};
use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::{
    Graphics, InlineOptions, InlineScreen, InputReader, MouseMode, PlainScreen, Screen,
    SessionOptions, Surface, TerminalError, TerminalSession, Viewport, color_depth_from_env, osc,
};
use crate::cell::CellBuffer;
use crate::geometry::Size;
use crate::input::Input;
use crate::model::FRAME_INTERVAL;
use crate::style::{ColorDepth, Role, Theme};
use crate::ui::{
    Application, ClickCounter, Effect, EventCx, EventState, FocusTree, Frame, Overlay, Suspension,
};

#[cfg(feature = "event-stream")]
pub use async_run::run_async;

// ========================================================================
// Constants
// ========================================================================

/// The shortest time between two frames unless [`RunOptions`] says otherwise.
pub const DEFAULT_FRAME_INTERVAL: Duration = FRAME_INTERVAL;

/// The passes a frame on a screen with scrollback makes at most for its
/// height to settle.
const DRAW_PASSES: usize = 2;

/// How long the input thread waits for input before checking whether the
/// loop is still listening.
const INPUT_POLL: Duration = Duration::from_millis(100);

// ========================================================================
// Data Structures
// ========================================================================

/// How [`run`] runs an app.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct RunOptions {
    /// The shortest time between two frames.
    pub frame_interval: Duration,
    /// How pictures are drawn on the alternate screen; an inline viewport
    /// always draws them as cells.
    pub graphics: Graphics,
    /// The terminal features the session turns on.
    pub session: SessionOptions,
    /// Where the app draws.
    pub viewport: Viewport,
}

/// Posts messages to a running app from any thread.
#[derive(Debug)]
pub struct Waker<M> {
    /// Where the loop reads events from.
    sender: Sender<LoopEvent<M>>,
}

/// The loop's body, over an app and a screen.
#[derive(Debug)]
pub struct Driver<A: Application, S: Surface> {
    /// The app.
    app: A,
    /// Counts presses into multi-clicks.
    clicks: ClickCounter,
    /// Where the time comes from.
    clock: Clock,
    /// Whether a frame was asked for and not drawn yet.
    dirty: bool,
    /// The routing of input to the app's widgets.
    focus: FocusTree,
    /// The shortest time between two frames.
    frame_interval: Duration,
    /// The frames drawn so far.
    frames: usize,
    /// When the last frame was drawn.
    last_frame: Option<Instant>,
    /// The overlay layer frames draw on.
    overlay: Overlay,
    /// Whether the terminal is inside tmux, which needs OSC 52 wrapped.
    in_tmux: bool,
    /// Whether the app asked to quit.
    quit: bool,
    /// Whether written effects are kept for [`Driver::take_written`].
    record_effects: bool,
    /// The effects queued for after the next frame.
    queued: Vec<Effect>,
    /// The screen.
    screen: S,
    /// Rows the app committed to scrollback while drawing.
    scrollback: Vec<CellBuffer>,
    /// The work waiting for the terminal to itself.
    suspensions: Vec<Suspension>,
    /// The window title last set, put back after a suspension.
    title: Option<String>,
    /// When the app asked to run next.
    wake: Option<Instant>,
    /// The effects written, when recorded.
    written: Vec<Effect>,
}

/// Where a [`Driver`] reads the time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Clock {
    /// A clock that moves only when advanced, for tests.
    Manual(Instant),
    /// The system's clock.
    System,
}

/// The thread reading the terminal's input for the loop, which can be
/// stopped while another program has the terminal.
#[derive(Debug)]
struct InputThread<M> {
    /// The thread, which gives its sender back as it ends.
    handle: JoinHandle<Sender<LoopEvent<M>>>,
    /// Tells the thread to end.
    stop: Arc<AtomicBool>,
}

/// Runs work with the terminal given up, and returns its size afterwards.
type Lend<'a> = dyn FnMut(&mut dyn FnMut()) -> Result<Size, TerminalError> + 'a;

/// What the loop behind [`run`] receives.
#[derive(Debug)]
enum LoopEvent<M> {
    /// Input from the terminal.
    Input(Input),
    /// The input thread failed.
    InputFailed(TerminalError),
    /// A message from a [`Waker`].
    Message(M),
}

// ========================================================================
// Clock Implementations
// ========================================================================

impl Clock {
    /// The time now.
    pub fn now(&self) -> Instant {
        match self {
            Self::Manual(at) => *at,
            Self::System => Instant::now(),
        }
    }

    /// Moves a manual clock on by `by`; the system clock moves by itself.
    pub fn advance(&mut self, by: Duration) {
        if let Self::Manual(at) = self {
            *at += by;
        }
    }
}

// ========================================================================
// Driver Implementations
// ========================================================================

impl<A: Application, S: Surface> Driver<A, S> {
    /// A driver of `app` drawing on `screen` with time from `clock`, no
    /// two frames closer than `frame_interval`. The first turn draws.
    pub fn new(app: A, screen: S, clock: Clock, frame_interval: Duration) -> Self {
        Self {
            app,
            clicks: ClickCounter::new(),
            clock,
            dirty: true,
            focus: FocusTree::new(),
            frame_interval,
            frames: 0,
            in_tmux: osc::is_tmux(),
            last_frame: None,
            overlay: Overlay::new(),
            quit: false,
            record_effects: false,
            queued: Vec::new(),
            screen,
            scrollback: Vec::new(),
            suspensions: Vec::new(),
            title: None,
            wake: None,
            written: Vec::new(),
        }
    }

    /// Hands `input` to the app. A resize also resizes the screen, which
    /// repaints in full on the next frame.
    pub fn input(&mut self, input: Input) {
        let now = self.clock.now();
        let mut state = EventState::new(now, self.screen.size());
        match &input {
            Input::Resized(size) => {
                self.screen.resize(*size);
                state.size = *size;
                self.dirty = true;
            }
            Input::PointerButton(button) if button.pressed => {
                state.click_count = self.clicks.press(button.position, now);
            }
            _ => {}
        }
        let mut cx =
            EventCx::new(&mut state, &mut self.focus).with_last_frame(self.screen.last_frame());
        self.app.handle(&input, &mut cx);
        self.absorb(state);
    }

    /// Hands `message` to the app.
    pub fn message(&mut self, message: A::Message) {
        let mut state = EventState::new(self.clock.now(), self.screen.size());
        let mut cx =
            EventCx::new(&mut state, &mut self.focus).with_last_frame(self.screen.last_frame());
        self.app.update(message, &mut cx);
        self.absorb(state);
    }

    /// Queues `effect` from outside a handler, as an async app does between
    /// turns. The next turn writes it, with or without a frame to draw.
    pub fn push(&mut self, effect: Effect) {
        self.queued.push(effect);
    }

    /// Draws a frame if one was asked for (or the app's wake-up time came)
    /// and the frame interval has passed since the last, then writes the
    /// queued effects. Returns when to turn next: `None` to wait for input.
    pub fn turn(&mut self) -> Result<Option<Instant>, TerminalError> {
        let now = self.clock.now();
        if self.wake.is_some_and(|wake| wake <= now) {
            self.wake = None;
            self.dirty = true;
        }
        let due = self.last_frame.map(|last| last + self.frame_interval);
        if self.dirty && due.is_none_or(|due| due <= now) {
            self.draw(now)?;
        }
        self.write_effects()?;
        let next_frame = match self.dirty {
            true => due,
            false => None,
        };
        Ok(earliest(next_frame, self.wake))
    }

    /// Draws the frame still asked for, without waiting for the frame
    /// interval, then writes the queued effects. Call it once the app quits
    /// and before leaving the screen, so the last frame and the effects
    /// queued with the quit reach the terminal.
    pub fn finish(&mut self) -> Result<(), TerminalError> {
        if self.dirty {
            self.draw(self.clock.now())?;
        }
        self.write_effects()
    }

    /// Whether a handler asked for the terminal with [`EventCx::suspend`].
    /// An async app then stops reading input (drops its input stream), calls
    /// [`Driver::suspend`], and starts reading again.
    pub fn wants_suspend(&self) -> bool {
        !self.suspensions.is_empty()
    }

    /// Gives the terminal of `session` to the work handlers asked for, then
    /// takes it back; the next turn repaints. Does nothing when none was
    /// asked for. Nothing else may read the terminal's input meanwhile.
    pub fn suspend(&mut self, session: &mut TerminalSession) -> Result<(), TerminalError> {
        self.suspend_through(|work| {
            session.suspend(work)?;
            session.size()
        })
    }

    /// Runs the work asked for through `lend`, which gives up the terminal
    /// around it and returns the terminal's size afterwards.
    pub(crate) fn suspend_through(
        &mut self,
        lend: impl FnOnce(&mut dyn FnMut()) -> Result<Size, TerminalError>,
    ) -> Result<(), TerminalError> {
        if self.suspensions.is_empty() {
            return Ok(());
        }
        self.screen.suspend()?;
        let mut works = mem::take(&mut self.suspensions);
        let size = lend(&mut || works.drain(..).for_each(Suspension::run))?;
        if let Some(title) = self.title.clone() {
            self.queued.insert(0, Effect::SetTitle(title));
        }
        self.invalidate();
        if size != self.screen.size() {
            self.input(Input::Resized(size));
        }
        Ok(())
    }

    /// The app.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// The app, to change.
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// Whether the app asked to quit.
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// The screen.
    pub fn screen(&self) -> &S {
        &self.screen
    }

    /// The focus tree as the last frame registered it.
    pub fn focus(&self) -> &FocusTree {
        &self.focus
    }

    /// The screen, to change.
    pub fn screen_mut(&mut self) -> &mut S {
        &mut self.screen
    }

    /// The clock, to advance.
    pub fn clock_mut(&mut self) -> &mut Clock {
        &mut self.clock
    }

    /// The frames drawn so far.
    pub fn frames_drawn(&self) -> usize {
        self.frames
    }

    /// Keeps the effects written from now on, for [`Driver::take_written`].
    pub fn record_effects(&mut self) {
        self.record_effects = true;
    }

    /// The effects written since the last call, when recorded.
    pub fn take_written(&mut self) -> Vec<Effect> {
        mem::take(&mut self.written)
    }

    /// Forces the next turn to draw a frame repainting every cell.
    pub fn invalidate(&mut self) {
        self.screen.invalidate();
        self.dirty = true;
    }

    /// Draws one frame at `now`. On a screen with scrollback the frame is
    /// as tall as the app measures, and drawn a second time when drawing
    /// changed the measure (a block it committed, a block that grew).
    fn draw(&mut self, now: Instant) -> Result<(), TerminalError> {
        let theme = match self.screen.color_depth() {
            ColorDepth::Monochrome => self.app.theme().without_color(),
            _ => self.app.theme(),
        };
        let width = self.screen.size().width;
        let mut wanted = viewport_rows(self.app.measure(width));
        for _ in 0..DRAW_PASSES {
            self.draw_pass(now, wanted, &theme);
            let measured = viewport_rows(self.app.measure(width));
            if !self.screen.has_scrollback() || measured == wanted {
                break;
            }
            wanted = measured;
        }
        for rows in mem::take(&mut self.scrollback) {
            self.screen.commit(rows);
        }
        self.screen.present()?;
        self.frames += 1;
        self.last_frame = Some(now);
        self.dirty = false;
        let mut state = EventState::new(now, self.screen.size());
        let mut cx =
            EventCx::new(&mut state, &mut self.focus).with_last_frame(self.screen.last_frame());
        let wake = self.app.about_to_wait(&mut cx);
        self.absorb(state);
        self.wake = wake;
        Ok(())
    }

    /// Draws the app once into a frame `wanted` rows tall.
    fn draw_pass(&mut self, now: Instant, wanted: u16, theme: &Theme) {
        let has_scrollback = self.screen.has_scrollback();
        let depth = self.screen.color_depth();
        let scrollback = match has_scrollback {
            true => Some(&mut self.scrollback),
            false => None,
        };
        let buffer = self.screen.begin_frame(wanted);
        self.focus.begin_frame();
        let mut frame = Frame::new(&mut *buffer, &mut self.overlay, &mut self.focus, now)
            .with_scrollback(scrollback)
            .with_link_style(theme.style(Role::Link))
            .with_color_depth(depth);
        self.app.draw(&mut frame, theme);
        frame.finish();
        let text = theme.style(Role::Text);
        // Rows in the shell's scrollback keep its background, so an inline
        // region does too.
        if text.bg.is_some() && !has_scrollback {
            buffer.set_base(text);
        }
        self.focus.end_frame();
    }

    /// Takes in what a handler asked for.
    fn absorb(&mut self, state: EventState) {
        self.dirty |= state.redraw;
        self.quit |= state.quit;
        self.queued.extend(state.effects);
        self.suspensions.extend(state.suspensions);
    }

    /// Writes the queued effects outside the cell grid.
    fn write_effects(&mut self) -> Result<(), TerminalError> {
        for effect in mem::take(&mut self.queued) {
            self.screen
                .write_raw(&effect_sequence(&effect, self.in_tmux))?;
            if let Effect::SetTitle(title) = &effect {
                self.title = Some(title.clone());
            }
            if self.record_effects {
                self.written.push(effect);
            }
        }
        Ok(())
    }
}

// ========================================================================
// RunOptions Implementations
// ========================================================================

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            frame_interval: DEFAULT_FRAME_INTERVAL,
            graphics: Graphics::default(),
            session: SessionOptions::default(),
            viewport: Viewport::Fullscreen,
        }
    }
}

impl RunOptions {
    /// Options for an inline app: a live region of at most `max_rows`
    /// below the prompt, on the main screen, with the mouse left to the
    /// terminal.
    pub fn inline(max_rows: u16) -> Self {
        Self {
            session: SessionOptions::inline(),
            viewport: Viewport::Inline(InlineOptions { max_rows }),
            ..Self::default()
        }
    }

    /// Options for a screen reader: finished rows are printed once, as
    /// plain text, above the line being typed, and nothing else is drawn.
    /// See [`PlainScreen`].
    pub fn plain() -> Self {
        Self {
            session: SessionOptions::inline(),
            viewport: Viewport::Plain,
            ..Self::default()
        }
    }

    /// These options with the terminal reporting `mouse`; pass
    /// [`MouseMode::AllMotion`] for hover effects.
    #[must_use]
    pub fn with_mouse(mut self, mouse: MouseMode) -> Self {
        self.session.mouse = mouse;
        self
    }

    /// These options with pictures drawn as `graphics` says, which
    /// [`TerminalTraits::probe`](crate::backend::TerminalTraits::probe)
    /// finds out; as cells by default.
    #[must_use]
    pub fn with_graphics(mut self, graphics: Graphics) -> Self {
        self.graphics = graphics;
        self
    }
}

// ========================================================================
// Waker Implementations
// ========================================================================

impl<M: Send> Waker<M> {
    /// Posts `message` to the app.
    ///
    /// # Errors
    ///
    /// Gives `message` back once the loop has ended.
    pub fn send(&self, message: M) -> Result<(), M> {
        match self.sender.send(LoopEvent::Message(message)) {
            Ok(()) => Ok(()),
            Err(SendError(LoopEvent::Message(message))) => Err(message),
            Err(SendError(_)) => unreachable!("a waker sends only messages"),
        }
    }
}

impl<M> Clone for Waker<M> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

// ========================================================================
// InputThread Implementations
// ========================================================================

impl<M: Send + 'static> InputThread<M> {
    /// Starts reading the terminal's input and posting it to `sender`.
    fn start(sender: Sender<LoopEvent<M>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let mut reader = InputReader::new();
            pump_input(|timeout| reader.read(Some(timeout)), &sender, &stopped);
            sender
        });
        Self { handle, stop }
    }

    /// Waits until the thread has stopped reading, at most one `INPUT_POLL`,
    /// and returns its sender; `None` after a panic on it, which was already
    /// reported.
    fn stop(self) -> Option<Sender<LoopEvent<M>>> {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.join().ok()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Runs the app `build` makes in a terminal session until it quits, and
/// returns it. `build` is given the [`Waker`] other threads post through.
pub fn run<A: Application>(
    options: RunOptions,
    build: impl FnOnce(Waker<A::Message>) -> A,
) -> Result<A, TerminalError>
where
    A::Message: Send,
{
    let (sender, receiver) = mpsc::channel();
    let app = build(Waker {
        sender: sender.clone(),
    });
    let mut session = TerminalSession::enter(options.session)?;
    let (size, depth) = (session.size()?, color_depth_from_env());
    let mut input = Some(InputThread::start(sender));
    let mut suspend = |lent: &mut dyn FnMut()| {
        let sender = input.take().and_then(InputThread::stop);
        session.suspend(lent)?;
        input = sender.map(InputThread::start);
        session.size()
    };
    let out = io::stdout();
    let result = match options.viewport {
        Viewport::Fullscreen => {
            let screen = fullscreen_screen(out, size, depth, options);
            run_driver(app, screen, options, &receiver, &mut suspend)
        }
        Viewport::Inline(inline) => {
            let screen = inline_screen(out, size, depth, options, inline);
            run_driver(app, screen, options, &receiver, &mut suspend)
        }
        Viewport::Plain => {
            let screen = plain_screen(out, size);
            run_driver(app, screen, options, &receiver, &mut suspend)
        }
    };
    // The thread must stop reading stdin before the terminal is restored.
    input.map(InputThread::stop);
    drop(session);
    result
}

/// The screen of a fullscreen app.
fn fullscreen_screen(
    out: Stdout,
    size: Size,
    depth: ColorDepth,
    options: RunOptions,
) -> Screen<Stdout> {
    Screen::new(out, size, depth)
        .with_graphics(options.graphics)
        .with_hyperlinks(options.session.hyperlinks)
}

/// The screen of an app in an `inline` viewport.
fn inline_screen(
    out: Stdout,
    size: Size,
    depth: ColorDepth,
    options: RunOptions,
    inline: InlineOptions,
) -> InlineScreen<Stdout> {
    InlineScreen::new(out, size, depth, inline).with_hyperlinks(options.session.hyperlinks)
}

/// The screen of an app in a plain viewport.
fn plain_screen(out: Stdout, size: Size) -> PlainScreen<Stdout> {
    PlainScreen::new(out, size)
}

/// Runs `app` on `screen` until it quits, finishes the driver, leaves the
/// screen, and returns the app.
fn run_driver<A: Application, S: Surface>(
    app: A,
    screen: S,
    options: RunOptions,
    receiver: &Receiver<LoopEvent<A::Message>>,
    suspend: &mut Lend<'_>,
) -> Result<A, TerminalError> {
    let mut driver = Driver::new(app, screen, Clock::System, options.frame_interval);
    let result = run_loop(&mut driver, receiver, suspend).and_then(|()| driver.finish());
    driver.screen.leave()?;
    result.map(|()| driver.app)
}

/// Turns `driver` and feeds it events until the app quits, giving up the
/// terminal through `suspend` when a handler asks for it.
fn run_loop<A: Application, S: Surface>(
    driver: &mut Driver<A, S>,
    receiver: &Receiver<LoopEvent<A::Message>>,
    suspend: &mut Lend<'_>,
) -> Result<(), TerminalError> {
    while !driver.should_quit() {
        let next = driver.turn()?;
        if driver.wants_suspend() {
            driver.suspend_through(&mut *suspend)?;
            continue;
        }
        let event = match next {
            Some(at) => match receiver.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match receiver.recv() {
                Ok(event) => Some(event),
                Err(_) => return Ok(()),
            },
        };
        let mut pending = event;
        while let Some(event) = pending {
            match event {
                LoopEvent::Input(input) => driver.input(input),
                LoopEvent::InputFailed(error) => return Err(error),
                LoopEvent::Message(message) => driver.message(message),
            }
            pending = receiver.try_recv().ok();
        }
    }
    Ok(())
}

/// Posts what `read` returns to `sender`, waiting at most `INPUT_POLL` per
/// read, until `stop` is set, the loop stops listening, or a read fails.
fn pump_input<M>(
    mut read: impl FnMut(Duration) -> Result<Option<Input>, TerminalError>,
    sender: &Sender<LoopEvent<M>>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        let event = match read(INPUT_POLL) {
            Ok(Some(input)) => LoopEvent::Input(input),
            Ok(None) => continue,
            Err(error) => LoopEvent::InputFailed(error),
        };
        let failed = matches!(event, LoopEvent::InputFailed(_));
        if sender.send(event).is_err() || failed {
            return;
        }
    }
}

/// The bytes that carry out `effect`.
fn effect_sequence(effect: &Effect, in_tmux: bool) -> Vec<u8> {
    match effect {
        Effect::Bell => osc::BELL.to_vec(),
        Effect::Copy(text) => osc::copy_sequence(text, in_tmux),
        Effect::Notify(message) => osc::notify_sequence(message),
        Effect::SetCursorShape(shape) => osc::cursor_shape_sequence(*shape),
        Effect::SetTitle(title) => osc::title_sequence(title),
    }
}

/// The earlier of two optional instants.
fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The rows an app measured, as a terminal can show them.
fn viewport_rows(rows: usize) -> u16 {
    u16::try_from(rows).unwrap_or(u16::MAX)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::image::Image;
    use crate::text::{CachedBlock, Text, WrapMode, wrap};

    use super::*;

    /// Counts what reached it; asks for a frame on every message and wakes
    /// at `wake_at` when set.
    #[derive(Default)]
    struct Probe {
        draws: usize,
        inputs: usize,
        wake_at: Option<Instant>,
    }

    impl Application for Probe {
        type Message = u32;

        fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {
            self.inputs += 1;
        }

        fn update(&mut self, _message: u32, cx: &mut EventCx<'_>) {
            cx.request_redraw();
        }

        fn draw(&mut self, _frame: &mut Frame<'_>, _theme: &Theme) {
            self.draws += 1;
        }

        fn about_to_wait(&mut self, _cx: &mut EventCx<'_>) -> Option<Instant> {
            self.wake_at.take()
        }
    }

    fn driver(start: Instant) -> Driver<Probe, Screen<Vec<u8>>> {
        let screen = Screen::new(Vec::new(), Size::new(10, 3), ColorDepth::TrueColor);
        let mut driver = Driver::new(
            Probe::default(),
            screen,
            Clock::Manual(start),
            DEFAULT_FRAME_INTERVAL,
        );
        driver.turn().unwrap();
        driver
    }

    #[test]
    fn test_no_redraw_request_means_no_frame() {
        let start = Instant::now();
        let mut driver = driver(start);
        assert_eq!(driver.frames_drawn(), 1, "the first turn draws");
        driver.clock_mut().advance(Duration::from_secs(1));
        driver.input(Input::FocusGained);
        assert_eq!(driver.turn().unwrap(), None);
        assert_eq!(driver.frames_drawn(), 1);
        assert_eq!(driver.app().inputs, 1);
    }

    #[test]
    fn test_many_messages_inside_one_interval_produce_one_frame() {
        let start = Instant::now();
        let mut driver = driver(start);
        for message in 0..5 {
            driver.clock_mut().advance(DEFAULT_FRAME_INTERVAL / 10);
            driver.message(message);
            let next = driver.turn().unwrap();
            assert_eq!(
                next,
                Some(start + DEFAULT_FRAME_INTERVAL),
                "waits for the interval"
            );
        }
        assert_eq!(driver.frames_drawn(), 1);
        driver.clock_mut().advance(DEFAULT_FRAME_INTERVAL);
        driver.turn().unwrap();
        assert_eq!(driver.frames_drawn(), 2, "one frame for all five");
    }

    #[test]
    fn test_wake_the_app_withdrew_does_not_draw_a_frame() {
        let start = Instant::now();
        let screen = Screen::new(Vec::new(), Size::new(4, 1), ColorDepth::TrueColor);
        let probe = Probe {
            wake_at: Some(start + Duration::from_secs(1)),
            ..Probe::default()
        };
        let mut driver = Driver::new(probe, screen, Clock::Manual(start), Duration::ZERO);
        driver.turn().unwrap();
        driver.message(7);
        assert_eq!(
            driver.turn().unwrap(),
            None,
            "the second frame asked for no wake"
        );
        driver.clock_mut().advance(Duration::from_secs(1));
        driver.turn().unwrap();
        assert_eq!(driver.frames_drawn(), 2);
    }

    #[test]
    fn test_loop_wakes_at_the_instant_about_to_wait_returned() {
        let start = Instant::now();
        let screen = Screen::new(Vec::new(), Size::new(4, 1), ColorDepth::TrueColor);
        let wake = start + Duration::from_millis(500);
        let probe = Probe {
            wake_at: Some(wake),
            ..Probe::default()
        };
        let mut driver = Driver::new(probe, screen, Clock::Manual(start), DEFAULT_FRAME_INTERVAL);
        assert_eq!(driver.turn().unwrap(), Some(wake));
        driver.clock_mut().advance(Duration::from_millis(499));
        driver.turn().unwrap();
        assert_eq!(driver.frames_drawn(), 1, "not yet");
        driver.clock_mut().advance(Duration::from_millis(1));
        driver.turn().unwrap();
        assert_eq!(driver.frames_drawn(), 2);
    }

    #[test]
    fn test_resize_invalidates_the_screen_and_redraws() {
        let start = Instant::now();
        let mut driver = driver(start);
        driver.screen_mut().writer_mut().clear();
        driver.clock_mut().advance(Duration::from_secs(1));
        driver.input(Input::Resized(Size::new(20, 5)));
        driver.turn().unwrap();
        assert_eq!(driver.frames_drawn(), 2);
        assert_eq!(driver.screen().size(), Size::new(20, 5));
        let written = String::from_utf8_lossy(driver.screen().writer());
        assert!(written.contains("\x1b[2J"), "a full repaint clears first");
    }

    #[test]
    fn test_effects_are_written_after_the_frame() {
        struct Copier;
        impl Application for Copier {
            type Message = ();
            fn handle(&mut self, _input: &Input, cx: &mut EventCx<'_>) {
                cx.push(Effect::SetTitle("hi".into()));
            }
            fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}
            fn draw(&mut self, _frame: &mut Frame<'_>, _theme: &Theme) {}
        }
        let screen = Screen::new(Vec::new(), Size::new(4, 1), ColorDepth::TrueColor);
        let mut driver = Driver::new(
            Copier,
            screen,
            Clock::Manual(Instant::now()),
            DEFAULT_FRAME_INTERVAL,
        );
        driver.turn().unwrap();
        driver.screen_mut().writer_mut().clear();
        driver.input(Input::FocusGained);
        assert!(driver.screen().writer().is_empty(), "queued, not written");
        driver.turn().unwrap();
        assert!(String::from_utf8_lossy(driver.screen().writer()).contains("\x1b]0;hi"));
    }

    /// Gives the terminal up on any input, noting that the work ran.
    struct Suspender(Arc<AtomicBool>);

    impl Application for Suspender {
        type Message = ();

        fn handle(&mut self, _input: &Input, cx: &mut EventCx<'_>) {
            let ran = Arc::clone(&self.0);
            cx.suspend(move || ran.store(true, Ordering::Relaxed));
        }

        fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}

        fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
            frame.draw_str(frame.area(), "live", theme.style(Role::Text));
        }

        fn measure(&self, _width: u16) -> usize {
            2
        }
    }

    #[test]
    fn test_suspended_work_runs_once_then_the_title_size_and_screen_come_back() {
        let ran = Arc::new(AtomicBool::new(false));
        let screen = Screen::new(Vec::new(), Size::new(10, 1), ColorDepth::TrueColor);
        let clock = Clock::Manual(Instant::now());
        let app = Suspender(Arc::clone(&ran));
        let mut driver = Driver::new(app, screen, clock, Duration::ZERO);
        driver.push(Effect::SetTitle("mine".into()));
        driver.turn().unwrap();
        driver.input(Input::FocusGained);
        assert!(driver.wants_suspend());
        assert!(!ran.load(Ordering::Relaxed), "not while handling input");
        driver.screen_mut().writer_mut().clear();
        driver
            .suspend_through(|work| {
                work();
                Ok(Size::new(12, 2))
            })
            .unwrap();
        assert!(ran.load(Ordering::Relaxed));
        assert_eq!(driver.screen().size(), Size::new(12, 2));
        driver.suspensions.clear();
        driver.turn().unwrap();
        let written = String::from_utf8_lossy(driver.screen().writer());
        assert!(written.contains("live"), "repainted in full");
        assert!(written.contains("\x1b]0;mine"), "the title is set again");
    }

    #[test]
    fn test_an_inline_region_is_erased_before_other_work_gets_the_terminal() {
        let screen = InlineScreen::new(
            Vec::new(),
            Size::new(10, 20),
            ColorDepth::TrueColor,
            InlineOptions { max_rows: 8 },
        );
        let clock = Clock::Manual(Instant::now());
        let app = Suspender(Arc::default());
        let mut driver = Driver::new(app, screen, clock, Duration::ZERO);
        driver.turn().unwrap();
        driver.input(Input::FocusGained);
        driver.screen_mut().writer_mut().clear();
        driver.suspend_through(|_| Ok(Size::new(10, 20))).unwrap();
        let written = String::from_utf8_lossy(driver.screen().writer()).into_owned();
        assert_eq!(written, "\x1b[1A\x1b[1G\x1b[J");
        driver.screen_mut().writer_mut().clear();
        driver.turn().unwrap();
        let written = String::from_utf8_lossy(driver.screen().writer()).into_owned();
        assert!(written.contains("live"));
        assert!(
            !written.contains('A'),
            "never climbs over what the work wrote"
        );
    }

    #[test]
    fn test_a_terminal_without_colours_gets_none_but_shows_the_selection() {
        /// Draws one selected word, and a white picture under it.
        struct Selected(Image);
        impl Application for Selected {
            type Message = ();
            fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}
            fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}
            fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
                let (word, picture) = frame.area().split_top(1);
                frame.draw_str(word, "pick", theme.style(Role::Selection));
                frame.draw_image(picture, &self.0);
            }
        }
        let white = Image::from_rgba(1, 1, vec![255; 4]).unwrap();
        let screen = Screen::new(Vec::new(), Size::new(4, 2), ColorDepth::Monochrome);
        let clock = Clock::Manual(Instant::now());
        let mut driver = Driver::new(Selected(white), screen, clock, Duration::ZERO);
        driver.turn().unwrap();
        let written = String::from_utf8_lossy(driver.screen().writer());
        assert!(written.contains("\x1b[0;7mpick"), "{written:?}");
        assert!(
            written.contains("@@@@"),
            "the picture is not one flat block"
        );
    }

    #[test]
    fn test_effect_pushed_between_turns_is_written_without_a_frame() {
        let screen = Screen::new(Vec::new(), Size::new(4, 1), ColorDepth::TrueColor);
        let clock = Clock::Manual(Instant::now());
        let mut driver = Driver::new(Probe::default(), screen, clock, Duration::ZERO);
        driver.turn().unwrap();
        driver.screen_mut().writer_mut().clear();
        driver.push(Effect::SetTitle("busy".into()));
        driver.turn().unwrap();
        assert_eq!(*driver.screen().writer(), osc::title_sequence("busy"));
        assert_eq!(driver.frames_drawn(), 1);
    }

    #[test]
    fn test_finish_draws_the_last_frame_and_writes_effects_queued_with_quit() {
        /// Copies, asks for a frame, and quits on any input.
        struct Quitter;
        impl Application for Quitter {
            type Message = ();
            fn handle(&mut self, _input: &Input, cx: &mut EventCx<'_>) {
                cx.push(Effect::Copy("bye".into()));
                cx.request_redraw();
                cx.quit();
            }
            fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}
            fn draw(&mut self, _frame: &mut Frame<'_>, _theme: &Theme) {}
        }
        let screen = Screen::new(Vec::new(), Size::new(4, 1), ColorDepth::TrueColor);
        let mut driver = Driver::new(
            Quitter,
            screen,
            Clock::Manual(Instant::now()),
            DEFAULT_FRAME_INTERVAL,
        );
        driver.turn().unwrap();
        driver.screen_mut().writer_mut().clear();
        driver.input(Input::FocusGained);
        assert!(driver.should_quit());
        driver.finish().unwrap();
        assert_eq!(driver.frames_drawn(), 2, "draws inside the frame interval");
        let written = String::from_utf8_lossy(driver.screen().writer());
        assert!(written.contains("]52;c;"), "the copy reached the terminal");
    }

    #[test]
    fn test_pump_input_stops_on_a_poll_timeout_once_told_to() {
        /// The reads after which the test gives up, so a pump ignoring the
        /// stop flag fails instead of spinning forever.
        const MAX_READS: usize = 10;
        let (sender, receiver) = mpsc::channel::<LoopEvent<()>>();
        let stop = AtomicBool::new(false);
        let mut reads = 0;
        pump_input(
            |timeout| {
                assert_eq!(timeout, INPUT_POLL);
                reads += 1;
                assert!(reads <= MAX_READS, "kept reading after the stop");
                match reads {
                    1 => Ok(Some(Input::FocusGained)),
                    _ => {
                        stop.store(true, Ordering::Relaxed);
                        Ok(None)
                    }
                }
            },
            &sender,
            &stop,
        );
        assert_eq!(reads, 2, "stopped on the first timeout after the flag");
        assert!(matches!(
            receiver.try_recv(),
            Ok(LoopEvent::Input(Input::FocusGained))
        ));
        assert!(receiver.try_recv().is_err(), "nothing else was posted");
    }

    #[test]
    fn test_application_measure_sets_the_live_region_height_each_frame() {
        /// Wants as many rows as the last message said.
        struct Tall(u16);
        impl Application for Tall {
            type Message = u16;
            fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}
            fn update(&mut self, rows: u16, cx: &mut EventCx<'_>) {
                self.0 = rows;
                cx.request_redraw();
            }
            fn draw(&mut self, _frame: &mut Frame<'_>, _theme: &Theme) {}
            fn measure(&self, _width: u16) -> usize {
                usize::from(self.0)
            }
        }
        let screen = InlineScreen::new(
            Vec::new(),
            Size::new(10, 20),
            ColorDepth::TrueColor,
            InlineOptions { max_rows: 8 },
        );
        let mut driver = Driver::new(
            Tall(3),
            screen,
            Clock::Manual(Instant::now()),
            Duration::ZERO,
        );
        driver.turn().unwrap();
        assert_eq!(driver.screen().last_frame().size(), Size::new(10, 3));
        driver.message(5);
        driver.turn().unwrap();
        assert_eq!(driver.screen().last_frame().size(), Size::new(10, 5));
        driver.message(30);
        driver.turn().unwrap();
        assert_eq!(
            driver.screen().last_frame().size(),
            Size::new(10, 8),
            "capped by the options"
        );
    }

    #[test]
    fn test_rows_committed_while_drawing_reach_the_scrollback_and_the_height_settles() {
        /// Commits one line on its first frame and then wants one row.
        struct Committer(bool);
        impl Application for Committer {
            type Message = ();
            fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}
            fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}
            fn draw(&mut self, frame: &mut Frame<'_>, _theme: &Theme) {
                if !self.0 {
                    let text = Text::raw("done");
                    let layout = wrap(&text, 10, WrapMode::Word);
                    self.0 = frame.commit(&CachedBlock { layout, text }, 0);
                }
            }
            fn measure(&self, _width: u16) -> usize {
                match self.0 {
                    true => 1,
                    false => 4,
                }
            }
        }
        let screen = InlineScreen::new(
            Vec::new(),
            Size::new(10, 20),
            ColorDepth::TrueColor,
            InlineOptions { max_rows: 8 },
        );
        let mut driver = Driver::new(
            Committer(false),
            screen,
            Clock::Manual(Instant::now()),
            Duration::ZERO,
        );
        driver.turn().unwrap();
        assert_eq!(driver.screen().committed_rows(), 1);
        assert_eq!(
            driver.screen().last_frame().size().height,
            1,
            "the second pass took the measure after the commit"
        );
        assert_eq!(driver.frames_drawn(), 1);
    }
}
