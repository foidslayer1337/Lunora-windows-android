//! Background jobs. Each one runs on a small thread that ends with it.
use std::thread::{Builder, JoinHandle};

pub fn thread(name: &str, job: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    // The default stack is 2 MB. JSON and TLS fit comfortably in this one.
    Builder::new().name(name.into()).stack_size(768 * 1024).spawn(job).ok()
}
