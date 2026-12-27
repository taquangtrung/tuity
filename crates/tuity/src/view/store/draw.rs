//! Layout and drawing: the room each element needs, where a container's
//! children go, and drawing an element and the layers it shows.

use std::any::Any;

use crate::geometry::Rect;
use crate::style::Theme;
use crate::text::{CachedBlock, Text, WrapMode, wrap};

use super::scroll::SCROLLBAR_HEIGHT;
use super::{Store, saturate};
use crate::ui::{Frame, Widget, WidgetId};
use crate::view::control::Node;
use crate::view::element::{Container, Element, Kind, Layer};
use crate::view::layout::{Axis, Extent, Measure, content_rows, place};
use crate::widgets::{Block, Borders, Popup};

// ========================================================================
// Constants
// ========================================================================

/// The cells a border takes on each side.
pub(super) const BORDER: u16 = 1;

/// The child of an element's id its border is drawn under.
const BORDER_CHILD: usize = usize::MAX;

// ========================================================================
// Data Structures
// ========================================================================

/// The sizes of a container's children, for the layout.
struct Sizes<'s, 't, 'a, A> {
    /// Each child's id.
    ids: Vec<WidgetId>,
    /// The children.
    children: &'t [Element<'a, A>],
    /// Where their widgets are.
    store: &'s Store,
    /// The theme they are drawn with.
    theme: &'s Theme,
}

// ========================================================================
// Store Implementations
// ========================================================================

impl Store {
    /// Runs `read` on the widget of control `id`, or, when no sync has made
    /// it yet, as when the app is measured after an update added it, on a
    /// new one holding the control's props.
    fn read_widget<A, R>(
        &self,
        node: &dyn Node<A>,
        id: WidgetId,
        read: impl FnOnce(&dyn Any) -> R,
    ) -> R {
        match self.widgets.get(&id) {
            Some(widget) if node.owns(widget.as_ref()) => read(widget.as_ref()),
            Some(_) | None => {
                let mut widget = node.create(id);
                node.sync(widget.as_mut());
                read(widget.as_ref())
            }
        }
    }

    /// The rows `element`, with id `id`, needs at `width`.
    pub(super) fn element_rows<A>(
        &self,
        element: &Element<'_, A>,
        id: WidgetId,
        width: u16,
        theme: &Theme,
    ) -> usize {
        let padding = element.style.padding;
        let border = match element.border {
            Some(_) => BORDER,
            None => 0,
        };
        let inner = width.saturating_sub(padding.horizontal() + 2 * border);
        let rows = match &element.kind {
            Kind::Container(container) => {
                let sizes = Sizes::of(self, element, id, theme);
                let styles: Vec<_> = container.children.iter().map(|child| child.style).collect();
                content_rows(container.axis, inner, element.style.gap, &styles, &sizes)
            }
            Kind::Control(node) => self.read_widget(node.as_ref(), id, |widget| {
                node.measure(widget, inner, theme)
            }),
            Kind::Scroll(scrolled) => {
                let child = scrolled.child.as_ref();
                let child_id = self.resolve(child, id.child(0));
                let cols = self.scrolled_cols(scrolled, child_id, inner, theme);
                let bar = match cols > inner {
                    true => usize::from(SCROLLBAR_HEIGHT),
                    false => 0,
                };
                self.element_rows(child, child_id, cols, theme) + bar
            }
            Kind::Text(text) => wrap(text, inner, WrapMode::Word).row_count(),
        };
        rows + usize::from(padding.vertical() + 2 * border)
    }

    /// The id and rect of each child of `container`, the kind of `element`
    /// with id `id`, laid out in `inner`.
    pub(super) fn place_children<A>(
        &self,
        element: &Element<'_, A>,
        container: &Container<'_, A>,
        id: WidgetId,
        inner: Rect,
        theme: &Theme,
    ) -> Vec<(WidgetId, Rect)> {
        let sizes = Sizes::of(self, element, id, theme);
        let styles: Vec<_> = container.children.iter().map(|child| child.style).collect();
        let rects = place(container.axis, inner, element.style.gap, &styles, &sizes);
        sizes.ids.into_iter().zip(rects).collect()
    }

    /// The columns `element`, with id `id`, needs on one row, or `None`
    /// when it has no natural width: a fixed width, a control's or text's
    /// own, the widths of a row's children side by side, or the widest of
    /// a column's. Percent and flex widths, and children with none, follow
    /// the view and add nothing.
    pub(super) fn natural_width<A>(
        &self,
        element: &Element<'_, A>,
        id: WidgetId,
        theme: &Theme,
    ) -> Option<u16> {
        match element.style.width {
            Extent::Auto => {}
            Extent::Cells(cells) => return Some(cells),
            _ => return None,
        }
        let child_widths = || {
            element
                .children(id)
                .map(|(path, child)| self.natural_width(child, self.resolve(child, path), theme))
        };
        let inner = match &element.kind {
            Kind::Container(container) => match container.axis {
                Axis::Column => child_widths().flatten().max()?,
                Axis::Row => {
                    let widths: Vec<_> = child_widths().collect();
                    let gaps =
                        saturate(widths.len().saturating_sub(1)).saturating_mul(element.style.gap);
                    widths
                        .into_iter()
                        .reduce(|sum, width| match (sum, width) {
                            (Some(a), Some(b)) => Some(a.saturating_add(b)),
                            (sum, width) => sum.or(width),
                        })
                        .flatten()?
                        .saturating_add(gaps)
                }
            },
            Kind::Control(node) => self.read_widget(node.as_ref(), id, |widget| {
                node.natural_width(widget, theme)
            })?,
            Kind::Scroll(_) => child_widths().flatten().next()?,
            Kind::Text(text) => saturate(text.width()),
        };
        let border = match element.border {
            Some(_) => 2 * BORDER,
            None => 0,
        };
        Some(
            inner
                .saturating_add(element.style.padding.horizontal())
                .saturating_add(border),
        )
    }

