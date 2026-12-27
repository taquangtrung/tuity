//! [`Element`]: one node of the tree an app's `view` returns, a container
//! of elements, a control, a scrolled view of an element, or text, with
//! its layout and the layers it shows above everything.
//!
//! Each element has an id. By default it is its path in the tree: the
//! root's id is fixed, and a child's id is its parent's id with the
//! child's index mixed in, so it holds while the tree keeps its shape.
//! [`Element::id`] names an element instead, which keeps its widget's
//! state when it moves, and its children's ids follow from that name.

use std::fmt;
use std::slice;

use crate::geometry::Size;
use crate::text::{Line, Text};

use super::control::{Control, Node};
use super::layout::{Axis, Edges, Extent, LayoutStyle};
use crate::ui::WidgetId;
use crate::widgets::Placement;

// ========================================================================
// Constants
// ========================================================================

/// The id of the root element when it is not named.
pub(super) const ROOT: WidgetId = WidgetId::new("tuity::view");

/// Where the child indices of layers start, so a layer's id never meets a
/// child element's.
const LAYER_BASE: usize = usize::MAX / 2 + 1;

// ========================================================================
// Data Structures
// ========================================================================

/// One node of a view tree, borrowing the app for `'a`.
pub struct Element<'a, A> {
    /// Whether it takes the keyboard when nothing has it.
    pub(super) autofocus: bool,
    /// The title of the border drawn around it, when it has one.
    pub(super) border: Option<Line>,
    /// The name given with [`Element::id`].
    id: Option<WidgetId>,
    /// What it is.
    pub(super) kind: Kind<'a, A>,
    /// Its name as given, for the inspector.
    label: Option<Box<str>>,
    /// The layers it shows, a hidden one keeping its slot.
    pub(super) layers: Vec<Option<Layer<'a, A>>>,
    /// Its size and spacing.
    pub(super) style: LayoutStyle,
}

/// What an element is.
pub(super) enum Kind<'a, A> {
    /// Elements stacked along an axis.
    Container(Container<'a, A>),
    /// A control driving a stored widget.
    Control(Box<dyn Node<A> + 'a>),
    /// An element laid out at its full size, scrolled inside this one.
    Scroll(Scrolled<'a, A>),
    /// Wrapped text.
    Text(Text),
}

/// Elements stacked along an axis.
pub(super) struct Container<'a, A> {
    /// The direction they stack in.
    pub(super) axis: Axis,
    /// The elements.
    pub(super) children: Vec<Element<'a, A>>,
}

/// An element scrolled inside a scroll element.
pub(super) struct Scrolled<'a, A> {
    /// The directions it scrolls in.
    pub(super) axes: ScrollAxes,
    /// The element scrolled.
    pub(super) child: Box<Element<'a, A>>,
}

/// The directions a scroll element scrolls in.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum ScrollAxes {
    /// Down and sideways.
    Both,
    /// Sideways only.
    Horizontal,
    /// Down only.
    #[default]
    Vertical,
}

/// Elements shown in a box above everything else in the frame.
pub struct Layer<'a, A> {
    /// What it shows.
    pub(super) content: Box<Element<'a, A>>,
    /// Whether it keeps the keyboard while it shows.
    pub(super) modal: bool,
    /// Where it opens.
    pub(super) placement: Placement,
    /// Its size, cut down to the screen.
    pub(super) size: Size,
}

// ========================================================================
// Element Implementations
// ========================================================================

impl<'a, A> Element<'a, A> {
    /// An element of `kind`, unnamed and sized to its content.
    fn new(kind: Kind<'a, A>) -> Self {
        Self {
            autofocus: false,
            border: None,
            id: None,
            kind,
            label: None,
            layers: Vec::new(),
            style: LayoutStyle::default(),
        }
    }

    /// An element driving a stored widget through `control`.
    pub fn control(control: impl Control<A> + 'a) -> Self {
        Self::new(Kind::Control(Box::new(control)))
    }

