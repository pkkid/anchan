//! [`PortalFileChooser`]: [`FileChooser`] on the FileChooser portal.
//!
//! GNOME shows its own file dialog. Shade asks for one local file, with its filters (the first
//! one selected) and, when saving, a suggested name. The portal answers `file://` URIs.

use std::path::PathBuf;

use shade_core::{Error, ErrorCode};
use shade_platform::{FileChooser, FileFilter, FileRequest};

use crate::portal::{Failure, Parent, block_on, connection, failure_of};
use crate::screenshot::path_of;

/// Open or save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Pick an existing file (`OpenFile`).
    Open,
    /// Pick where to save (`SaveFile`).
    Save,
}

/// One FileChooser portal call, as Shade builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChooserCall {
    /// Open or save.
    pub mode: Mode,
    /// The dialog title, never empty.
    pub title: String,
    /// File-type filters; the first one is selected. Empty means every file.
    pub filters: Vec<FileFilter>,
    /// The suggested file name. Only set when saving.
    pub suggested_name: Option<String>,
    /// Make the dialog modal to `parent`.
    pub modal: bool,
    /// The window the dialog belongs to.
    pub parent: Option<Parent>,
}

/// The seam between [`PortalFileChooser`] and D-Bus. Blocks until the user is done.
pub trait FileChooserBackend: Send {
    /// Shows the dialog and returns the URIs the user chose.
    fn choose(&mut self, call: &FileChooserCall) -> Result<Vec<String>, Failure>;
}

/// The real backend: the FileChooser portal over the shared session bus.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopFileChooser;

fn portal_filter(filter: &FileFilter) -> ashpd::desktop::file_chooser::FileFilter {
    filter.patterns.iter().fold(
        ashpd::desktop::file_chooser::FileFilter::new(&filter.name),
        |f, p| f.glob(p),
    )
}

impl FileChooserBackend for DesktopFileChooser {
    fn choose(&mut self, call: &FileChooserCall) -> Result<Vec<String>, Failure> {
        use ashpd::desktop::file_chooser::SelectedFiles;
        let conn = connection()?;
        let filters: Vec<_> = call.filters.iter().map(portal_filter).collect();
        let current = filters.first().cloned();
        let identifier = call.parent.as_ref().and_then(Parent::identifier);
        let files: SelectedFiles = match call.mode {
            Mode::Open => {
                let request = SelectedFiles::open_file()
                    .connection(Some(conn))
                    .identifier(identifier)
                    .title(call.title.as_str())
                    .modal(call.modal)
                    .multiple(false)
                    .directory(false)
                    .filters(filters)
                    .current_filter(current);
                block_on(async { request.send().await?.response() })
            }
            Mode::Save => {
                let request = SelectedFiles::save_file()
                    .connection(Some(conn))
                    .identifier(identifier)
                    .title(call.title.as_str())
                    .modal(call.modal)
                    .current_name(call.suggested_name.as_deref())
                    .filters(filters)
                    .current_filter(current);
                block_on(async { request.send().await?.response() })
            }
        }
        .map_err(failure_of)?;
        Ok(files
            .uris()
            .iter()
            .map(|u| u.as_str().to_string())
            .collect())
    }
}

/// [`FileChooser`] over a [`FileChooserBackend`].
#[derive(Debug, Clone)]
pub struct PortalFileChooser<B: FileChooserBackend> {
    backend: B,
    parent: Option<Parent>,
}

/// The real file chooser.
pub type LinuxFileChooser = PortalFileChooser<DesktopFileChooser>;

impl Default for PortalFileChooser<DesktopFileChooser> {
    fn default() -> Self {
        PortalFileChooser::new(DesktopFileChooser)
    }
}

impl<B: FileChooserBackend> PortalFileChooser<B> {
    /// A file chooser over `backend`, with no parent window.
    pub fn new(backend: B) -> PortalFileChooser<B> {
        PortalFileChooser {
            backend,
            parent: None,
        }
    }

    /// The window the dialog belongs to.
    pub fn set_parent(&mut self, parent: Option<Parent>) {
        self.parent = parent;
    }

    /// The backend, to inspect a fake.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// The portal call for `request`. A filter with no patterns, or a suggested name that is
    /// empty or holds a `/`, is `bad_params`. An empty title becomes `Open File` or
    /// `Save File`. Open dialogs drop the suggested name.
    pub fn call_for(&self, mode: Mode, request: FileRequest) -> Result<FileChooserCall, Error> {
        if let Some(empty) = request.filters.iter().find(|f| f.patterns.is_empty()) {
            return Err(Error::bad_params(format!(
                "the file filter `{}` has no patterns",
                empty.name
            )));
        }
        let suggested_name = match (mode, request.suggested_name) {
            (Mode::Save, Some(name)) if name.is_empty() || name.contains('/') => {
                return Err(Error::bad_params(format!(
                    "`{name}` is not a file name to suggest"
                )));
            }
            (Mode::Save, name) => name,
            (Mode::Open, _) => None,
        };
        let title = match (request.title.trim().is_empty(), mode) {
            (false, _) => request.title,
            (true, Mode::Open) => "Open File".to_string(),
            (true, Mode::Save) => "Save File".to_string(),
        };
        Ok(FileChooserCall {
            mode,
            title,
            filters: request.filters,
            suggested_name,
            modal: self.parent.is_some(),
            parent: self.parent.clone(),
        })
    }

    fn choose(&mut self, mode: Mode, request: FileRequest) -> Result<PathBuf, Error> {
        let call = self.call_for(mode, request)?;
        let uris = self.backend.choose(&call)?;
        match uris.as_slice() {
            [] => Err(Error::new(
                ErrorCode::Cancelled,
                "the file chooser answered no file",
            )),
            [uri, ..] => path_of(uri),
        }
    }
}

impl<B: FileChooserBackend> FileChooser for PortalFileChooser<B> {
    fn open(&mut self, request: FileRequest) -> Result<PathBuf, Error> {
        self.choose(Mode::Open, request)
    }

    fn save(&mut self, request: FileRequest) -> Result<PathBuf, Error> {
        self.choose(Mode::Save, request)
    }
}
