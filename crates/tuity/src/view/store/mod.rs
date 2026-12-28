//! [`Store`]: the widgets of a view tree, kept by id between rebuilds.
//!
//! Each rebuild, [`Store::sync`] walks the new tree: a control whose id is
//! new gets a widget, every control's props are copied into its widget,
//! and the widgets whose ids are gone are dropped. That is the only diff:
//! there is no retained render tree. [`Store::handle`] routes an input
//! through the focus tree to the widget it reaches and collects the calls
//! its control reports; [`Store::draw`] lays the tree out and draws it,
//! then its layers above it.
//!
//! A scroll element keeps its [`ScrollState`]s here too, by id. Its child
//! is laid out at full height, and at its natural width when it scrolls
//! sideways, and drawn through [`Frame::scrolled_by`], so
//! the controls in it register where they show; the store moves pointer
//! input to the child's rows before handing it to them, scrolls the view
//! under a wheel no control used, and scrolls a control Tab reached into
//! view when it next draws. PageUp, PageDown, Home, and End the focused
//! control does not use scroll the innermost scroll element around it, as
//! do Ctrl+Home and Ctrl+End, which a text field leaves unused.
//!
//! [`ScrollState`]: crate::model::ScrollState

mod draw;
mod scroll;
mod sync;

use std::any::Any;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::time::Instant;

use crate::geometry::{Point, Rect};
use crate::style::Theme;

use self::scroll::Scroll;
use self::sync::Shape;
use super::control::{Calls, Node};
use super::element::{Element, Kind, ROOT};
use super::inspector::Drawn;
use crate::input::Input;
use crate::ui::{EventCx, Frame, WidgetId};

// ========================================================================
// Data Structures
// ========================================================================

/// The widgets of a view tree, by id.
#[derive(Default)]
pub struct Store {
    /// The ids given to elements whose own id was taken, by path id.
    aliases: HashMap<WidgetId, WidgetId>,
    /// The scroll elements drawn last, outermost first.
    drawn_scrolls: Vec<WidgetId>,
    /// The elements of the frame, noted while the app is inspected.
    inspected: Option<Drawn>,
    /// The cell the pointer was last seen over, if it has been seen.
    pointer: Option<Point>,
    /// Each scroll element's view.
    scrolls: HashMap<WidgetId, Scroll>,
    /// Each container's children at the last rebuild, by shape.
    shapes: HashMap<WidgetId, Vec<Shape>>,
    /// Each control's widget.
    widgets: HashMap<WidgetId, Box<dyn Any>>,
}

/// What an input did.
#[derive(Debug)]
#[non_exhaustive]
pub struct Handled<A> {
    /// The calls the controls reported, to run once the tree is dropped.
    pub calls: Calls<A>,
    /// Whether a widget, or the focus tree, used the input.
    pub used: bool,
}

/// A control under the tree, as input reaches it.
struct Reached<'t, 'a, A> {
    /// The control.
    node: &'t (dyn Node<A> + 'a),
    /// The columns and rows the scroll elements around it are scrolled
    /// by, together.
    shift: Point,
}

// ========================================================================
// Store Implementations
// ========================================================================

impl Store {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings the widgets in line with `root`: new ids get a widget, props
    /// are copied in, and the widgets of ids that are gone are dropped.
    ///
    /// In release builds, an element whose id was taken earlier in the
    /// tree gets an id of its own made from it, so each control keeps its
    /// own widget and callbacks.
    ///
    /// # Panics
    ///
    /// In debug builds, when two elements share an id, or when a control
    /// without a name sits in a container whose number of children changed
    /// since the last rebuild, at or after the first child that may have
    /// moved, where its path id may now be another's.
    pub fn sync<A>(&mut self, root: &Element<'_, A>) {
        self.sync_tree(root, cfg!(debug_assertions));
    }

