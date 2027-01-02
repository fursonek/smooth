//! The little that the device code of Battery Hub wants from its `system` module.
#[rustfmt::skip]
#[path = "../vendor/system/devnode.rs"]
mod devnode;
#[rustfmt::skip]
#[path = "../vendor/system/usb_watch.rs"]
pub mod usb_watch;

/// What Windows calls the thing this belongs to.
pub(crate) fn container_of_path(path: &str) -> Option<String> {
    devnode::container_of(&crate::device::instance_of_path(path)?)
}