    /// Names the element `name`, so its widget keeps its state wherever it
    /// sits in the tree. Two elements of one tree must not share a name.
    #[must_use]
    pub fn id(mut self, name: &str) -> Self {
        self.id = Some(WidgetId::new(name));
        self.label = Some(name.into());
        self
    }

    /// Sets its width.
    #[must_use]
    pub fn width(mut self, width: Extent) -> Self {
        self.style.width = width;
        self
    }

    /// Sets its height.
    #[must_use]
    pub fn height(mut self, height: Extent) -> Self {
        self.style.height = height;
        self
    }

    /// Sets the fewest cells it takes along the axis it is stacked on, while
    /// its siblings fit.
    #[must_use]
    pub fn min(mut self, min: u16) -> Self {
        self.style.min = min;
        self
    }

    /// Sets how long it holds its cells when its siblings do not all fit: the
    /// lowest give theirs up first, and an element starts at 0.
    #[must_use]
    pub fn keep(mut self, keep: u8) -> Self {
        self.style.keep = keep;
        self
    }

    /// Sets the space between its edges and what it holds.
    #[must_use]
    pub fn padding(mut self, padding: Edges) -> Self {
        self.style.padding = padding;
        self
    }

    /// Gives it the keyboard whenever nothing has it: on the first frame,
    /// and after the focused control goes. Only a control takes it.
    #[must_use]
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Draws a border around it, `title` set into its top edge; what it
    /// holds goes inside.
    #[must_use]
    pub fn bordered(mut self, title: &str) -> Self {
        self.border = Some(Line::raw(title.to_owned()));
        self
    }

    /// Makes a scroll element scroll sideways instead of down: its child is
    /// laid out at its natural width when that is wider than the view, and
    /// cut at the view's bottom. Does nothing to other elements.
    #[must_use]
    pub fn horizontal(self) -> Self {
        self.scroll_axes(ScrollAxes::Horizontal)
    }

    /// Makes a scroll element scroll both down and sideways: its child is
    /// laid out at its full height and at its natural width when that is
    /// wider than the view. Does nothing to other elements.
    #[must_use]
    pub fn both(self) -> Self {
        self.scroll_axes(ScrollAxes::Both)
    }

    /// Sets the cells between the elements it holds.
    #[must_use]
    pub fn gap(mut self, gap: u16) -> Self {
        self.style.gap = gap;
        self
    }

    /// Shows `layer` above everything while `show` holds. A hidden layer
    /// keeps its slot, so the layers after it keep their ids.
    #[must_use]
    pub fn overlay_if(mut self, show: bool, layer: Layer<'a, A>) -> Self {
        self.layers.push(show.then_some(layer));
        self
    }

    /// Sets the directions a scroll element scrolls in.
    fn scroll_axes(mut self, axes: ScrollAxes) -> Self {
        if let Kind::Scroll(scrolled) = &mut self.kind {
            scrolled.axes = axes;
        }
        self
    }

    /// Its id when its path id is `path`.
    pub(super) fn resolve(&self, path: WidgetId) -> WidgetId {
        self.id.unwrap_or(path)
    }

    /// The name given with [`Element::id`], if any.
    pub(super) fn name(&self) -> Option<WidgetId> {
        self.id
    }

    /// What it is and its name, for the inspector.
    pub(super) fn describe(&self) -> String {
        let kind = match &self.kind {
            Kind::Container(container) => match container.axis {
                Axis::Column => "Column",
                Axis::Row => "Row",
            },
            Kind::Control(node) => node.widget_name(),
            Kind::Scroll(_) => "Scroll",
            Kind::Text(_) => "Text",
        };
        match &self.label {
            Some(name) => format!("{kind} #{name}"),
            None => kind.to_owned(),
        }
    }

    /// Whether it was named with [`Element::id`].
    pub(super) fn is_named(&self) -> bool {
        self.id.is_some()
    }

