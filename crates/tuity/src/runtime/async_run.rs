//! The event loop for an async app: one task waits for input, messages,
//! and the next frame at once, on whatever async runtime polls it.

use std::future::{Future, poll_fn};
use std::io;
use std::pin::{Pin, pin};
use std::task::Poll;
use std::time::{Duration, Instant};

use futures_core::Stream;

use crate::backend::{
    Surface, TerminalError, TerminalSession, Viewport, color_depth_from_env, input_stream,
};
use crate::input::Input;
use crate::ui::Application;

use super::{Clock, Driver, RunOptions, fullscreen_screen, inline_screen, plain_screen};

// ========================================================================
// Data Structures
// ========================================================================

/// What the loop waited for.
enum Awaited<M> {
    /// The time of the next turn came.
    Due,
    /// Input from the terminal.
    Input(Input),
    /// The terminal has no more input.
    InputEnded,
    /// Reading the terminal failed.
    InputFailed(TerminalError),
    /// A message for the app.
    Message(M),
}

// ========================================================================
// Functions
// ========================================================================

/// Runs `app` in a terminal session until it quits, and returns it: the
/// async counterpart of [`run`](super::run). `messages` are handed to the
/// app as they come, and the app runs on after the last. `sleep` waits as
/// long as it is told, as `tokio::time::sleep` does, so any async runtime
/// will do.
///
/// Work handed to [`EventCx::suspend`](crate::ui::EventCx::suspend) blocks
/// the thread until it returns. Dropping the future restores the terminal.
pub async fn run_async<A: Application, D: Future<Output = ()>>(
    options: RunOptions,
    app: A,
    messages: impl Stream<Item = A::Message>,
    sleep: impl Fn(Duration) -> D,
) -> Result<A, TerminalError> {
    let session = TerminalSession::enter(options.session)?;
    let (size, depth) = (session.size()?, color_depth_from_env());
    let out = io::stdout();
    match options.viewport {
        Viewport::Fullscreen => {
            let screen = fullscreen_screen(out, size, depth, options);
            run_on(screen, session, options, app, messages, sleep).await
        }
        Viewport::Inline(inline) => {
            let screen = inline_screen(out, size, depth, options, inline);
            run_on(screen, session, options, app, messages, sleep).await
        }
        Viewport::Plain => {
            run_on(
                plain_screen(out, size),
                session,
                options,
                app,
                messages,
                sleep,
            )
            .await
        }
    }
}

/// Runs `app` on `screen` until it quits, leaves the screen, and returns
/// the app.
async fn run_on<A: Application, S: Surface, D: Future<Output = ()>>(
    screen: S,
    mut session: TerminalSession,
    options: RunOptions,
    app: A,
    messages: impl Stream<Item = A::Message>,
    sleep: impl Fn(Duration) -> D,
) -> Result<A, TerminalError> {
    let mut driver = Driver::new(app, screen, Clock::System, options.frame_interval);
    let suspend = |driver: &mut Driver<A, S>| driver.suspend(&mut session);
    let result = run_loop(&mut driver, pin!(messages), sleep, input_stream, suspend).await;
    let result = result.and_then(|()| driver.finish());
    driver.screen.leave()?;
    result.map(|()| driver.app)
}

