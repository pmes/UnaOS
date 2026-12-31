//! ONESAVE (LEDGER SR11149): the kernel's save of a file of its own (`fs/sysleaf.rs`): the old leaf and a left-over temp go and the new
//! leaf comes, in one commit. The power is cut before every write in turn: the leaf is the old one or the new one, whole.
use std::collections::BTreeMap;
use std::{cell::Cell, cell::RefCell, rc::Rc};
use unafs::inode::AttributeValue;
use unafs::storage::{BlockDevice, Error, MemDevice};
use unafs::{Replaced, UnaFS};

#[derive(Clone)]
struct Dev {
    d: Rc<RefCell<MemDevice>>,
    /// Writes until the power goes.
    left: Rc<Cell<u32>>,
}

impl Dev {
    fn on(&self, id: u64) -> Result<(), Error> {
        let n = self.left.get();
        self.left.set(n.saturating_sub(1));
        if n == 0 { Err(Error::OutOfBounds(id)) } else { Ok(()) }
    }
}

impl BlockDevice for Dev {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.d.borrow_mut().read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        self.on(id)?;
        self.d.borrow_mut().write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.d.borrow().block_count()
    }
    fn flush(&mut self) -> Result<(), Error> {
        self.d.borrow_mut().flush()
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), Error> {
        self.on(id)?;
        self.d.borrow_mut().write_sector_in_block(id, sector, buf)
    }
}

const LIVE: &str = "USERS.DAT";
const TMP: &str = "USERS.NEW";

fn rows() -> BTreeMap<String, AttributeValue> {
    BTreeMap::from([("owner".into(), AttributeValue::String("kernel".into()))])
}

fn one_save(fs: &mut UnaFS<Dev>, dir: u64, data: &[u8]) -> bool {
    fs.set_autocommit(false);
    for n in [TMP, LIVE] {
        let _ = fs.unlink(dir, n);
    }
    let id = match fs.replace_fresh(dir, LIVE, &rows(), data) {
        Replaced::Staged(id) => id,
        _ => return false,
    };
    assert_eq!(fs.read_data(id, 0, data.len() as u64).unwrap(), data);
    fs.commit().is_ok()
}

/// The save as it was: every step a commit of its own.
fn many_saves(fs: &mut UnaFS<Dev>, dir: u64, data: &[u8]) -> bool {
    (|| {
        let _ = fs.unlink(dir, TMP);
        let id = fs.create_file(dir, TMP.into())?;
        fs.set_attribute(id, "owner".into(), AttributeValue::String("kernel".into()))?;
        fs.write_data(id, 0, data)?;
        let _ = fs.unlink(dir, LIVE);
        fs.rename(dir, TMP, dir, LIVE)
    })()
    .is_ok()
}

fn leaf(fs: &mut UnaFS<Dev>, dir: u64, name: &str) -> Option<Vec<u8>> {
    let id = fs.ls(dir).unwrap().iter().find(|e| e.name == name)?.inode_id;
    let ino = fs.read_inode(id).unwrap();
    assert!(name == TMP || ino.attributes.get("owner") == Some(&AttributeValue::String("kernel".into())));
    assert!(fs.versions(id).unwrap().is_empty(), "an old hash stays readable");
    Some(fs.read_data(id, 0, ino.size).unwrap())
}

/// Every cut of `save`: `(cuts, cuts that left an empty temp, cuts without a leaf although there was one)`.
fn cuts(save: fn(&mut UnaFS<Dev>, u64, &[u8]) -> bool, old: Option<&[u8]>, left_over: bool) -> (u32, u32, u32) {
    let new = vec![7u8; 5000];
    let (mut n, mut empty, mut none) = (0, 0, 0);
    loop {
        let dev = Dev { d: Rc::new(RefCell::new(MemDevice::with_blocks(2048))), left: Rc::new(Cell::new(u32::MAX)) };
        let mut fs = UnaFS::format(dev.clone(), 8).unwrap();
        let dir = fs.resolve_path("/").unwrap();
        if let Some(o) = old {
            assert!(one_save(&mut fs, dir, o));
            fs.set_autocommit(true);
        }
        if left_over {
            fs.create_file(dir, TMP.into()).unwrap();
        }
        dev.left.set(n);
        let done = save(&mut fs, dir, &new);
        drop(fs);
        dev.left.set(u32::MAX);
        let mut fs = UnaFS::mount(dev).unwrap();
        assert!(fs.fsck(false).unwrap().is_clean());
        let (l, t) = (leaf(&mut fs, dir, LIVE), leaf(&mut fs, dir, TMP));
        if done {
            assert_eq!(l.as_deref(), Some(&new[..]));
            assert_eq!(t, None);
            return (n, empty, none);
        }
        assert!(l.is_none() || l.as_deref() == old || l.as_deref() == Some(&new[..]));
        empty += (!left_over && t.is_some_and(|t| t.is_empty())) as u32;
        none += (old.is_some() && l.is_none()) as u32;
        n += 1;
        assert!(n < 500);
    }
}

#[test]
fn a_cut_leaves_the_old_leaf_or_the_new_one() {
    for old in [None, Some(&[1u8; 3000][..])] {
        for left_over in [false, true] {
            let (n, empty, none) = cuts(one_save, old, left_over);
            assert!(n > 3);
            assert_eq!((empty, none), (0, 0));
        }
    }
}

/// The control: the same cuts find both faults in the save as it was.
#[test]
fn the_save_in_many_steps_leaves_an_empty_temp_and_a_moment_without_a_leaf() {
    assert!(cuts(many_saves, None, false).1 > 0);
    assert!(cuts(many_saves, Some(&[1u8; 3000]), false).2 > 0);
}