    /// The elements it holds, each with its path id, given its own id.
    pub(super) fn children(&self, id: WidgetId) -> impl Iterator<Item = (WidgetId, &Self)> {
        let children = match &self.kind {
            Kind::Container(container) => container.children.as_slice(),
            Kind::Scroll(scrolled) => slice::from_ref(scrolled.child.as_ref()),
            Kind::Control(_) | Kind::Text(_) => &[],
        };
        children
            .iter()
            .enumerate()
            .map(move |(index, child)| (id.child(index), child))
    }

    /// The layers it shows, each with its id, given its own id.
    pub(super) fn shown_layers(
        &self,
        id: WidgetId,
    ) -> impl Iterator<Item = (WidgetId, &Layer<'a, A>)> {
        self.layers
            .iter()
            .enumerate()
            .filter_map(move |(slot, layer)| Some((id.child(LAYER_BASE + slot), layer.as_ref()?)))
    }
}

// ========================================================================
// Layer Implementations
// ========================================================================

impl<'a, A> Layer<'a, A> {
    /// Keeps the keyboard inside the layer while it shows: Tab cycles
    /// through its controls, and closing it gives the focus back.
    #[must_use]
    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    /// Opens it at `placement` rather than in the middle of the screen.
    #[must_use]
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }
}

impl<A> fmt::Debug for Element<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("Element");
        debug.field("id", &self.id).field("style", &self.style);
        match &self.kind {
            Kind::Container(container) => debug
                .field("axis", &container.axis)
                .field("children", &container.children),
            Kind::Control(_) => debug.field("kind", &"control"),
            Kind::Scroll(scrolled) => debug
                .field("axes", &scrolled.axes)
                .field("scroll", &scrolled.child),
            Kind::Text(text) => debug.field("text", text),
        };
        debug
            .field("border", &self.border)
            .field("layers", &self.layers)
            .finish_non_exhaustive()
    }
}

impl<A> fmt::Debug for Layer<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layer")
            .field("content", &self.content)
            .field("modal", &self.modal)
            .field("placement", &self.placement)
            .field("size", &self.size)
            .finish()
    }
}

// ========================================================================
// ScrollAxes Implementations
// ========================================================================

impl ScrollAxes {
    /// Whether it scrolls down.
    pub(super) fn down(self) -> bool {
        matches!(self, Self::Both | Self::Vertical)
    }

    /// Whether it scrolls sideways.
    pub(super) fn across(self) -> bool {
        matches!(self, Self::Both | Self::Horizontal)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Elements stacked top to bottom.
pub fn column<'a, A>(children: impl IntoIterator<Item = Element<'a, A>>) -> Element<'a, A> {
    stack(Axis::Column, children)
}

/// Elements side by side, left to right.
pub fn row<'a, A>(children: impl IntoIterator<Item = Element<'a, A>>) -> Element<'a, A> {
    stack(Axis::Row, children)
}

/// `child` laid out at its full height and scrolled inside the element,
/// or sideways with [`Element::horizontal`] or both ways with
/// [`Element::both`]: the wheel over it scrolls it (sideways with Shift
/// or a sideways wheel), Tab to a control out of sight scrolls that
/// control into view, PageUp, PageDown, Home, and End the focused control
/// leaves unused scroll it, and a bar along its right edge, or its bottom
/// edge, shows where the view is when `child` overflows. Give it a height,
/// such as
/// `Extent::Flex(1)`, where it shares a column with other elements; sized
/// to its content, it takes `child`'s full height and is cut at the edge
/// of what holds it. Cells are placed at `u16` coordinates, so `child` is
/// cut after the rows that reach the last of them, a little under 65,536
/// rows, and the view and its bar end there; show longer content in a
/// widget that draws only the rows in view, such as a list or transcript.
pub fn scroll<'a, A>(child: Element<'a, A>) -> Element<'a, A> {
    Element::new(Kind::Scroll(Scrolled {
        axes: ScrollAxes::Vertical,
        child: Box::new(child),
    }))
}

/// Text, wrapped by word to its width.
pub fn text<'a, A>(text: impl Into<Text>) -> Element<'a, A> {
    Element::new(Kind::Text(text.into()))
}

