//! A query on the shared worker whose result goes back to a Qt object.
//! It stands apart from `worker`, which `chilpa-api` tests without Qt.

use crate::worker::submit_checked;

/// Delivers either a read value or a reader-startup error to a live Qt owner.
/// The owner checks its generation before accepting either terminal result.
pub fn query<T: cxx_qt::Threading + 'static, R: Send + 'static>(
    thread: cxx_qt::CxxQtThread<T>,
    read: impl FnOnce(&chilpa_api::Reader) -> R + Send + 'static,
    arrived: impl FnOnce(std::pin::Pin<&mut T>, R) + Send + 'static,
    failed: impl FnOnce(std::pin::Pin<&mut T>, String) + Send + 'static,
) {
    submit_checked(move |reader| {
        let result = reader.map(read).map_err(str::to_owned);
        let _ = thread.queue(move |model| match result {
            Ok(value) => arrived(model, value),
            Err(error) => failed(model, error),
        });
    });
}
