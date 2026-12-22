//! CHARTER: Kernel — wm
//!
//! TOAST (rmbp-ledger B395, DIALOG M3) — the one-line transient's face. Its queue is `postbox`'s (SHELLPLAT S3) and its card is
//! NOTIFY's stack (B418); what is left here is the names the login screen's service and fixtures call.

/// A toast is showing.
pub fn showing() -> bool {
    super::notify::banners() > 0
}

/// The service is NOTIFY's: it takes the posts into the stack and the Center.
pub fn service() {
    super::notify::service();
}

/// `tests notice` (DIALOG M4): a toast posts, shows without moving focus, closes on its time (model-only).
pub fn fixture() -> bool {
    super::notify::toast_fixture()
}

/// Expire the toast on the glass at the next service pass (the fixture's clock).
pub fn expire_now() {
    super::notify::expire_now(); // NOTICEFIX (B491)
}
