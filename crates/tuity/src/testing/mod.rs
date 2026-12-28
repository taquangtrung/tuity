//! Headless testing, behind the `testing` feature: [`TestWindow`] runs an
//! app on an in-memory screen with a clock that moves only when told, so a
//! test sends keys by notation, clicks, drags, and advances time, then
//! reads back each cell; [`TreeWindow`] does the same for a view app,
//! finding controls by the text they show; [`draw_widget`] draws one
//! widget alone, and [`render_svg`] makes a picture of a frame.

mod svg;
mod tree;

use std::mem;
use std::time::{Duration, Instant};

use crate::cell::{Cell, CellBuffer, CellWidth, Cursor};
use crate::geometry::{Point, Size};
use crate::key::{Key, Mods, parse_sequence};
use crate::style::{ColorDepth, Role, Theme};
use crate::text::width;

use crate::backend::{InlineOptions, InlineScreen, Screen, Surface};
use crate::input::{ButtonInput, Input, PointerButton, PointerMove, WheelInput};
use crate::runtime::{Clock, Driver};
use crate::ui::{Application, Effect, FocusTree, Frame, Overlay, Widget};

pub use svg::render_svg;
pub use tree::TreeWindow;

// ========================================================================
// Data Structures
// ========================================================================

/// An app running on an in-memory screen, driven by the test: fullscreen
/// by default, or inline from [`TestWindow::inline`].
#[derive(Debug)]
pub struct TestWindow<A: Application, S: Surface<Writer = Vec<u8>> = Screen<Vec<u8>>> {
    /// The loop, drawing every frame asked for at once.
    driver: Driver<A, S>,
    /// The effects written so far and not yet taken.
    effects: Vec<Effect>,
    /// The bytes written so far and not yet taken.
    output: Vec<u8>,
}

// ========================================================================
// TestWindow Implementations
// ========================================================================

impl<A: Application> TestWindow<A> {
    /// `app` on a fullscreen terminal of `size`, its first frame drawn.
    pub fn new(app: A, size: Size) -> Self {
        Self::on(app, Screen::new(Vec::new(), size, ColorDepth::TrueColor))
    }
}

impl<A: Application> TestWindow<A, InlineScreen<Vec<u8>>> {
    /// `app` in an inline viewport of a terminal of `size`, its first
    /// frame drawn. [`TestWindow::frame`] is the live region; what was
    /// committed to scrollback is in [`TestWindow::take_output`].
    pub fn inline(app: A, size: Size, options: InlineOptions) -> Self {
        Self::on(
            app,
            InlineScreen::new(Vec::new(), size, ColorDepth::TrueColor, options),
        )
    }

    /// The rows committed to scrollback so far.
    pub fn committed_rows(&self) -> usize {
        self.driver.screen().committed_rows()
    }
}

impl<A: Application, S: Surface<Writer = Vec<u8>>> TestWindow<A, S> {
    /// `app` on `screen`, its first frame drawn.
    fn on(app: A, screen: S) -> Self {
        let mut driver = Driver::new(app, screen, Clock::Manual(Instant::now()), Duration::ZERO);
        driver.record_effects();
        let mut window = Self {
            driver,
            effects: Vec::new(),
            output: Vec::new(),
        };
        window.settle();
        window
    }

    /// The app.
    pub fn app(&self) -> &A {
        self.driver.app()
    }

    /// The app, to change.
    pub fn app_mut(&mut self) -> &mut A {
        self.driver.app_mut()
    }

    /// Presses each key of `notation` (`"C-x C-s"`, `"<c-x>"`, `"g g"`).
    ///
    /// # Panics
    ///
    /// When `notation` is not valid key notation.
    pub fn key(&mut self, notation: &str) -> &mut Self {
        let sequence = parse_sequence(notation).unwrap_or_else(|error| panic!("{error}"));
        for key in sequence.keys() {
            self.send_input(Input::Key(*key));
        }
        self
    }

