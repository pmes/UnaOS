//! USBTURN (LEDGER SR11149): a write that was never sent leaves no doubt. The root record's write and block 0's, refused before
//! and after sending.
use unafs::storage::{BlockDevice, Error, MemDevice};
use std::{cell::Cell, rc::Rc};
use unafs::{KdfParams, KeySlot, UnaFS};

struct Dev {
    d: MemDevice,
    /// Refuse the next root record (`Some(1)`) or block 0 (`Some(0)`).
    refuse: Rc<Cell<Option<u64>>>,
    /// After it every read is refused too, as by a controller that somebody else has.
    deaf: Rc<Cell<bool>>,
    /// It says that nothing was sent (the control: it does not).
    says: bool,
    unsent: bool,
}

impl Dev {
    fn hit(&mut self, id: u64) -> Result<(), Error> {
        self.unsent = false;
        if self.refuse.get() == Some(id) {
            self.refuse.set(None);
            self.deaf.set(true);
            self.unsent = self.says;
            return Err(Error::OutOfBounds(id));
        }
        Ok(())
    }
}

impl BlockDevice for Dev {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        if self.deaf.get() {
            return Err(Error::OutOfBounds(id));
        }
        self.d.read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        self.hit(id)?;
        self.d.write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.d.block_count()
    }
    fn flush(&mut self) -> Result<(), Error> {
        self.d.flush()
    }
    fn write_unsent(&self) -> bool {
        self.unsent
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), Error> {
        self.hit(id)?;
        self.d.write_sector_in_block(id, sector, buf)
    }
}

fn volume(says: bool) -> (UnaFS<Dev>, Rc<Cell<Option<u64>>>, Rc<Cell<bool>>, u64) {
    let (refuse, deaf) = (Rc::new(Cell::new(None)), Rc::new(Cell::new(false)));
    let mut fs = UnaFS::format(Dev { d: MemDevice::with_blocks(2048), refuse: refuse.clone(), deaf: deaf.clone(), says, unsent: false }, 8).unwrap();
    let root = fs.resolve_path("/").unwrap();
    fs.create_file(root, "a".into()).unwrap();
    (fs, refuse, deaf, root)
}

fn slot() -> KeySlot {
    let mut n = 0u8;
    KeySlot::seal(b"pw", KdfParams { m_kib: 19 * 1024, t: 2, p: 1 }, &mut |b| b.iter_mut().for_each(|x| { n = n.wrapping_add(1); *x = n })).unwrap().0
}

/// Is what the last failed write left on the disk in doubt?
fn doubt(says: bool, block: u64) -> bool {
    let (mut fs, refuse, deaf, root) = volume(says);
    let s = slot();
    refuse.set(Some(block));
    let r = if block == 0 { fs.set_key_slot(s.clone()) } else { fs.create_file(root, "b".into()).map(|_| ()) };
    let sure = matches!(r, Err(ref e) if format!("{e:?}").contains("OutOfBounds"));
    assert!(r.is_err());
    deaf.set(false);
    if fs.writes_closed() {
        fs.reopen_writes().unwrap();
    }
    // The next one is made either way, once the disk answers.
    if block == 0 { fs.set_key_slot(s.clone()).unwrap() } else { fs.create_file(root, "b".into()).map(|_| ()).unwrap() }
    let names: Vec<_> = fs.ls(root).unwrap().iter().map(|e| e.name.clone()).collect();
    assert!(names.contains(&"a".to_string()) && names.contains(&"b".to_string()) == (block != 0));
    assert!(fs.key_slot() == (block == 0).then_some(&s));
    !sure
}

#[test]
fn a_write_that_was_never_sent_leaves_no_doubt() {
    for block in [0, 1] {
        assert!(!doubt(true, block), "block {block}");
        assert!(doubt(false, block), "block {block}: the control");
    }
}