/// A box of `size` showing `content` above everything, in the middle of
/// the screen unless [`Layer::placement`] says otherwise.
pub fn layer<'a, A>(content: Element<'a, A>, size: Size) -> Layer<'a, A> {
    Layer {
        content: Box::new(content),
        modal: false,
        placement: Placement::Centered,
        size,
    }
}

/// A container of `children` along `axis`.
fn stack<'a, A>(axis: Axis, children: impl IntoIterator<Item = Element<'a, A>>) -> Element<'a, A> {
    Element::new(Kind::Container(Container {
        axis,
        children: children.into_iter().collect(),
    }))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::geometry::Rect;
    use crate::style::Theme;
    use crate::text::Line;

    use super::*;
    use crate::input::Input;
    use crate::ui::{EventCx, Frame};
    use crate::view::control::Calls;

    /// A control with no widget state.
    struct Probe;

    impl Control<()> for Probe {
        type Widget = ();

        fn create(&self, _id: WidgetId) {}

        fn handle(
            &self,
            _widget: &mut (),
            _input: &Input,
            _cx: &mut EventCx<'_>,
            _calls: &mut Calls<()>,
        ) -> bool {
            false
        }

        fn draw(&self, _widget: &mut (), _frame: &mut Frame<'_>, _area: Rect, _theme: &Theme) {}

        fn measure(&self, _widget: &(), _width: u16, _theme: &Theme) -> usize {
            1
        }
    }

    /// The ids of the controls of `root`, top to bottom, through children.
    fn control_ids(root: &Element<'_, ()>) -> Vec<WidgetId> {
        fn walk(element: &Element<'_, ()>, path: WidgetId, out: &mut Vec<WidgetId>) {
            let id = element.resolve(path);
            if matches!(element.kind, Kind::Control(_)) {
                out.push(id);
            }
            for (child_path, child) in element.children(id) {
                walk(child, child_path, out);
            }
        }
        let mut out = Vec::new();
        walk(root, ROOT, &mut out);
        out
    }

    #[test]
    fn test_default_id_is_the_path_and_survives_a_sibling_being_appended() {
        let before = control_ids(&column([
            Element::control(Probe),
            row([text(Line::raw("a")), Element::control(Probe)]),
        ]));
        let after = control_ids(&column([
            Element::control(Probe),
            row([text(Line::raw("a")), Element::control(Probe)]),
            Element::control(Probe),
        ]));
        assert_eq!(before.len(), 2);
        assert_eq!(after[..2], before[..], "the earlier ids hold");
        assert_ne!(after[0], after[1]);
        assert_ne!(after[2], after[1]);
    }

    #[test]
    fn test_explicit_id_keeps_state_when_the_element_moves() {
        let first = control_ids(&column([
            Element::control(Probe).id("volume"),
            Element::control(Probe),
        ]));
        let moved = control_ids(&column([
            Element::control(Probe),
            row([Element::control(Probe).id("volume")]),
        ]));
        assert_eq!(first[0], WidgetId::new("volume"));
        assert_eq!(moved[1], WidgetId::new("volume"));
        let named = control_ids(&column([column([Element::control(Probe)]).id("form")]));
        let renamed = control_ids(&column([
            text(Line::raw("new")),
            column([Element::control(Probe)]).id("form"),
        ]));
        assert_eq!(
            named, renamed,
            "children of a named element follow its name"
        );
    }

    #[test]
    fn test_hidden_layer_keeps_its_slot_so_later_layers_keep_their_ids() {
        let content = || column::<()>([]);
        let size = Size::new(4, 2);
        let both = column([])
            .overlay_if(true, layer(content(), size))
            .overlay_if(true, layer(content(), size));
        let first_hidden = column([])
            .overlay_if(false, layer(content(), size))
            .overlay_if(true, layer(content(), size));
        let ids = |element: &Element<'_, ()>| -> Vec<WidgetId> {
            element.shown_layers(ROOT).map(|(id, _)| id).collect()
        };
        assert_eq!(ids(&first_hidden), ids(&both)[1..]);
    }
}
