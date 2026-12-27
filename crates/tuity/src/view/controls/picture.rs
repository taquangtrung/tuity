//! [`picture`]: a [`Picture`] of one of the app's images.

use std::marker::PhantomData;

use super::forward_to_widget;
use crate::image::Image;
use crate::input::Input;
use crate::ui::{EventCx, WidgetId};
use crate::view::{Calls, Control, Element};
use crate::widgets::Picture;

// ========================================================================
// Data Structures
// ========================================================================

/// An image element.
#[derive(Debug)]
pub struct PictureControl<'a, A> {
    /// The app it is drawn for.
    app: PhantomData<fn(&mut A)>,
    /// The app's image.
    image: &'a Image,
}

// ========================================================================
// PictureControl Implementations
// ========================================================================

impl<A: 'static> Control<A> for PictureControl<'_, A> {
    type Widget = Picture;

    fn create(&self, id: WidgetId) -> Picture {
        Picture::new(id, self.image.clone())
    }

    fn sync(&self, widget: &mut Picture) {
        widget.set_image(self.image);
    }

    fn handle(
        &self,
        _widget: &mut Picture,
        _input: &Input,
        _cx: &mut EventCx<'_>,
        _calls: &mut Calls<A>,
    ) -> bool {
        false
    }

    forward_to_widget!();
}

impl<'a, A: 'static> From<PictureControl<'a, A>> for Element<'a, A> {
    fn from(control: PictureControl<'a, A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `image` as large as fits, its shape kept: across the full width unless
/// the element is given a height.
pub fn picture<A>(image: &Image) -> PictureControl<'_, A> {
    PictureControl {
        app: PhantomData,
        image,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use crate::geometry::{Point, Rect, Size};
    use crate::style::{Role, Theme};
    use crate::testing::TreeWindow;
    use crate::view::{App, Element, column, scroll};

    use super::*;

    /// A scroll over two pictures, each 8 cells wide and 4 tall.
    struct Album(Image, Image);

    impl App for Album {
        fn view(&self) -> Element<'_, Self> {
            scroll(column([picture(&self.0).into(), picture(&self.1).into()])).id("album")
        }
    }

    /// A picture, half of it clear, under a theme with a background.
    struct Painted(Image);

    impl App for Painted {
        fn view(&self) -> Element<'_, Self> {
            picture(&self.0).into()
        }

        fn theme(&self) -> Theme {
            Theme::named("nord").unwrap()
        }
    }

    #[test]
    fn test_a_background_shows_through_a_picture_and_leaves_it_whole() {
        let pixels = [[1, 2, 3, 255], [0; 4]].concat();
        let app = Painted(Image::from_rgba(1, 2, pixels).unwrap());
        let mut window = TreeWindow::new(app, Size::new(3, 2));
        let base = Theme::named("nord").unwrap().style(Role::Text).bg;
        let frame = window.window().frame();
        let placed = &frame.placements()[0];
        let cell = frame.get(Point::new(placed.area.x, placed.area.bottom() - 1));
        assert_eq!(cell, placed.cells.last(), "it counts as uncovered");
        assert_eq!(cell.unwrap().style.bg, base);
        let beside = frame.get(Point::new(2, 1)).unwrap();
        assert_eq!(beside.style.bg, base);
    }

    fn square() -> Image {
        Image::from_rgba(8, 8, vec![255; 8 * 8 * 4]).unwrap()
    }

    #[test]
    fn test_scrolling_cuts_pictures_at_the_edges() {
        let album = Album(square(), square());
        let mut window = TreeWindow::new(album, Size::new(8, 5));
        window.window().wheel(Point::new(0, 0), 1);
        let frame = window.window().frame();
        let shown: Vec<_> = frame
            .placements()
            .iter()
            .map(|placed| (placed.area, placed.offset, placed.whole))
            .collect();
        let whole = Size::new(shown[0].0.width, 4);
        let width = whole.width;
        assert_eq!(
            shown,
            [
                (Rect::new(0, 0, width, 1), Point::new(0, 3), whole),
                (Rect::new(0, 1, width, 4), Point::new(0, 0), whole),
            ]
        );
    }
}