    /// Offers `input` along the focus tree's route to the widgets of
    /// `root`, as last drawn, and collects the calls they report.
    pub fn handle<A>(
        &mut self,
        root: &Element<'_, A>,
        input: &Input,
        cx: &mut EventCx<'_>,
    ) -> Handled<A> {
        if let Some(position) = pointer_at(input) {
            self.pointer = Some(position);
        }
        let mut nodes = HashMap::new();
        self.collect_controls(root, ROOT, Point::new(0, 0), &mut nodes);
        let mut calls = Calls::new();
        let widgets = &mut self.widgets;
        let used = cx.dispatch(input, |id, input, cx| {
            let (Some(reached), Some(widget)) = (nodes.get(&id), widgets.get_mut(&id)) else {
                return false;
            };
            let input = shifted(input, reached.shift);
            reached.node.handle(widget.as_mut(), &input, cx, &mut calls)
        });
        for id in cx.focus().take_dismissed() {
            if let (Some(reached), Some(widget)) = (nodes.get(&id), self.widgets.get_mut(&id)) {
                reached.node.dismissed(widget.as_mut(), &mut calls);
            }
        }
        let used = used || self.scroll_under(input) || self.scroll_by_key(root, input, cx);
        Handled { calls, used }
    }

    /// Lays `root` out in `area` and draws it, then the layers it shows,
    /// above it, in tree order. A modal layer keeps the keyboard while it
    /// shows, and gives it back when it goes.
    pub fn draw<A>(
        &mut self,
        root: &Element<'_, A>,
        frame: &mut Frame<'_>,
        area: Rect,
        theme: &Theme,
    ) {
        let mut layers = Vec::new();
        self.drawn_scrolls.clear();
        let id = self.resolve(root, ROOT);
        self.draw_element(root, id, area, frame, theme, &mut layers);
        let mut next = 0;
        while let Some((id, layer)) = layers.get(next).copied() {
            next += 1;
            self.draw_layer(id, layer, frame, theme, &mut layers);
        }
    }

    /// Notes every element drawn from here to [`Self::take_inspected`].
    pub(super) fn inspect(&mut self) {
        self.inspected = Some(Drawn::default());
    }

    /// The elements drawn since [`Self::inspect`], and where the pointer is.
    pub(super) fn take_inspected(&mut self) -> Option<(Drawn, Option<Point>)> {
        Some((self.inspected.take()?, self.pointer))
    }

    /// The rows `root` needs at `width`, layers left out.
    pub fn rows<A>(&self, root: &Element<'_, A>, width: u16, theme: &Theme) -> usize {
        self.element_rows(root, self.resolve(root, ROOT), width, theme)
    }

