//! [`Picture`]: an [`Image`] drawn as large as fits, its shape kept, in the
//! middle of its area.

use crate::geometry::{Rect, Size};
use crate::image::Image;
use crate::input::Input;
use crate::style::Theme;
use crate::ui::{EventCx, Frame, Widget, WidgetId};

// ========================================================================
// Data Structures
// ========================================================================

/// An image on the screen.
#[derive(Clone, Debug)]
pub struct Picture {
    /// The widget's id.
    id: WidgetId,
    /// The image shown.
    image: Image,
}

// ========================================================================
// Picture Implementations
// ========================================================================

impl Picture {
    /// Shows `image`.
    pub fn new(id: WidgetId, image: Image) -> Self {
        Self { id, image }
    }

    /// Shows `image` from now on.
    pub fn set_image(&mut self, image: &Image) {
        if self.image != *image {
            self.image = image.clone();
        }
    }
}

impl Widget for Picture {
    type Response = ();
    type Output = ();

    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle(&mut self, _input: &Input, _cx: &mut EventCx<'_>) {}

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, _theme: &Theme) {
        let size = self.image.fit(area.size());
        let x = area.x + (area.width - size.width) / 2;
        let y = area.y + (area.height - size.height) / 2;
        frame.draw_image(Rect::new(x, y, size.width, size.height), &self.image);
    }

    /// The rows the image takes when it fills `width`.
    fn measure(&self, width: u16, _theme: &Theme) -> usize {
        usize::from(self.image.fit(Size::new(width, u16::MAX)).height)
    }
}