    /// Draws `element`, with id `id`, into `area`, noting the layers it
    /// shows in `layers`.
    pub(super) fn draw_element<'t, 'a, A>(
        &mut self,
        element: &'t Element<'a, A>,
        id: WidgetId,
        area: Rect,
        frame: &mut Frame<'_>,
        theme: &Theme,
        layers: &mut Vec<(WidgetId, &'t Layer<'a, A>)>,
    ) {
        if let Some(drawn) = &mut self.inspected {
            let size = (area.width, area.height);
            drawn.enter(frame.on_screen(area), id, element.describe(), size);
        }
        let framed = match &element.border {
            Some(title) => Block::new(id.child(BORDER_CHILD), Borders::ALL)
                .title(title.clone())
                .draw(frame, area, theme),
            None => area,
        };
        let inner = element.style.padding.shrink(framed);
        match &element.kind {
            Kind::Container(container) => {
                let placed = self.place_children(element, container, id, inner, theme);
                for (child, (child_id, rect)) in container.children.iter().zip(placed) {
                    self.draw_element(child, child_id, rect, frame, theme, layers);
                }
            }
            Kind::Scroll(scrolled) => self.draw_scroll(scrolled, id, inner, frame, theme, layers),
            Kind::Control(node) => {
                if let Some(widget) = self.widgets.get_mut(&id) {
                    if element.autofocus && frame.focus().focused().is_none() {
                        frame.focus().focus(id);
                    }
                    node.set_focused(widget.as_mut(), frame.focus().is_focused(id));
                    node.draw(widget.as_mut(), frame, inner, theme);
                }
            }
            Kind::Text(text) => draw_text(text, frame, inner),
        }
        layers.extend(element.shown_layers(id));
        if let Some(drawn) = &mut self.inspected {
            drawn.leave();
        }
    }

    /// Draws `layer`, with id `id`, in a popup above the frame, opening its
    /// trap when it is modal.
    pub(super) fn draw_layer<'t, 'a, A>(
        &mut self,
        id: WidgetId,
        layer: &'t Layer<'a, A>,
        frame: &mut Frame<'_>,
        theme: &Theme,
        layers: &mut Vec<(WidgetId, &'t Layer<'a, A>)>,
    ) {
        if layer.modal {
            frame.focus().open_trap(id);
        }
        let content = &layer.content;
        let content_id = self.resolve(content, id.child(0));
        let mut popup = Popup::new(id, layer.placement, layer.size);
        popup.show(frame, theme, |frame, rect| {
            self.draw_element(content, content_id, rect, frame, theme, layers);
        });
    }
}

// ========================================================================
// Sizes Implementations
// ========================================================================

impl<'s, 't, 'a, A> Sizes<'s, 't, 'a, A> {
    /// The sizes of the children of `element`, whose id is `id`.
    fn of(store: &'s Store, element: &'t Element<'a, A>, id: WidgetId, theme: &'s Theme) -> Self {
        let ids = element
            .children(id)
            .map(|(path, child)| store.resolve(child, path))
            .collect();
        let children = match &element.kind {
            Kind::Container(container) => container.children.as_slice(),
            Kind::Control(_) | Kind::Scroll(_) | Kind::Text(_) => &[],
        };
        Self {
            ids,
            children,
            store,
            theme,
        }
    }
}

impl<A> Measure for Sizes<'_, '_, '_, A> {
    fn rows(&self, index: usize, width: u16) -> usize {
        self.store
            .element_rows(&self.children[index], self.ids[index], width, self.theme)
    }

    fn natural_width(&self, index: usize) -> Option<u16> {
        let child = &self.children[index];
        let Kind::Control(node) = &child.kind else {
            return None;
        };
        let width = self
            .store
            .read_widget(node.as_ref(), self.ids[index], |widget| {
                node.natural_width(widget, self.theme)
            })?;
        let border = match child.border {
            Some(_) => 2 * BORDER,
            None => 0,
        };
        Some(
            width
                .saturating_add(child.style.padding.horizontal())
                .saturating_add(border),
        )
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Draws `text` wrapped by word into `area`.
fn draw_text(text: &Text, frame: &mut Frame<'_>, area: Rect) {
    let block = CachedBlock {
        layout: wrap(text, area.width, WrapMode::Word),
        text: text.clone(),
    };
    frame.draw_layout(area, &block, 0);
}