    /// The earliest time a widget of `root` asked to be drawn again.
    pub fn about_to_wait<A>(
        &mut self,
        root: &Element<'_, A>,
        cx: &mut EventCx<'_>,
    ) -> Option<Instant> {
        let mut nodes = HashMap::new();
        self.collect_controls(root, ROOT, Point::new(0, 0), &mut nodes);
        let mut earliest: Option<Instant> = None;
        for (id, reached) in nodes {
            if let Some(widget) = self.widgets.get_mut(&id) {
                let wake = reached.node.about_to_wait(widget.as_mut(), cx);
                earliest = match (earliest, wake) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        earliest
    }

    /// The number of widgets kept.
    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    /// Whether no widget is kept.
    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    // --------------------------------------------------------------------
    // Ids
    // --------------------------------------------------------------------

    /// The id of `element`, whose path id is `path`, as the last rebuild
    /// gave it.
    fn resolve<A>(&self, element: &Element<'_, A>, path: WidgetId) -> WidgetId {
        self.aliases
            .get(&path)
            .copied()
            .unwrap_or_else(|| element.resolve(path))
    }

    /// Each control under `element`, whose path id is `path`, by id, layers
    /// included, with the cells the scroll elements around it, `shift`
    /// above `element`, were scrolled by when they last drew.
    fn collect_controls<'t, 'a, A>(
        &self,
        element: &'t Element<'a, A>,
        path: WidgetId,
        shift: Point,
        nodes: &mut HashMap<WidgetId, Reached<'t, 'a, A>>,
    ) {
        let id = self.resolve(element, path);
        let mut inner = shift;
        match &element.kind {
            Kind::Control(node) => {
                let node = node.as_ref();
                nodes.insert(id, Reached { node, shift });
            }
            Kind::Scroll(_) => {
                if let Some(scroll) = self.scrolls.get(&id) {
                    inner = Point::new(
                        shift.x.saturating_add(scroll.drawn.x),
                        shift.y.saturating_add(scroll.drawn.y),
                    );
                }
            }
            Kind::Container(_) | Kind::Text(_) => {}
        }
        for (child_path, child) in element.children(id) {
            self.collect_controls(child, child_path, inner, nodes);
        }
        for (layer_id, layer) in element.shown_layers(id) {
            self.collect_controls(&layer.content, layer_id.child(0), Point::new(0, 0), nodes);
        }
    }
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("widgets", &self.widgets.len())
            .finish_non_exhaustive()
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The cell a pointer `input` happened at, or `None` for other input.
fn pointer_at(input: &Input) -> Option<Point> {
    match input {
        Input::PointerButton(button) => Some(button.position),
        Input::PointerMoved(moved) => Some(moved.position),
        Input::Wheel(wheel) => Some(wheel.position),
        _ => None,
    }
}

/// `input` as a control in content scrolled left and up by `shift` sees
/// it: a pointer's cell moved right and down by `shift`, into the
/// content's cells.
fn shifted(input: &Input, shift: Point) -> Cow<'_, Input> {
    if shift == Point::new(0, 0) {
        return Cow::Borrowed(input);
    }
    let mut input = input.clone();
    let move_point = |point: &mut Point| {
        point.x = point.x.saturating_add(shift.x);
        point.y = point.y.saturating_add(shift.y);
    };
    match &mut input {
        Input::PointerButton(button) => move_point(&mut button.position),
        Input::PointerMoved(moved) => move_point(&mut moved.position),
        Input::Wheel(wheel) => move_point(&mut wheel.position),
        Input::FocusGained
        | Input::FocusLost
        | Input::Key(_)
        | Input::Paste(_)
        | Input::Resized(_) => {}
    }
    Cow::Owned(input)
}

/// `value` as a cell count, held to what a `u16` holds.
fn saturate(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    //! The store driven by hand: widgets kept, dropped, and given their own
    //! ids across rebuilds, and input reaching them.

    use crate::cell::CellBuffer;
    use crate::geometry::Size;
    use crate::key::{Key, KeyCode};
    use crate::style::Style;
    use crate::text::Line;
    use crate::ui::{EventState, FocusTree, Overlay};
    use crate::view::control::{Callback, Control};
    use crate::view::element::{column, text};

    use super::sync::REPEAT_CHILD;
    use super::*;

    /// Two values, the second shown only while `show_second` holds.
    #[derive(Default)]
    struct App {
        first: String,
        second: String,
        show_second: bool,
    }

    /// A field over one of the app's values.
    struct Field {
        on_change: Option<Callback<App, String>>,
        value: String,
    }

    /// The view state a field keeps.
    struct FieldWidget {
        focused: bool,
        id: WidgetId,
        typed: usize,
        value: String,
    }

    impl Control<App> for Field {
        type Widget = FieldWidget;

        fn create(&self, id: WidgetId) -> FieldWidget {
            FieldWidget {
                focused: false,
                id,
                typed: 0,
                value: String::new(),
            }
        }

        fn sync(&self, widget: &mut FieldWidget) {
            widget.value.clone_from(&self.value);
        }

        fn handle(
            &self,
            widget: &mut FieldWidget,
            input: &Input,
            _cx: &mut EventCx<'_>,
            calls: &mut Calls<App>,
        ) -> bool {
            let Input::Key(Key {
                code: KeyCode::Char(c),
                ..
            }) = input
            else {
                return false;
            };
            widget.typed += 1;
            widget.value.push(*c);
            calls.report(self.on_change.as_ref(), widget.value.clone());
            true
        }

        fn draw(
            &self,
            widget: &mut FieldWidget,
            frame: &mut Frame<'_>,
            area: Rect,
            _theme: &Theme,
        ) {
            frame.focus().register(widget.id, area);
            frame.draw_str(area, &widget.value, Style::new());
        }

        fn measure(&self, _widget: &FieldWidget, _width: u16, _theme: &Theme) -> usize {
            1
        }

        fn set_focused(&self, widget: &mut FieldWidget, focused: bool) {
            widget.focused = focused;
        }
    }

    fn view(app: &App) -> Element<'_, App> {
        let first = Field {
            on_change: Some(Callback::new(|app: &mut App, value| app.first = value)),
            value: app.first.clone(),
        };
        let second = Field {
            on_change: Some(Callback::new(|app: &mut App, value| app.second = value)),
            value: app.second.clone(),
        };
        let mut children = vec![Element::control(first).id("first")];
        if app.show_second {
            children.push(Element::control(second).id("second"));
        }
        column(children)
    }

    /// Two fields over the app's two values, both named `x`.
    fn twins(app: &App) -> Element<'_, App> {
        let first = Field {
            on_change: Some(Callback::new(|app: &mut App, value| app.first = value)),
            value: app.first.clone(),
        };
        let second = Field {
            on_change: Some(Callback::new(|app: &mut App, value| app.second = value)),
            value: app.second.clone(),
        };
        column([
            Element::control(first).id("x"),
            Element::control(second).id("x"),
        ])
    }

