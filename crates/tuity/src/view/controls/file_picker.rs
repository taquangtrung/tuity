//! [`file_picker`]: a [`FilePicker`] starting at a folder of the app's.

use std::path::PathBuf;

use super::forward_to_widget;
use crate::input::Input;
use crate::ui::{EventCx, Widget, WidgetId};
use crate::view::{Callback, Calls, Control, Element};
use crate::widgets::{FilePicker, FilePickerResponse};

// ========================================================================
// Data Structures
// ========================================================================

/// An element asking for a file or a folder.
#[derive(Debug)]
pub struct FilePickerControl<A> {
    /// The folder shown first.
    folder: PathBuf,
    /// What Escape runs.
    on_cancel: Option<Callback<A, ()>>,
    /// What choosing runs, with the path.
    on_choose: Option<Callback<A, PathBuf>>,
    /// Whether a folder is asked for.
    picks_folder: bool,
}

// ========================================================================
// FilePickerControl Implementations
// ========================================================================

impl<A> FilePickerControl<A> {
    /// Asks for a folder, showing no files.
    #[must_use]
    pub fn only_folders(mut self) -> Self {
        self.picks_folder = true;
        self
    }

    /// Runs `apply` on the app with the file or folder chosen.
    #[must_use]
    pub fn on_choose(mut self, apply: impl Fn(&mut A, PathBuf) + 'static) -> Self {
        self.on_choose = Some(Callback::new(apply));
        self
    }

    /// Runs `apply` on the app when Escape is pressed.
    #[must_use]
    pub fn on_cancel(mut self, apply: impl Fn(&mut A) + 'static) -> Self {
        self.on_cancel = Some(Callback::new(move |app: &mut A, ()| apply(app)));
        self
    }
}

impl<A: 'static> Control<A> for FilePickerControl<A> {
    type Widget = FilePicker;

    fn create(&self, id: WidgetId) -> FilePicker {
        let picker = FilePicker::new(id, &self.folder);
        match self.picks_folder {
            true => picker.only_folders(),
            false => picker,
        }
    }

    fn handle(
        &self,
        widget: &mut FilePicker,
        input: &Input,
        cx: &mut EventCx<'_>,
        calls: &mut Calls<A>,
    ) -> bool {
        match widget.handle(input, cx) {
            FilePickerResponse::Cancelled => calls.report(self.on_cancel.as_ref(), ()),
            FilePickerResponse::Chosen(path) => calls.report(self.on_choose.as_ref(), path),
            FilePickerResponse::Ignored => return false,
            FilePickerResponse::Used => {}
        }
        true
    }

    forward_to_widget!();
}

impl<A: 'static> From<FilePickerControl<A>> for Element<'_, A> {
    fn from(control: FilePickerControl<A>) -> Self {
        Element::control(control)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// A picker of a file, showing those in `folder` first. In a modal
/// [`layer`](crate::view::layer) it is the usual dialog.
pub fn file_picker<A>(folder: impl Into<PathBuf>) -> FilePickerControl<A> {
    FilePickerControl {
        folder: folder.into(),
        on_cancel: None,
        on_choose: None,
        picks_folder: false,
    }
}