    /// Types `text`, one key per character.
    pub fn type_text(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            self.send_input(Input::Key(Key::char(c)));
        }
        self
    }

    /// Pastes `text` in one bracketed paste.
    pub fn paste(&mut self, text: &str) -> &mut Self {
        self.send_input(Input::Paste(text.to_owned()))
    }

    /// Presses and releases the left button at `point`.
    pub fn click(&mut self, point: Point) -> &mut Self {
        self.send_input(button(point, true));
        self.send_input(button(point, false))
    }

    /// Presses and releases the right button at `point`.
    pub fn right_click(&mut self, point: Point) -> &mut Self {
        self.send_input(button_of(PointerButton::Right, point, true))
            .send_input(button_of(PointerButton::Right, point, false))
    }

    /// Presses at `from`, drags to `to`, and releases there.
    pub fn drag(&mut self, from: Point, to: Point) -> &mut Self {
        self.send_input(button(from, true));
        self.send_input(Input::PointerMoved(PointerMove {
            button: Some(PointerButton::Left),
            mods: Mods::NONE,
            position: to,
        }));
        self.send_input(button(to, false))
    }

    /// Moves the pointer to `point` with no button held, as a terminal
    /// reporting [`MouseMode::AllMotion`](crate::backend::MouseMode) does.
    pub fn hover(&mut self, point: Point) -> &mut Self {
        self.send_input(Input::PointerMoved(PointerMove {
            button: None,
            mods: Mods::NONE,
            position: point,
        }))
    }

    /// Turns the wheel `rows` rows at `point`; positive scrolls down.
    pub fn wheel(&mut self, point: Point, rows: i16) -> &mut Self {
        self.send_input(Input::Wheel(WheelInput {
            cols: 0,
            mods: Mods::NONE,
            position: point,
            rows,
        }))
    }

    /// Resizes the screen to `size`.
    pub fn resize(&mut self, size: Size) -> &mut Self {
        self.send_input(Input::Resized(size))
    }

    /// Sends any input.
    pub fn send_input(&mut self, input: Input) -> &mut Self {
        self.driver.input(input);
        self.settle();
        self
    }

    /// Sends `inputs` in one batch, as the loop handles input that queued
    /// up while it was busy: no frame is drawn until the last is handled.
    pub fn send_batch(&mut self, inputs: impl IntoIterator<Item = Input>) -> &mut Self {
        for input in inputs {
            self.driver.input(input);
        }
        self.settle();
        self
    }

    /// Posts `message` as a [`Waker`](crate::runtime::Waker) would.
    pub fn send(&mut self, message: A::Message) -> &mut Self {
        self.driver.message(message);
        self.settle();
        self
    }

    /// Moves the clock on by `by` and runs the wake-ups that came due.
    pub fn advance(&mut self, by: Duration) -> &mut Self {
        self.driver.clock_mut().advance(by);
        self.settle();
        self
    }

    /// The cell at `point` of the last frame.
    ///
    /// # Panics
    ///
    /// When `point` is outside the screen.
    pub fn cell(&self, point: Point) -> &Cell {
        self.frame()
            .get(point)
            .unwrap_or_else(|| panic!("{point:?} is off the screen"))
    }

    /// The text of each row of the last frame, trailing blanks trimmed.
    pub fn rows(&self) -> Vec<String> {
        let frame = self.frame();
        (0..frame.size().height)
            .map(|y| frame.row_text(y).trim_end().to_owned())
            .collect()
    }

    /// Where `text` first appears in the last frame, scanning rows top to
    /// bottom, as the cell its first character is drawn in.
    pub fn find(&self, text: &str) -> Option<Point> {
        self.find_all(text).next()
    }

    /// Where `text` appears, each place it starts, reading rows top to
    /// bottom and each row left to right.
    fn find_all<'t>(&'t self, text: &'t str) -> impl Iterator<Item = Point> + 't {
        let frame = self.frame();
        (0..frame.size().height).flat_map(move |y| {
            let row = row_symbols(frame, y);
            row.match_indices(text)
                .filter_map(|(start, _)| u16::try_from(width::width(&row[..start])).ok())
                .map(move |x| Point::new(x, y))
                .collect::<Vec<_>>()
        })
    }

    /// The first cell of `text` over a tab stop, where a press reaches a
    /// control; else where `text` first appears.
    fn find_control(&self, text: &str) -> Option<Point> {
        let columns = u16::try_from(width::width(text)).unwrap_or(u16::MAX);
        let focus = self.driver.focus();
        self.find_all(text)
            .find_map(|start| {
                (0..columns)
                    .map(|dx| Point::new(start.x.saturating_add(dx), start.y))
                    .find(|cell| focus.tab_stop_at(*cell).is_some())
            })
            .or_else(|| self.find(text))
    }

    /// The cursor of the last frame.
    pub fn cursor(&self) -> Option<Cursor> {
        self.frame().cursor()
    }

    /// The bytes written to the terminal since the last call.
    pub fn take_output(&mut self) -> Vec<u8> {
        mem::take(&mut self.output)
    }

    /// The effects written since the last call.
    pub fn effects(&mut self) -> Vec<Effect> {
        mem::take(&mut self.effects)
    }

    /// The frames drawn so far.
    pub fn frames_drawn(&self) -> usize {
        self.driver.frames_drawn()
    }

    /// Whether the app asked for the terminal with
    /// [`EventCx::suspend`](crate::ui::EventCx::suspend) and has not had it.
    pub fn wants_suspend(&self) -> bool {
        self.driver.wants_suspend()
    }

    /// Runs the work the app asked for the terminal for, which a window
    /// never does by itself: it may start a real editor.
    pub fn run_suspended(&mut self) -> &mut Self {
        let size = self.driver.screen().size();
        // Writing to memory does not fail.
        let _ = self.driver.suspend_through(|work| {
            work();
            Ok(size)
        });
        self.settle();
        self
    }

    /// Whether the app asked to quit.
    pub fn should_quit(&self) -> bool {
        self.driver.should_quit()
    }

    /// The last frame.
    pub fn frame(&self) -> &CellBuffer {
        self.driver.screen().last_frame()
    }

    /// Turns the driver until nothing more is due now.
    fn settle(&mut self) {
        let now = self.driver.clock_mut().now();
        while let Ok(Some(next)) = self.driver.turn() {
            if next > now {
                break;
            }
        }
        let written = mem::take(self.driver.screen_mut().writer_mut());
        self.output.extend(written);
        self.effects.extend(self.driver.take_written());
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Draws `widget` alone over the whole of a buffer of `size`.
pub fn draw_widget<W: Widget>(widget: &mut W, size: Size, theme: &Theme) -> CellBuffer {
    let mut buffer = CellBuffer::new(size);
    let mut overlay = Overlay::new();
    let mut focus = FocusTree::new();
    let mut frame = Frame::new(&mut buffer, &mut overlay, &mut focus, Instant::now())
        .with_link_style(theme.style(Role::Link));
    let area = frame.area();
    widget.draw(&mut frame, area, theme);
    frame.finish();
    buffer
}

/// The text of row `y` of `frame`, continuation cells left out.
fn row_symbols(frame: &CellBuffer, y: u16) -> String {
    frame
        .row(y)
        .iter()
        .filter(|cell| cell.width != CellWidth::Continuation)
        .map(|cell| cell.symbol.to_string())
        .collect()
}

/// A press or release of `button` at `point`.
fn button_of(button: PointerButton, point: Point, pressed: bool) -> Input {
    Input::PointerButton(ButtonInput {
        button,
        mods: Mods::NONE,
        position: point,
        pressed,
    })
}

/// A left button press or release at `point`.
fn button(point: Point, pressed: bool) -> Input {
    button_of(PointerButton::Left, point, pressed)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Rect;
    use crate::style::Style;

    use super::*;
    use crate::ui::{EventCx, WidgetId};

    /// Shows a greeting, the keys typed, and a tick after each wake-up;
    /// the greeting is a tab stop that counts clicks and types `~` when
    /// hovered.
    struct Demo {
        clicks: u8,
        ticks: u32,
        typed: String,
        wake: Option<Instant>,
    }

    const GREETING: WidgetId = WidgetId::new("greeting");

    impl Application for Demo {
        type Message = String;

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let typed = &mut self.typed;
            let clicks = &mut self.clicks;
            cx.dispatch(input, |id, input, cx| match (id == GREETING, input) {
                (true, Input::PointerButton(button)) if button.pressed => {
                    *clicks = cx.click_count();
                    cx.request_redraw();
                    true
                }
                (true, Input::PointerMoved(PointerMove { button: None, .. })) => {
                    typed.push('~');
                    cx.request_redraw();
                    true
                }
                (true, Input::Key(key)) => {
                    typed.push_str(&key.to_string());
                    cx.request_redraw();
                    true
                }
                _ => false,
            });
        }

        fn update(&mut self, message: String, cx: &mut EventCx<'_>) {
            self.typed = message;
            self.wake = Some(cx.now() + Duration::from_secs(1));
            cx.request_redraw();
        }

        fn draw(&mut self, frame: &mut Frame<'_>, _theme: &Theme) {
            frame.focus().register(GREETING, Rect::new(0, 0, 5, 1));
            frame.draw_str(Rect::new(0, 0, 10, 1), "hello", Style::new());
            let status = format!("{} {} {}", self.typed, self.clicks, self.ticks);
            frame.draw_str(Rect::new(0, 1, 20, 1), &status, Style::new());
        }

        fn about_to_wait(&mut self, cx: &mut EventCx<'_>) -> Option<Instant> {
            let due = self.wake.filter(|wake| *wake <= cx.now());
            if due.is_some() {
                self.ticks += 1;
                self.wake = None;
                cx.request_redraw();
            }
            self.wake
        }
    }

    fn window() -> TestWindow<Demo> {
        let demo = Demo {
            clicks: 0,
            ticks: 0,
            typed: String::new(),
            wake: None,
        };
        TestWindow::new(demo, Size::new(20, 3))
    }

    #[test]
    fn test_rows_returns_the_drawn_text_with_trailing_blanks_trimmed() {
        let window = window();
        assert_eq!(window.rows(), ["hello", " 0 0", ""]);
        assert_eq!(window.find("llo"), Some(Point::new(2, 0)));
        assert_eq!(window.frames_drawn(), 1);
    }

    #[test]
    fn test_advance_moves_the_clock_and_runs_due_wakeups() {
        let mut window = window();
        window.send("msg".into());
        assert_eq!(window.rows()[1], "msg 0 0");
        window.advance(Duration::from_millis(999));
        assert_eq!(window.rows()[1], "msg 0 0");
        window.advance(Duration::from_millis(1));
        assert_eq!(window.rows()[1], "msg 0 1");
    }

    #[test]
    fn test_click_goes_through_the_focus_tree_like_a_real_pointer_press() {
        let mut window = window();
        window.click(Point::new(1, 0)).click(Point::new(1, 0));
        assert_eq!(window.rows()[1], " 2 0", "a double click");
        window.key("x");
        assert_eq!(window.rows()[1], "x 2 0", "the click focused it");
        window.click(Point::new(15, 2)).key("y");
        assert_eq!(
            window.rows()[1],
            "xy 2 0",
            "a click elsewhere keeps the focus"
        );
    }

    #[test]
    fn test_hover_delivers_a_buttonless_move_to_the_widget_under_it() {
        let mut window = window();
        window.hover(Point::new(2, 0));
        assert_eq!(window.rows()[1], "~ 0 0");
        window.hover(Point::new(15, 2));
        assert_eq!(window.rows()[1], "~ 0 0", "nothing is under the pointer");
    }
}