    struct Harness {
        buffer: CellBuffer,
        focus: FocusTree,
        overlay: Overlay,
        store: Store,
        strict: bool,
        view: fn(&App) -> Element<'_, App>,
    }

    impl Harness {
        fn new() -> Self {
            Self::with_view(view, true)
        }

        fn with_view(view: fn(&App) -> Element<'_, App>, strict: bool) -> Self {
            Self {
                buffer: CellBuffer::new(Size::new(20, 4)),
                focus: FocusTree::new(),
                overlay: Overlay::new(),
                store: Store::new(),
                strict,
                view,
            }
        }

        fn draw(&mut self, app: &App) {
            let root = (self.view)(app);
            self.store.sync_tree(&root, self.strict);
            self.buffer.clear();
            self.focus.begin_frame();
            let mut frame = Frame::new(
                &mut self.buffer,
                &mut self.overlay,
                &mut self.focus,
                Instant::now(),
            );
            let area = frame.area();
            self.store.draw(&root, &mut frame, area, &Theme::dark());
            frame.finish();
            self.focus.end_frame();
        }

        fn type_char(&mut self, app: &mut App, c: char) -> bool {
            let handled = {
                let root = (self.view)(app);
                self.store.sync_tree(&root, self.strict);
                let mut state = EventState::new(Instant::now(), self.buffer.size());
                let mut cx = EventCx::new(&mut state, &mut self.focus);
                self.store.handle(&root, &Input::Key(Key::char(c)), &mut cx)
            };
            let used = handled.used;
            handled.calls.run(app);
            self.draw(app);
            used
        }

        fn typed(&self, name: &str) -> usize {
            self.store.widgets[&WidgetId::new(name)]
                .downcast_ref::<FieldWidget>()
                .map_or(0, |widget| widget.typed)
        }
    }

    #[test]
    fn test_widget_state_persists_across_rebuilds_with_the_same_id() {
        let (mut harness, mut app) = (Harness::new(), App::default());
        harness.draw(&app);
        harness.focus.focus(WidgetId::new("first"));
        harness.type_char(&mut app, 'a');
        harness.type_char(&mut app, 'b');
        assert_eq!(harness.typed("first"), 2, "one widget saw both keys");
        assert_eq!(app.first, "ab");
    }

    #[test]
    fn test_widget_whose_id_left_the_tree_is_dropped() {
        let mut app = App {
            show_second: true,
            ..App::default()
        };
        let mut harness = Harness::new();
        harness.draw(&app);
        assert_eq!(harness.store.len(), 2);
        app.show_second = false;
        harness.draw(&app);
        assert_eq!(harness.store.len(), 1);
        assert!(!harness.store.widgets.contains_key(&WidgetId::new("second")));
    }

