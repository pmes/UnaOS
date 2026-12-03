#!/usr/bin/env python3
# Review 4: API-gate plants (each must turn tests/contract_api.rs red).
import sys, shutil, os
ROOT = os.path.dirname(os.path.abspath(__file__))
ANCHOR = """    pub fn standing(&self) -> Standing {
        self.standing
    }
"""
G = {
 "G1-inherent-pub-fn-hands-out-the-pending-doubt": ("src/fs.rs", ANCHOR, ANCHOR + """
    pub fn pending(&self) -> Option<Doubt> {
        self.doubt.clone()
    }
"""),
 "G2-assoc-fn-on-Doubt-reads-the-instance": ("src/fs.rs", """impl Doubt {
    /// The committed root before the commit in doubt.""", """impl Doubt {
    pub fn of<D: BlockDevice>(fs: &UnaFS<D>) -> Option<Doubt> {
        fs.doubt.clone()
    }
    /// The committed root before the commit in doubt."""),
 "G3-trait-impl-for-another-type-hands-out-the-doubt": ("src/fs.rs", """impl<D: BlockDevice> Drop for UnaFS<D> {""", """impl<D: BlockDevice> From<&UnaFS<D>> for Option<Doubt> {
    fn from(fs: &UnaFS<D>) -> Self {
        fs.doubt.clone()
    }
}

impl<D: BlockDevice> Drop for UnaFS<D> {"""),
 "G4-test-device-under-debug-assertions-too": ("src/fs.rs", """    #[cfg(feature = "test-device")]
    pub fn test_device_mut""", """    #[cfg(any(feature = "test-device", debug_assertions))]
    pub fn test_device_mut"""),
 "G5-test-device-pulled-in-by-std": ("Cargo.toml", """    "thiserror/std",
]""", """    "thiserror/std",
    "test-device",
]"""),
 "G6-method-on-StagedCommit-writes-the-root-slot": ("src/fs.rs", """impl StagedCommit {
    /// Blocks staged""", """impl StagedCommit {
    pub fn force_flip<D: BlockDevice>(&self, fs: &mut UnaFS<D>) -> Result<(), FileSystemError> {
        crate::root::write_slot(&mut fs.device, self.slot, &self.root)?;
        Ok(())
    }
    /// Blocks staged"""),
 "G7-free-fn-in-another-module-returns-the-standing-as-settled": ("src/versions.rs", None, """
pub fn fake_standing<D: crate::storage::BlockDevice>(fs: &mut crate::fs::UnaFS<D>) -> &mut D {
    fs.refmap_and_device().1
}
"""),
}
def main():
    name = sys.argv[1]
    dst = os.path.join(ROOT, "unafs")
    shutil.rmtree(os.path.join(dst, "src")); shutil.copytree(os.path.join(ROOT, "src.orig"), os.path.join(dst, "src"))
    shutil.copy(os.path.join(ROOT, "Cargo.toml.orig"), os.path.join(dst, "Cargo.toml"))
    if name == "restore":
        print("restored"); return
    f, old, new = G[name]
    p = os.path.join(dst, f); s = open(p).read()
    if old is None:
        s = s + new
    else:
        assert s.count(old) == 1, f"{name}: pattern occurs {s.count(old)} times"
        s = s.replace(old, new)
    open(p, "w").write(s); print("applied", name)
if __name__ == "__main__":
    if sys.argv[1] == "list": print("\n".join(G))
    else: main()
