//! Pictures drawn with the terminal's own graphics where it has some, and
//! as cells elsewhere. The wheel scrolls, `h` covers part of them with a
//! box, and `q` quits. Run with `cargo run --example pictures`.

use tuity::backend::{TerminalError, TerminalTraits};
use tuity::geometry::Size;
use tuity::image::Image;
use tuity::key::{Key, KeyCode};
use tuity::runtime::RunOptions;
use tuity::style::Theme;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::picture;
use tuity::view::layout::Extent;
use tuity::view::{App, Element, column, layer, run_app, scroll, text};

// ========================================================================
// Constants
// ========================================================================

/// The pixels each side of a picture.
const SIDE: u32 = 256;

/// The rows each picture takes.
const ROWS: u16 = 14;

/// The size of the box covering them.
const BOX: Size = Size::new(18, 3);

/// The pixels each side of a square of the board.
const SQUARE: u32 = 32;

// ========================================================================
// Data Structures
// ========================================================================

/// Shows two pictures.
struct Album {
    /// A board of light and dark squares.
    board: Image,
    /// Whether the box covers them.
    covered: bool,
    /// Colours running into each other in a disc, clear around it.
    disc: Image,
    /// The colours the terminal's background asks for.
    theme: Theme,
}

// ========================================================================
// Album Implementations
// ========================================================================

impl Album {
    /// An album of pictures made here; an app would decode files instead.
    fn new(theme: Theme) -> Self {
        let light = [235, 220, 190, 255];
        let dark = [90, 60, 50, 255];
        Self {
            board: paint(|x, y| match (x / SQUARE + y / SQUARE) % 2 {
                0 => light,
                _ => dark,
            }),
            covered: false,
            disc: paint(|x, y| {
                let from_middle = |at: u32| i64::from(at) - i64::from(SIDE / 2);
                let distance = from_middle(x).pow(2) + from_middle(y).pow(2);
                let inside = distance < i64::from(SIDE / 2).pow(2);
                [x as u8, y as u8, 160, if inside { 255 } else { 0 }]
            }),
            theme,
        }
    }
}

impl App for Album {
    fn view(&self) -> Element<'_, Self> {
        let disc: Element<'_, Self> = picture(&self.disc).into();
        let board: Element<'_, Self> = picture(&self.board).into();
        let pictures = scroll(column([
            text(Line::raw("A disc:")),
            disc.height(Extent::Cells(ROWS)),
            text(Line::raw("A board:")),
            board.height(Extent::Cells(ROWS)),
        ]));
        let cover = text(Line::raw("A box over them")).bordered("Box");
        pictures
            .id("album")
            .overlay_if(self.covered, layer(cover, BOX))
    }

    fn key(&mut self, key: Key, cx: &mut EventCx<'_>) -> bool {
        match key.code {
            KeyCode::Char('h') => self.covered = !self.covered,
            KeyCode::Char('q') => cx.quit(),
            _ => return false,
        }
        true
    }

    fn theme(&self) -> Theme {
        self.theme.clone()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The picture whose pixel at each column and row is what `pixel` says.
fn paint(pixel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let points = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)));
    let bytes = points.flat_map(|(x, y)| pixel(x, y)).collect();
    Image::from_rgba(SIDE, SIDE, bytes).expect("four bytes for each pixel")
}

/// Runs the example until it quits.
fn main() -> Result<(), TerminalError> {
    let traits = TerminalTraits::probe();
    let theme = Theme::for_background(traits.background);
    let options = RunOptions::default().with_graphics(traits.graphics);
    run_app(options, |_waker| Album::new(theme))?;
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::testing::TreeWindow;

    use super::*;

    #[test]
    fn test_the_disc_is_clear_around_and_the_box_covers_it() {
        let size = Size::new(28, 30);
        let mut window = TreeWindow::new(Album::new(Theme::dark()), size);
        let rows = window.rows();
        for edge in [&rows[1], &rows[14]] {
            assert!(
                edge.starts_with("   ") && !edge.trim().is_empty(),
                "{rows:?}"
            );
        }
        assert!(rows[7].contains(&"▀".repeat(20)));
        window.key("h");
        assert!(window.find("A box over them").is_some());
    }
}
