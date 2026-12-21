//! Rebuilding: bringing the widgets in line with a new view tree, so that
//! each control keeps its own id, and catching ids that may have moved.

use std::collections::{HashMap, HashSet};

use super::Store;
use crate::ui::WidgetId;
use crate::view::control::Node;
use crate::view::element::{Element, Kind, ROOT};

// ========================================================================
// Constants
// ========================================================================

/// The child of a taken id the ids of its repeats are made under.
pub(super) const REPEAT_CHILD: usize = usize::MAX - 1;

// ========================================================================
// Data Structures
// ========================================================================

/// What one rebuild collects as it walks the tree.
struct Rebuild {
    /// The ids given to elements whose own id was taken, by path id.
    aliases: HashMap<WidgetId, WidgetId>,
    /// Every id taken so far.
    seen: HashSet<WidgetId>,
    /// Each container's children, by shape.
    shapes: HashMap<WidgetId, Vec<Shape>>,
    /// Whether a taken id, or an unnamed control that may have moved,
    /// panics, rather than the id being made unique.
    strict: bool,
}

/// What a child of a container is and its name, all a rebuild compares to
/// tell where the children of a container whose count changed may have
/// moved.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Shape {
    /// A container, with its name.
    Container(Option<WidgetId>),
    /// A control, with its name.
    Control(Option<WidgetId>),
    /// A scroll element, with its name.
    Scroll(Option<WidgetId>),
    /// Text, with its name.
    Text(Option<WidgetId>),
}

/// What the walk of one rebuild carries down the tree.
#[derive(Clone)]
struct Walk {
    /// The container above whose child count changed, by path, when this
    /// element may have moved in it and no container between them is
    /// named.
    dynamic: Option<String>,
    /// The path so far, for messages.
    path: String,
}

// ========================================================================
// Store Implementations
// ========================================================================

impl Store {
    /// Brings the widgets in line with `root`, as [`Store::sync`] does;
    /// `strict` says whether a taken id or an unnamed control that may have
    /// moved panics, rather than the id being made unique.
    pub(super) fn sync_tree<A>(&mut self, root: &Element<'_, A>, strict: bool) {
        let mut rebuild = Rebuild {
            aliases: HashMap::new(),
            seen: HashSet::new(),
            shapes: HashMap::new(),
            strict,
        };
        let walk = Walk {
            dynamic: None,
            path: String::from("root"),
        };
        self.sync_element(root, ROOT, &walk, &mut rebuild);
        self.widgets.retain(|id, _| rebuild.seen.contains(id));
        self.scrolls.retain(|id, _| rebuild.seen.contains(id));
        self.aliases = rebuild.aliases;
        self.shapes = rebuild.shapes;
    }

    /// Syncs `element`, whose path id is `path`, and everything under it.
    fn sync_element<A>(
        &mut self,
        element: &Element<'_, A>,
        path: WidgetId,
        walk: &Walk,
        rebuild: &mut Rebuild,
    ) {
        let id = rebuild.claim(element.resolve(path), path, &walk.path);
        let mut here = walk.clone();
        if element.is_named() {
            here.dynamic = None;
        }
        let mut moved = None;
        match &element.kind {
            Kind::Control(node) => {
                if rebuild.strict {
                    check_stable(&here, element.is_named());
                }
                self.sync_widget(node.as_ref(), id);
            }
            Kind::Container(container) => {
                let shapes: Vec<_> = container.children.iter().map(Shape::of).collect();
                if let Some(last) = self.shapes.get(&id)
                    && last.len() != shapes.len()
                {
                    let change = format!(
                        "{} (from {} to {} children)",
                        here.path,
                        last.len(),
                        shapes.len()
                    );
                    moved = Some((first_moved(last, &shapes), change));
                }
                rebuild.shapes.insert(id, shapes);
            }
            Kind::Scroll(_) | Kind::Text(_) => {}
        }
        for (index, (child_path, child)) in element.children(id).enumerate() {
            let mut below = here.clone();
            below.path = format!("{}/{index}", here.path);
            if let Some((first, change)) = &moved
                && index >= *first
            {
                below.dynamic = Some(change.clone());
            }
            self.sync_element(child, child_path, &below, rebuild);
        }
        for (layer_id, layer) in element.shown_layers(id) {
            let below = Walk {
                dynamic: here.dynamic.clone(),
                path: format!("{}/layer", here.path),
            };
            self.sync_element(&layer.content, layer_id.child(0), &below, rebuild);
        }
    }

    /// Makes the widget of control `id` if it has none of its kind, and
    /// copies the control's props in.
    fn sync_widget<A>(&mut self, node: &dyn Node<A>, id: WidgetId) {
        let widget = self.widgets.entry(id).or_insert_with(|| node.create(id));
        if !node.owns(widget.as_ref()) {
            *widget = node.create(id);
        }
        node.sync(widget.as_mut());
    }
}

// ========================================================================
// Rebuild Implementations
// ========================================================================

impl Rebuild {
    /// Takes `id` for the element at path id `path`, shown as `at`. When an
    /// element earlier in the tree took it, panics if strict, and otherwise
    /// takes the first free repeat of it, so each element keeps its own.
    fn claim(&mut self, id: WidgetId, path: WidgetId, at: &str) -> WidgetId {
        if self.seen.insert(id) {
            return id;
        }
        assert!(
            !self.strict,
            "tuity: two elements have the id of the element at {at}.\n\
             Give one of them another name with `.id(..)`, or build it once."
        );
        let repeat = (1..)
            .map(|count| id.child(REPEAT_CHILD).child(count))
            .find(|repeat| !self.seen.contains(repeat))
            .unwrap_or(id);
        self.seen.insert(repeat);
        self.aliases.insert(path, repeat);
        repeat
    }
}

// ========================================================================
// Shape Implementations
// ========================================================================

impl Shape {
    /// The shape of `element`.
    fn of<A>(element: &Element<'_, A>) -> Self {
        let name = element.name();
        match element.kind {
            Kind::Container(_) => Self::Container(name),
            Kind::Control(_) => Self::Control(name),
            Kind::Scroll(_) => Self::Scroll(name),
            Kind::Text(_) => Self::Text(name),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The first index of `new` whose child may hold a path id another child
/// held in `old`. A child inserted or removed at index `k` leaves the
/// children before `k` alike in both and those after it alike from the
/// end, so `k` is at most their common prefix and at least the shorter
/// list less their common suffix: children before the lower of the two
/// kept their path ids.
fn first_moved(old: &[Shape], new: &[Shape]) -> usize {
    let alike = |(a, b): &(&Shape, &Shape)| a == b;
    let prefix = old.iter().zip(new).take_while(alike).count();
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(alike)
        .count();
    prefix.min(old.len().min(new.len()) - suffix)
}

/// Panics when a control without a name sits in a container whose number
/// of children changed, as the walk `here` records.
fn check_stable(here: &Walk, named: bool) {
    if let (Some(container), false) = (&here.dynamic, named) {
        panic!(
            "tuity: the container at {container} changed its number of children, and the \
             control at {} inside it has no name, so it may take the state of the element \
             that was in its place.\nGive it a name with `.id(..)` saying what it shows.",
            here.path
        );
    }
}