/// Turns `driver` and feeds it input and `messages` until the app quits or
/// the input ends. Input is read from what `open_input` opens, which is
/// dropped while `suspend` lends the terminal to other work.
async fn run_loop<A, S, I, D>(
    driver: &mut Driver<A, S>,
    mut messages: Pin<&mut impl Stream<Item = A::Message>>,
    sleep: impl Fn(Duration) -> D,
    mut open_input: impl FnMut() -> I,
    mut suspend: impl FnMut(&mut Driver<A, S>) -> Result<(), TerminalError>,
) -> Result<(), TerminalError>
where
    A: Application,
    S: Surface,
    I: Stream<Item = Result<Input, TerminalError>> + Unpin,
    D: Future<Output = ()>,
{
    let mut input = open_input();
    let mut has_messages = true;
    while !driver.should_quit() {
        let next = driver.turn()?;
        if driver.wants_suspend() {
            drop(input);
            suspend(driver)?;
            input = open_input();
            continue;
        }
        let left = next.map(|at| at.saturating_duration_since(Instant::now()));
        let mut timer = pin!(left.map(&sleep));
        // Input goes first, so a flood of messages cannot hold up a key.
        let awaited = poll_fn(|cx| {
            if let Poll::Ready(read) = Pin::new(&mut input).poll_next(cx) {
                return Poll::Ready(match read {
                    Some(Ok(input)) => Awaited::Input(input),
                    Some(Err(error)) => Awaited::InputFailed(error),
                    None => Awaited::InputEnded,
                });
            }
            if has_messages {
                match messages.as_mut().poll_next(cx) {
                    Poll::Ready(Some(message)) => return Poll::Ready(Awaited::Message(message)),
                    Poll::Ready(None) => has_messages = false,
                    Poll::Pending => {}
                }
            }
            match timer.as_mut().as_pin_mut() {
                Some(timer) => timer.poll(cx).map(|()| Awaited::Due),
                None => Poll::Pending,
            }
        });
        match awaited.await {
            Awaited::Due => {}
            Awaited::Input(input) => driver.input(input),
            Awaited::InputEnded => return Ok(()),
            Awaited::InputFailed(error) => return Err(error),
            Awaited::Message(message) => driver.message(message),
        }
    }
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Context;

    use tokio::runtime::Builder;
    use tokio::sync::mpsc;
    use tokio::time;
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;
    use crate::backend::Screen;
    use crate::geometry::Size;
    use crate::key::{Key, KeyCode};
    use crate::style::{ColorDepth, Theme};
    use crate::ui::{EventCx, Frame};

    const SIZE: Size = Size::new(10, 2);
    /// Long enough for the loop to have taken every message.
    const PAUSE: Duration = Duration::from_millis(30);

    /// Adds up its messages; `s` asks for the terminal, `q` quits.
    #[derive(Default)]
    struct Sum {
        suspended: Arc<AtomicBool>,
        total: u32,
    }

    impl Application for Sum {
        type Message = u32;

        fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
            let Input::Key(key) = input else { return };
            match key.code {
                KeyCode::Char('s') => {
                    let suspended = Arc::clone(&self.suspended);
                    cx.suspend(move || suspended.store(true, Ordering::Relaxed));
                }
                KeyCode::Char('q') => cx.quit(),
                _ => {}
            }
        }

        fn update(&mut self, message: u32, cx: &mut EventCx<'_>) {
            self.total += message;
            cx.request_redraw();
        }

        fn draw(&mut self, _frame: &mut Frame<'_>, _theme: &Theme) {}
    }

    /// Input typed ahead, counting how many readers are open.
    struct Typed {
        keys: Rc<Cell<&'static str>>,
        open: Rc<Cell<usize>>,
    }

    impl Stream for Typed {
        type Item = Result<Input, TerminalError>;

        fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            let mut keys = self.keys.get().chars();
            let key = keys.next().map(|key| Ok(Input::Key(Key::char(key))));
            self.keys.set(keys.as_str());
            Poll::Ready(key)
        }
    }

    impl Drop for Typed {
        fn drop(&mut self) {
            self.open.set(self.open.get() - 1);
        }
    }

    fn driver() -> Driver<Sum, Screen<Vec<u8>>> {
        let screen = Screen::new(Vec::new(), SIZE, ColorDepth::TrueColor);
        Driver::new(Sum::default(), screen, Clock::System, Duration::ZERO)
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(future)
    }

    #[test]
    fn test_the_app_runs_on_after_its_last_message() {
        let mut driver = driver();
        block_on(async {
            let (keys, typed) = mpsc::channel(1);
            let mut typed = Some(ReceiverStream::new(typed));
            let open = || typed.take().expect("opened once");
            let messages = pin!(tokio_stream::iter([1, 2, 4]));
            let looped = run_loop(&mut driver, messages, time::sleep, open, |_| Ok(()));
            let user = async {
                time::sleep(PAUSE).await;
                keys.send(Ok(Input::Key(Key::char('q')))).await
            };
            let (looped, sent) = tokio::join!(looped, user);
            looped.unwrap();
            assert!(sent.is_ok(), "the loop still read input");
        });
        assert!(driver.should_quit());
        assert_eq!(driver.app().total, 7);
    }

    #[test]
    fn test_no_reader_is_open_while_the_terminal_is_lent() {
        let mut driver = driver();
        let keys = Rc::new(Cell::new("sq"));
        let open = Rc::new(Cell::new(0));
        let open_input = || {
            open.set(open.get() + 1);
            Typed {
                keys: Rc::clone(&keys),
                open: Rc::clone(&open),
            }
        };
        let suspend = |driver: &mut Driver<Sum, _>| {
            assert_eq!(open.get(), 0);
            driver.suspend_through(|work| {
                work();
                Ok(SIZE)
            })
        };
        let messages = pin!(tokio_stream::pending());
        block_on(run_loop(
            &mut driver,
            messages,
            time::sleep,
            open_input,
            suspend,
        ))
        .unwrap();
        assert!(driver.app().suspended.load(Ordering::Relaxed));
        assert!(driver.should_quit(), "input is read again afterwards");
    }
}
