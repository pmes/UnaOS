use std::fs::{File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io;
use std::mem::ManuallyDrop;
use std::os::unaos::fs::MetadataExt;
use std::os::unaos::io::{
    AsRawHandle, FromRawHandle, IntoRawHandle, RawHandle,
};
use std::path::Path;

/// The volume and the number of a file name it as long as it exists, so the
/// file stays open here.
#[derive(Debug)]
pub struct Handle {
    file: ManuallyDrop<File>,
    // If is_std is true, then we don't drop the corresponding File since it
    // will close the handle.
    is_std: bool,
    volume: u64,
    id: u64,
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.is_std {
            // SAFETY: nothing uses the file after this.
            unsafe { ManuallyDrop::drop(&mut self.file) }
        }
    }
}

impl Eq for Handle {}

impl PartialEq for Handle {
    fn eq(&self, other: &Handle) -> bool {
        (self.volume, self.id) == (other.volume, other.id)
    }
}

impl AsRawHandle for crate::Handle {
    fn as_raw_handle(&self) -> RawHandle {
        self.0.file.as_raw_handle()
    }
}

impl IntoRawHandle for crate::Handle {
    fn into_raw_handle(self) -> RawHandle {
        ManuallyDrop::new(self).0.file.as_raw_handle()
    }
}

impl Hash for Handle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.volume.hash(state);
        self.id.hash(state);
    }
}

impl Handle {
    pub fn from_path<P: AsRef<Path>>(p: P) -> io::Result<Handle> {
        Handle::from_file(OpenOptions::new().read(true).open(p)?)
    }

    pub fn from_file(file: File) -> io::Result<Handle> {
        let md = file.metadata()?;
        Ok(Handle {
            file: ManuallyDrop::new(file),
            is_std: false,
            volume: md.volume(),
            id: md.file_id(),
        })
    }

    fn from_std(handle: RawHandle) -> io::Result<Handle> {
        // SAFETY: std never closes its three streams, and neither does this.
        let file = ManuallyDrop::new(unsafe { File::from_raw_handle(handle) });
        let md = file.metadata()?;
        Ok(Handle { file, is_std: true, volume: md.volume(), id: md.file_id() })
    }

    pub fn stdin() -> io::Result<Handle> {
        Handle::from_std(io::stdin().as_raw_handle())
    }

    pub fn stdout() -> io::Result<Handle> {
        Handle::from_std(io::stdout().as_raw_handle())
    }

    pub fn stderr() -> io::Result<Handle> {
        Handle::from_std(io::stderr().as_raw_handle())
    }

    pub fn as_file(&self) -> &File {
        &self.file
    }

    pub fn as_file_mut(&mut self) -> &mut File {
        &mut self.file
    }
}
