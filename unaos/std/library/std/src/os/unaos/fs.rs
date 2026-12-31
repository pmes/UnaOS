//! UnaOS-specific extensions to primitives in the [`std::fs`] module.
//!
//! [`std::fs`]: crate::fs
#![stable(feature = "rust1", since = "1.0.0")]

use crate::fs::Metadata;
use crate::sys::AsInner;

/// UnaOS-specific extensions to [`fs::Metadata`].
///
/// [`fs::Metadata`]: crate::fs::Metadata
#[stable(feature = "metadata_ext", since = "1.1.0")]
pub impl(self) trait MetadataExt {
    /// Which volume the file is on.
    ///
    /// Two files with the same volume and the same [`file_id`] are one file, as long as it exists.
    ///
    /// [`file_id`]: MetadataExt::file_id
    #[stable(feature = "metadata_ext", since = "1.1.0")]
    fn volume(&self) -> u64;

    /// The file's number on its volume.
    #[stable(feature = "metadata_ext", since = "1.1.0")]
    fn file_id(&self) -> u64;

    /// Whether the file belongs to the user this program runs for, or `None` if its volume keeps
    /// no owners.
    #[stable(feature = "metadata_ext", since = "1.1.0")]
    fn is_owned(&self) -> Option<bool>;
}

#[stable(feature = "metadata_ext", since = "1.1.0")]
impl MetadataExt for Metadata {
    fn volume(&self) -> u64 {
        self.as_inner().volume()
    }

    fn file_id(&self) -> u64 {
        self.as_inner().file_id()
    }

    fn is_owned(&self) -> Option<bool> {
        self.as_inner().is_owned()
    }
}
