//! The stock widgets: static text and frames, the virtualized transcript,
//! editors, a fuzzy picker, overlays, and the form controls: button,
//! checkbox, select, and tabs.

mod actions;
mod bindings;
mod block;
mod button;
mod charts;
mod checkbox;
mod context_menu;
mod file_picker;
mod file_tree;
mod list;
mod paragraph;
mod picker;
mod picture;
mod popup;
mod progress;
mod rule;
mod screen_selection;
mod select;
mod spinner;
mod splitter;
mod status_line;
mod suggest;
mod table;
mod tabs;
mod text_area;
mod text_field;
mod toasts;
mod transcript;
mod tree;

pub use actions::{ActivateAction, EditAction, ListAction, ScrollAction};
pub use block::{Block, Borders};
pub use button::{Button, ButtonResponse};
pub use charts::{Bar, BarChart, Sparkline};
pub use checkbox::{Checkbox, CheckboxResponse};
pub use context_menu::{ContextMenu, MenuItem, MenuResponse};
pub use file_picker::{FilePicker, FilePickerResponse};
pub use file_tree::FileTree;
pub use list::{List, ListResponse, ListSource};
pub use paragraph::Paragraph;
pub use picker::{Picker, PickerResponse, PickerSource};
pub use picture::Picture;
pub use popup::{Placement, Popup};
pub use progress::Progress;
pub use rule::{Fill, Rule};
pub use screen_selection::{ScreenSelection, ScreenSelectionResponse, WordRule};
pub use select::{Select, SelectResponse};
pub use spinner::{SPINNER_INTERVAL, Spinner};
pub use splitter::{Panes, Splitter, SplitterResponse};
pub use status_line::{Segment, StatusLine};
pub use suggest::{Replacement, Suggest, SuggestResponse, Suggestion, Trigger};
pub use table::{Align, Column, ColumnWidth, SortOrder, Table, TableSort, TableSource};
pub use tabs::{Tabs, TabsResponse};
pub use text_area::TextArea;
pub use text_field::{TextField, TextResponse};
pub use toasts::{Toast, ToastStack, Toasts};
#[cfg(feature = "markdown")]
pub use transcript::MarkdownLog;
pub use transcript::{
    BlockFold, BlockHit, FoldState, Granularity, Selection, TextPosition, Transcript,
    TranscriptResponse, TranscriptSource,
};
pub use tree::{Tree, TreeResponse, TreeSource};