    #[test]
    fn test_callback_runs_after_the_tree_is_dropped_and_sees_the_new_value() {
        let (mut harness, app) = (Harness::new(), App::default());
        harness.draw(&app);
        harness.focus.focus(WidgetId::new("first"));
        let root = view(&app);
        harness.store.sync(&root);
        let mut state = EventState::new(Instant::now(), Size::new(20, 4));
        let mut cx = EventCx::new(&mut state, &mut harness.focus);
        let handled = harness
            .store
            .handle(&root, &Input::Key(Key::char('z')), &mut cx);
        assert!(handled.used && !handled.calls.is_empty());
        drop(root);
        let mut app = app;
        assert_eq!(app.first, "", "nothing ran while the tree was alive");
        handled.calls.run(&mut app);
        assert_eq!(app.first, "z");
    }

    #[test]
    fn test_key_nobody_took_is_reported_unused() {
        let (mut harness, mut app) = (Harness::new(), App::default());
        harness.draw(&app);
        assert!(
            !harness.type_char(&mut app, 'q'),
            "no widget has the keyboard"
        );
        assert_eq!(app.first, "");
    }

    #[test]
    fn test_prop_changed_by_the_app_overrides_the_stored_widgets_value() {
        let (mut harness, mut app) = (Harness::new(), App::default());
        harness.draw(&app);
        harness.focus.focus(WidgetId::new("first"));
        harness.type_char(&mut app, 'a');
        app.first = String::from("reset");
        harness.draw(&app);
        assert_eq!(harness.buffer.row_text(0).trim_end(), "reset");
        assert_eq!(harness.typed("first"), 1, "the view state stayed");
    }

    #[test]
    #[should_panic(expected = "two elements have the id")]
    fn test_two_elements_with_one_name_panic() {
        let app = App::default();
        let field = || Field {
            on_change: None,
            value: app.first.clone(),
        };
        let root = column([
            Element::control(field()).id("x"),
            Element::control(field()).id("x"),
        ]);
        Store::new().sync(&root);
    }

    #[test]
    fn test_shared_id_outside_strict_mode_gives_each_control_its_own_widget() {
        let (mut harness, mut app) = (Harness::with_view(twins, false), App::default());
        harness.draw(&app);
        assert_eq!(harness.store.len(), 2, "each twin keeps a widget");
        harness.focus.focus(WidgetId::new("x"));
        harness.type_char(&mut app, 'a');
        harness
            .focus
            .focus(WidgetId::new("x").child(REPEAT_CHILD).child(1));
        harness.type_char(&mut app, 'b');
        assert_eq!((app.first.as_str(), app.second.as_str()), ("a", "b"));
        assert_eq!(harness.buffer.row_text(0).trim_end(), "a");
        assert_eq!(harness.buffer.row_text(1).trim_end(), "b");
    }

    #[test]
    fn test_toggling_a_trailing_element_keeps_the_unnamed_controls_before_it() {
        let app = App::default();
        let field = || {
            Element::control(Field {
                on_change: None,
                value: app.first.clone(),
            })
        };
        let mut store = Store::new();
        store.sync(&column([field(), field(), text(Line::raw("note"))]));
        store.sync(&column([field(), field()]));
        store.sync(&column([field(), field(), text(Line::raw("note"))]));
        assert_eq!(store.len(), 2);
    }

    #[test]
    #[should_panic(expected = "control at root/1 inside it has no name")]
    fn test_inserting_before_an_unnamed_control_panics() {
        let app = App::default();
        let field = || {
            Element::control(Field {
                on_change: None,
                value: app.first.clone(),
            })
        };
        let mut store = Store::new();
        store.sync(&column([field()]));
        store.sync(&column([text(Line::raw("note")), field()]));
    }

    #[test]
    #[should_panic(expected = "has no name")]
    fn test_unnamed_control_in_a_container_that_grew_panics() {
        let app = App::default();
        let field = || {
            Element::control(Field {
                on_change: None,
                value: app.first.clone(),
            })
        };
        let mut store = Store::new();
        store.sync(&column([field()]));
        store.sync(&column([field(), field()]));
    }
}
