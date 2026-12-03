#!/usr/bin/env python3
# Review 4 mutations: one deliberate break of the contract code at a time, applied to the scratch COPY of the crate.
import sys, shutil, os
ROOT = os.path.dirname(os.path.abspath(__file__))
M = {
 "M1-no-flush-before-readback": ("fs.rs", [(
"""        if device.flush().is_err() {
            return Landing::Unknown(self.clone());
        }
        match crate::root::read_active(device) {""",
"""        match crate::root::read_active(device) {""")]),
 "M2-landed-without-post-slot-flush": ("fs.rs", [(
"""        self.device.flush()?;
        self.armed = None;""",
"""        self.armed = None;""")]),
 "M3-verb-answers-the-instances-pending-doubt": ("fs.rs", [(
"""            (Err(cause), _, _) => Replaced::NotLanded { cause, unwound },""",
"""            (Err(cause), _, _) => match self.doubt.clone() {
                Some(doubt) => Replaced::Unknown { cause, doubt },
                None => Replaced::NotLanded { cause, unwound },
            },""")]),
 "M4-resolve-compares-generation-only": ("fs.rs", [(
"""            Ok(Some((rec, _))) if rec == self.old => Landing::NotLanded,
            Ok(Some((rec, _))) if rec == self.new => {""",
"""            Ok(Some((rec, _))) if rec.generation == self.old.generation => Landing::NotLanded,
            Ok(Some((rec, _))) if rec.generation == self.new.generation => {""")]),
 "M5-latch-never-latches": ("storage.rs", [(
"""            if self.failed.is_none() {
                self.failed = Some(alloc::format!("{e}"));
            }""",
"""            let _ = e;""")]),
 "M6-barrier-flush-error-swallowed": ("fs.rs", [(
"""        self.device.flush()?;

        self.commit_flip(new_root, slot)""",
"""        let _ = self.device.flush();

        self.commit_flip(new_root, slot)""")]),
 "M7-post-slot-flush-error-swallowed": ("fs.rs", [(
"""        self.device.flush()?;
        self.armed = None;""",
"""        let _ = self.device.flush();
        self.armed = None;""")]),
 "M8-answer-ignores-call-landed": ("fs.rs", [(
"""            Err(_) if self.call_landed => Ok(T::default()),
""", "")]),
 "M9-read-view-without-flush": ("fs.rs", [(
"""        self.device.flush().map_err(|_| FileSystemError::MustRemount)?;
        let loaded = Self::load_committed(&mut self.device, &self.superblock).map_err(|_| FileSystemError::MustRemount)?;""",
"""        let loaded = Self::load_committed(&mut self.device, &self.superblock).map_err(|_| FileSystemError::MustRemount)?;""")]),
 "M10-slot-writes-counted-after-the-write": ("fs.rs", [(
"""        self.stats.slot_writes_issued += 1;
        // 5. The atomic point: ONE 512 B write to the INACTIVE slot.
        crate::root::write_slot(&mut self.device, slot, &new_root)?;""",
"""        // 5. The atomic point: ONE 512 B write to the INACTIVE slot.
        crate::root::write_slot(&mut self.device, slot, &new_root)?;
        self.stats.slot_writes_issued += 1;""")]),
 "M11-missing-identity-reads-as-match": ("fs.rs", [(
"""        let Some(ident) = &self.ident else {
            return false;
        };""",
"""        let Some(ident) = &self.ident else {
            return true;
        };""")]),
 "M12-write-staged-flush-error-swallowed": ("fs.rs", [(
"""            device.write_block(*b, bytes)?;
        }
        device.flush()?;""",
"""            device.write_block(*b, bytes)?;
        }
        let _ = device.flush();""")]),
 "M13-file-registry-not-consulted": ("storage.rs", [(
"""            if let Some((_, e)) = reg.iter().find(|(k, _)| *k == self.key) {
                self.inner.failed = Some(e.clone());
            }""",
"""            let _ = &reg;""")]),
 "M14-drop-commit-doubt-keeps-its-cause": ("fs.rs", [(
"""                r = Err(if self.standing == Standing::Settled { e } else { FileSystemError::MustRemount });
                break;
            }
            if self.standing != Standing::Settled {""",
"""                r = Err(e);
                break;
            }
            if self.standing != Standing::Settled {""")]),
 "M15-unknown-instance-reloads-and-stays-settled": ("fs.rs", [(
"""                        self.standing = Standing::Unknown;
                        self.doubt = Some(d);
                        reload = false;""",
"""                        self.doubt = Some(d);""")]),
 "M16-identity-skips-held-blocks": ("fs.rs", [(
"""                    self.device.write_block(*b, bytes)?;
                    self.written.note(*b, bytes); // UNAFSCONTRACT2 (SR10246)
                }
                Some(v) => {""",
"""                    self.device.write_block(*b, bytes)?;
                }
                Some(v) => {""")]),
}
def main():
    name = sys.argv[1]
    src = os.path.join(ROOT, "unafs", "src")
    shutil.rmtree(src); shutil.copytree(os.path.join(ROOT, "src.orig"), src)
    if name == "restore":
        print("restored"); return
    f, subs = M[name]
    p = os.path.join(src, f); s = open(p).read()
    for old, new in subs:
        n = s.count(old)
        assert n == 1, f"{name}: pattern occurs {n} times"
        s = s.replace(old, new)
    open(p, "w").write(s)
    print("applied", name)
if __name__ == "__main__":
    if sys.argv[1] == "list": print("\n".join(M))
    else: main()
