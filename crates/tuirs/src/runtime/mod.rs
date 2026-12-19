//! The event loop. [`Driver`] is the loop's body over any input source and
//! writer: it takes inputs and messages, and each [`Driver::turn`] draws a
//! frame when something asked for one and the frame interval has passed,
//! then says when it next needs to run. [`run`] wraps it with a real
//! terminal session and input reader; an async app drives a [`Driver`]
//! from its own `select!` instead, so tuirs needs no async runtime.

use std::io::{self, Stdout, Write};
use std::mem;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::app::{
    Application, ClickCounter, Effect, EventCx, EventState, FocusTree, Frame, Overlay,
};
use crate::backend::{
    Input, InputReader, Screen, SessionOptions, TerminalError, TerminalSession,
    color_depth_from_env, osc,
};

// ========================================================================
// Constants
// ========================================================================

/// The shortest time between two frames unless [`RunOptions`] says otherwise.
pub const DEFAULT_FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// How long the input thread waits for input before checking whether the
/// loop is still listening.
const INPUT_POLL: Duration = Duration::from_millis(100);

// ========================================================================
// Data Structures
// ========================================================================

/// How [`run`] runs an app.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunOptions {
    /// The shortest time between two frames.
    pub frame_interval: Duration,
    /// The terminal features the session turns on.
    pub session: SessionOptions,
}

/// Posts messages to a running app from any thread.
#[derive(Debug)]
pub struct Waker<M> {
    /// Where the loop reads events from.
    sender: Sender<LoopEvent<M>>,
}

/// The loop's body, over an app and a screen.
#[derive(Debug)]
pub struct Driver<A: Application, W: Write> {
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
    screen: Screen<W>,
    /// When the app asked to run next.
    wake: Option<Instant>,
    /// The effects written, when recorded.
    written: Vec<Effect>,
}

/// Where a [`Driver`] reads the time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Clock {
    /// A clock that moves only when advanced, for tests.
    Manual(Instant),
    /// The system's clock.
    System,
}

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

impl<A: Application, W: Write> Driver<A, W> {
    /// A driver of `app` drawing on `screen` with time from `clock`, no
    /// two frames closer than `frame_interval`. The first turn draws.
    pub fn new(app: A, screen: Screen<W>, clock: Clock, frame_interval: Duration) -> Self {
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
        let mut cx = EventCx::new(&mut state, &mut self.focus);
        self.app.handle(&input, &mut cx);
        self.absorb(state);
    }

    /// Hands `message` to the app.
    pub fn message(&mut self, message: A::Message) {
        let mut state = EventState::new(self.clock.now(), self.screen.size());
        let mut cx = EventCx::new(&mut state, &mut self.focus);
        self.app.update(message, &mut cx);
        self.absorb(state);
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

    /// The app.
    pub fn app(&mut self) -> &mut A {
        &mut self.app
    }

    /// Whether the app asked to quit.
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// The screen.
    pub fn screen(&self) -> &Screen<W> {
        &self.screen
    }

    /// The screen, to change.
    pub fn screen_mut(&mut self) -> &mut Screen<W> {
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

    /// Draws one frame at `now`.
    fn draw(&mut self, now: Instant) -> Result<(), TerminalError> {
        let theme = self.app.theme();
        let buffer = self.screen.begin_frame();
        self.focus.begin_frame();
        let mut frame = Frame::new(buffer, &mut self.overlay, &mut self.focus, now);
        self.app.draw(&mut frame, &theme);
        frame.finish();
        self.focus.end_frame();
        self.screen.present()?;
        self.frames += 1;
        self.last_frame = Some(now);
        self.dirty = false;
        let mut state = EventState::new(now, self.screen.size());
        let mut cx = EventCx::new(&mut state, &mut self.focus);
        let wake = self.app.about_to_wait(&mut cx);
        self.absorb(state);
        self.wake = wake;
        Ok(())
    }

    /// Takes in what a handler asked for.
    fn absorb(&mut self, state: EventState) {
        self.dirty |= state.redraw;
        self.quit |= state.quit;
        self.queued.extend(state.effects);
    }

    /// Writes the queued effects outside the cell grid.
    fn write_effects(&mut self) -> Result<(), TerminalError> {
        for effect in mem::take(&mut self.queued) {
            self.screen
                .write_raw(&effect_sequence(&effect, self.in_tmux))?;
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
            session: SessionOptions::default(),
        }
    }
}

// ========================================================================
// Waker Implementations
// ========================================================================

impl<M: Send> Waker<M> {
    /// Posts `message` to the app; `false` once the loop has ended.
    pub fn send(&self, message: M) -> bool {
        self.sender.send(LoopEvent::Message(message)).is_ok()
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
    let session = TerminalSession::enter(options.session)?;
    let screen = Screen::new(io::stdout(), session.size()?, color_depth_from_env());
    let mut driver = Driver::new(app, screen, Clock::System, options.frame_interval);
    spawn_input_thread(sender);
    let result = run_loop(&mut driver, &receiver);
    drop(session);
    result.map(|()| driver.app)
}

/// Turns `driver` and feeds it events until the app quits.
fn run_loop<A: Application>(
    driver: &mut Driver<A, Stdout>,
    receiver: &Receiver<LoopEvent<A::Message>>,
) -> Result<(), TerminalError> {
    while !driver.should_quit() {
        let next = driver.turn()?;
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

/// Reads terminal input on its own thread and posts it to the loop, until
/// the loop stops listening.
fn spawn_input_thread<M: Send + 'static>(sender: Sender<LoopEvent<M>>) {
    thread::spawn(move || {
        let mut reader = InputReader::new();
        loop {
            let event = match reader.read(Some(INPUT_POLL)) {
                Ok(Some(input)) => LoopEvent::Input(input),
                Ok(None) => continue,
                Err(error) => LoopEvent::InputFailed(error),
            };
            let failed = matches!(event, LoopEvent::InputFailed(_));
            if sender.send(event).is_err() || failed {
                return;
            }
        }
    });
}

/// The bytes that carry out `effect`.
fn effect_sequence(effect: &Effect, in_tmux: bool) -> Vec<u8> {
    match effect {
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

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use tuirs_core::geometry::Size;
    use tuirs_core::style::ColorDepth;

    use super::*;
    use crate::app::Theme;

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

    fn driver(start: Instant) -> Driver<Probe, Vec<u8>> {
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
        assert_eq!(driver.turn().unwrap(), None, "the second frame asked for no wake");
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
}
