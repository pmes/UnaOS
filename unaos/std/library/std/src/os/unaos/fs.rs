//! UnaOS-specific extensions to primitives in the [`std::fs`] module.
//!
//! [`std::fs`]: crate::fs
#![stable(feature = "rust1", since = "1.0.0")]

use unaos_abi as abi;

use crate::fs::Metadata;
use crate::os::unaos::io::{AsHandle, AsRawHandle};
use crate::sys::AsInner;
use crate::{fmt, io};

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
    /// no owners, as FAT does not.
    ///
    /// A new file belongs to the user whose program made it, but:
    ///
    /// * in a folder of the system's it is the system's;
    /// * opening a file that is there does not change whose it is, even with
    ///   [`create`](crate::fs::OpenOptions::create);
    /// * a file [renamed](crate::fs::rename) to the name of another gets the owner of that one.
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

/// What [`volume_stat`] says of a volume.
#[derive(Copy, Clone)]
#[stable(feature = "rust1", since = "1.0.0")]
pub struct VolumeStat(abi::VolumeStat);

#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Debug for VolumeStat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VolumeStat")
            .field("volume", &self.volume())
            .field("total_space", &self.total_space())
            .field("free_space", &self.free_space())
            .field("available_space", &self.available_space())
            .field("read_only", &self.is_read_only())
            .finish_non_exhaustive()
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl VolumeStat {
    /// The volume's number, as in [`MetadataExt::volume`].
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn volume(&self) -> u64 {
        self.0.volume
    }

    /// How many bytes the volume can hold.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn total_space(&self) -> u64 {
        self.0.total
    }

    /// How many of them nobody uses.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn free_space(&self) -> u64 {
        self.0.free
    }

    /// How many of those this program may use.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn available_space(&self) -> u64 {
        self.0.available
    }

    /// How many files and folders the volume can hold, and how many more, if it has such a limit
    /// and says so.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn files(&self) -> Option<(u64, u64)> {
        let known = self.0.flags & abi::VOLUME_HAS_FILES != 0;
        known.then_some((self.0.files_total, self.0.files_free))
    }

    /// Files take room in pieces of so many bytes.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn block_size(&self) -> u32 {
        self.0.block
    }

    /// The most bytes that one name can have.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn max_name_len(&self) -> u32 {
        self.0.name_max
    }

    /// Whether nothing on the volume can be changed.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn is_read_only(&self) -> bool {
        self.0.flags & abi::VOLUME_READ_ONLY != 0
    }
}

/// Queries the volume that holds an open file or folder.
#[stable(feature = "rust1", since = "1.0.0")]
pub fn volume_stat<H: AsHandle>(on: H) -> io::Result<VolumeStat> {
    let mut stat = abi::VolumeStat::default();
    match abi::volume_stat(on.as_handle().as_raw_handle(), &mut stat) {
        r if r < 0 => Err(io::Error::from_raw_os_error(-r as i32)),
        _ => Ok(VolumeStat(stat)),
    }
}
