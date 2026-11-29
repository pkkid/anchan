//! `PortalFileChooser` over a fake FileChooser portal: the call Shade builds, the path it
//! answers, cancel and error codes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shade_core::ErrorCode;
use shade_platform::{FileChooser, FileFilter, FileRequest};
use shade_platform_linux::file_chooser::Mode;
use shade_platform_linux::{
    Failure, FileChooserBackend, FileChooserCall, Parent, PortalFileChooser,
};

use super::screenshot::failures;

#[derive(Default)]
struct State {
    answer: Option<Result<Vec<String>, Failure>>,
    calls: Vec<FileChooserCall>,
}

/// A FileChooser portal that records each call and answers a scripted result.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<State>>);

impl Fake {
    fn answering(answer: Result<Vec<String>, Failure>) -> Fake {
        let fake = Fake::default();
        fake.lock().answer = Some(answer);
        fake
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FileChooserBackend for Fake {
    fn choose(&mut self, call: &FileChooserCall) -> Result<Vec<String>, Failure> {
        let mut s = self.lock();
        s.calls.push(call.clone());
        s.answer.clone().unwrap_or(Ok(Vec::new()))
    }
}

fn palettes() -> FileRequest {
    FileRequest {
        title: "Export Palette".into(),
        filters: vec![
            FileFilter {
                name: "GIMP palette".into(),
                patterns: vec!["*.gpl".into()],
            },
            FileFilter {
                name: "JSON".into(),
                patterns: vec!["*.json".into()],
            },
        ],
        suggested_name: Some("Shade Brand.gpl".into()),
    }
}

#[test]
fn save_asks_with_filters_and_the_suggested_name() {
    let fake = Fake::answering(Ok(vec!["file:///home/me/My%20Brand.gpl".into()]));
    let mut chooser = PortalFileChooser::new(fake.clone());
    chooser.set_parent(Some(Parent::Wayland("shade".into())));
    let path = chooser.save(palettes()).unwrap();
    assert_eq!(path, PathBuf::from("/home/me/My Brand.gpl"));

    let calls = fake.lock().calls.clone();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.mode, Mode::Save);
    assert_eq!(call.title, "Export Palette");
    assert_eq!(call.filters, palettes().filters);
    assert_eq!(call.suggested_name.as_deref(), Some("Shade Brand.gpl"));
    assert_eq!(call.parent, Some(Parent::Wayland("shade".into())));
    assert!(call.modal);
}

#[test]
fn open_drops_the_suggested_name_and_takes_the_first_file() {
    let fake = Fake::answering(Ok(vec![
        "file:///tmp/a.png".into(),
        "file:///tmp/b.png".into(),
    ]));
    let mut chooser = PortalFileChooser::new(fake.clone());
    assert_eq!(
        chooser.open(palettes()).unwrap(),
        PathBuf::from("/tmp/a.png")
    );
    let call = fake.lock().calls[0].clone();
    assert_eq!(call.mode, Mode::Open);
    assert_eq!(call.suggested_name, None);
    assert_eq!(call.parent, None);
    assert!(!call.modal);
}

#[test]
fn an_empty_title_gets_a_default() {
    let chooser = PortalFileChooser::new(Fake::default());
    let open = chooser
        .call_for(Mode::Open, FileRequest::default())
        .unwrap();
    assert_eq!(open.title, "Open File");
    assert!(open.filters.is_empty());
    let save = chooser
        .call_for(Mode::Save, FileRequest::default())
        .unwrap();
    assert_eq!(save.title, "Save File");
}

#[test]
fn a_cancelled_chooser_is_cancelled() {
    let mut chooser = PortalFileChooser::new(Fake::answering(Err(Failure::Cancelled)));
    assert_eq!(
        chooser.open(palettes()).unwrap_err().code,
        ErrorCode::Cancelled
    );
    // A portal that answers no file at all is treated the same.
    let mut chooser = PortalFileChooser::new(Fake::answering(Ok(Vec::new())));
    assert_eq!(
        chooser.save(palettes()).unwrap_err().code,
        ErrorCode::Cancelled
    );
}

#[test]
fn portal_failures_map_to_their_codes() {
    for (failure, code) in failures() {
        let mut chooser = PortalFileChooser::new(Fake::answering(Err(failure.clone())));
        assert_eq!(
            chooser.save(palettes()).unwrap_err().code,
            code,
            "{failure:?}"
        );
    }
}

#[test]
fn a_non_local_answer_is_io() {
    let mut chooser =
        PortalFileChooser::new(Fake::answering(Ok(vec!["https://example.com/a".into()])));
    assert_eq!(chooser.open(palettes()).unwrap_err().code, ErrorCode::Io);
}

#[test]
fn bad_requests_are_refused_before_the_portal() {
    let fake = Fake::default();
    let mut chooser = PortalFileChooser::new(fake.clone());
    let mut empty_filter = palettes();
    empty_filter.filters[0].patterns.clear();
    assert_eq!(
        chooser.open(empty_filter).unwrap_err().code,
        ErrorCode::BadParams
    );
    for name in ["", "a/b.gpl"] {
        let mut request = palettes();
        request.suggested_name = Some(name.into());
        assert_eq!(
            chooser.save(request).unwrap_err().code,
            ErrorCode::BadParams,
            "{name:?}"
        );
    }
    assert!(fake.lock().calls.is_empty());
}

#[test]
fn the_linux_platform_serves_the_portal_file_chooser() {
    let (passed, out) =
        super::settings::in_child_without_bus("file_chooser::portal_file_chooser_without_a_bus")
            .unwrap();
    assert!(passed, "{out}");
}

/// The child half of `the_linux_platform_serves_the_portal_file_chooser`. Never asks a
/// live portal: it does nothing unless the bus address leads nowhere.
#[test]
fn portal_file_chooser_without_a_bus() {
    if !super::settings::without_bus() {
        return;
    }
    let mut platform = shade_platform_linux::platform();
    // A fixture would answer `cancelled` or a scripted path; the portal has no bus to ask.
    assert_eq!(
        platform.files().open(palettes()).unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        platform.files().save(palettes()).unwrap_err().code,
        ErrorCode::Unsupported
    );
    super::settings::ran();
}
