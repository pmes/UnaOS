#!/usr/bin/env python3
# UNAFSCONTRACT5 (SR10261) mutation pass (from mutate4.py): one mutation at a time on a worktree of the committed tip (path as argv[1]).
# usage: mutate4.py <worktree> list | apply <name> | restore
import sys, os, shutil

M = {
 'X2-notlanded-without-identity': ('src/fs.rs', [('                None => Self::ident_check(&self.ident, device).map(|()| Landing::NotLanded),', '                None => Ok(Landing::NotLanded),')]),
 'X3-block0-not-checked': ('src/fs.rs', [('            None => return Err(Unsettled::Superblock),\n            Some(v) if v != self.b0 && Some(v) != self.b0_alt => return Err(Unsettled::OtherVolume),', '            None => {}\n            Some(v) if v != self.b0 && Some(v) != self.b0_alt => {}')]),
 'X18-missing-identity-matches': ('src/fs.rs', [('        let Some(ident) = ident else {\n            return Err(Unsettled::NoIdentity);\n        };', '        let Some(ident) = ident else {\n            return Ok(());\n        };')]),
 'X20-generation-behind-not-told': ('src/fs.rs', [('        Err(if active.generation < self.old.generation { Unsettled::Behind } else { Unsettled::Neither })', '        Err(Unsettled::Neither)')]),
 'X4-slot-put-back-removed': ('src/fs.rs', [('                    if a.write_failed && matches!(u.why, Some(Unsettled::NoRoot) | Some(Unsettled::Behind)) {', '                    if false && a.write_failed && matches!(u.why, Some(Unsettled::NoRoot) | Some(Unsettled::Behind)) {')]),
 'X21-put-back-only-on-noroot': ('src/fs.rs', [('                    if a.write_failed && matches!(u.why, Some(Unsettled::NoRoot) | Some(Unsettled::Behind)) {', '                    if a.write_failed && matches!(u.why, Some(Unsettled::NoRoot)) {')]),
 'X6-write-failed-never-set': ('src/fs.rs', [('                a.write_failed = true;', '                a.write_failed = false;')]),
 'X22-at-risk-ignores-medium': ('src/fs.rs', [('        self.write_failed && self.why.is_some_and(Unsettled::about_the_medium)', '        false && self.write_failed && self.why.is_some_and(Unsettled::about_the_medium)')]),
 'X16-drop-cause-folds-at-risk': ('src/fs.rs', [('            FileSystemError::VolumeAtRisk => e,\n            e if standing == Standing::Settled => e,', '            e if standing == Standing::Settled => e,')]),
 'X17-drop-cause-keeps-own-cause': ('src/fs.rs', [('            e if standing == Standing::Settled => e,\n            _ => FileSystemError::MustRemount,', '            e => e,')]),
 'X5-call-landed-before-at-risk': ('src/fs.rs', [('                (Standing::Unknown, Some(d)) if d.at_risk() => {\n                    Err(CommitError { cause: FileSystemError::VolumeAtRisk, fate: CommitFate::Unknown(d.clone()) })\n                }\n                _ if self.call_landed => Ok(T::default()),', '                _ if self.call_landed => Ok(T::default()),\n                (Standing::Unknown, Some(d)) if d.at_risk() => {\n                    Err(CommitError { cause: FileSystemError::VolumeAtRisk, fate: CommitFate::Unknown(d.clone()) })\n                }')]),
 'X7-block0-put-back-removed': ('src/fs.rs', [('        let _ = self.device.write_block(0, &old).and_then(|_| self.device.flush());', '        let _ = &old;')]),
 'X8-block0-readback-skipped': ('src/fs.rs', [('        match self.block0_now() {\n            Ok(d) if d == dn => {\n                self.b0 = new;\n                return Block0::New;\n            }\n            Ok(d) if d == dold => return Block0::Old(e.into()),\n            _ => {}\n        }\n', '')]),
 'X23-block0-at-risk-not-held': ('src/fs.rs', [('                self.hold_at_risk(d);\n                return Err(FileSystemError::VolumeAtRisk);', '                let _ = d;\n                return Err(FileSystemError::VolumeAtRisk);')]),
 'X13-carried-not-attached': ('src/fs.rs', [('                            u.carried = Some(self.landed_written.ident());', '                            let _ = &u;')]),
 'X14-carried-not-checked': ('src/fs.rs', [('                Some(ident) => Self::ident_check(ident, device).map(|()| Landing::Landed)', '                Some(_ident) => Ok(Landing::Landed)')]),
 'X19-landed-identity-not-kept': ('src/fs.rs', [('        self.landed_written = core::mem::replace(&mut self.written, Written::with_cap(cap));', '        let _ = cap;\n        self.written.clear();')]),
 'X9-fault-nospace-not-mapped': ('src/fs.rs', [('            Err(FileSystemError::NoSpace) if faulted => Err(FileSystemError::Storage(StorageError::Io("refcount map leaf unreadable".into()))),', '            Err(FileSystemError::NoSpace) if false && faulted => Err(FileSystemError::Storage(StorageError::Io("refcount map leaf unreadable".into()))),')]),
 'X10-fault-unwind-removed': ('src/fs.rs', [('            if faulted && !staged0 && self.standing == Standing::Settled {', '            if false && faulted && !staged0 && self.standing == Standing::Settled {')]),
 'X11-entry-fault-kept': ('src/fs.rs', [('        if !staged0 && self.refmap.faulted() {\n            let _ = self.refmap.take_fault();\n        }', '')]),
 'X12-fault-unwinds-callers-transaction': ('src/fs.rs', [('            if faulted && !staged0 && self.standing == Standing::Settled {', '            if faulted && self.standing == Standing::Settled {')]),
 'M6-barrier-flush-error-swallowed': ('src/fs.rs', [('        self.device.flush()?;\n\n        self.commit_flip(new_root, slot)', '        let _ = self.device.flush();\n\n        self.commit_flip(new_root, slot)')]),
 'M12-write-staged-flush-error-swallowed': ('src/fs.rs', [('            device.write_block(*b, bytes)?;\n        }\n        device.flush()?;', '            device.write_block(*b, bytes)?;\n        }\n        let _ = device.flush();')]),
 'M16-identity-skips-held-blocks': ('src/fs.rs', [('                    self.device.write_block(*b, bytes)?;\n                    self.written.note(*b, bytes); // UNAFSCONTRACT2 (SR10246)\n                }\n                Some(v) => {', '                    self.device.write_block(*b, bytes)?;\n                }\n                Some(v) => {')]),
 'G1-inherent-pending': ('src/fs.rs', [('    pub fn resolve_doubt(&mut self, doubt: &Doubt) -> Landing {', '    pub fn pending(&self) -> Option<Doubt> { self.doubt.clone() }\n\n    pub fn resolve_doubt(&mut self, doubt: &Doubt) -> Landing {')]),
 'G2-assoc-fn-on-doubt': ('src/fs.rs', [('/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT', 'impl Doubt {\n    pub fn of<D: BlockDevice>(fs: &UnaFS<D>) -> Option<Doubt> { fs.doubt.clone() }\n}\n\n/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT')]),
 'G3-trait-impl-for-another-type': ('src/fs.rs', [('/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT', 'pub struct DoubtOf(pub Option<Doubt>);\nimpl<D: BlockDevice> From<&UnaFS<D>> for DoubtOf {\n    fn from(fs: &UnaFS<D>) -> Self { DoubtOf(fs.doubt.clone()) }\n}\n\n/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT')]),
 'G4-test-device-under-debug-assertions': ('src/fs.rs', [('    #[cfg(feature = "test-device")]\n    pub fn test_device_mut(&mut self) -> &mut D {', '    #[cfg(any(feature = "test-device", debug_assertions))]\n    pub fn test_device_mut(&mut self) -> &mut D {')]),
 'G5-test-device-through-std': ('Cargo.toml', [('std = [\n    "dep:gneiss_pal",', 'std = [\n    "test-device",\n    "dep:gneiss_pal",')]),
 'G6-method-on-stagedcommit': ('src/fs.rs', [('/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT', 'impl StagedCommit {\n    pub fn force_flip<D: BlockDevice>(&self, fs: &mut UnaFS<D>) { let _ = crate::root::write_slot(&mut fs.device, self.slot, &self.root); }\n}\n\n/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT')]),
 'G7-free-fn-in-versions': ('src/versions.rs', [('\nuse ', '\npub fn device_of<D: crate::storage::BlockDevice>(fs: &mut crate::fs::UnaFS<D>) -> &mut D { &mut fs.device }\n\nuse ')]),
 'X15b-carried-answers-notlanded': ('src/fs.rs', [('                Some(ident) => Self::ident_check(ident, device).map(|()| Landing::Landed)', '                Some(ident) => Self::ident_check(ident, device).map(|()| Landing::NotLanded)')]),
 'N1-classify-removed': ('src/fs.rs', [('                    if a.write_failed && matches!(u.why, Some(Unsettled::Flush) | Some(Unsettled::Read)) {', '                    if false && a.write_failed && matches!(u.why, Some(Unsettled::Flush) | Some(Unsettled::Read)) {')]),
 'N2-whole-without-root-check': ('src/fs.rs', [('            Ok(Some((rec, _))) if rec.generation < self.old.generation => Err(Unsettled::Behind),\n            Ok(Some(_)) => Ok(()),\n        }', '            Ok(Some((rec, _))) if rec.generation < self.old.generation => Ok(()),\n            Ok(Some(_)) => Ok(()),\n        }')]),
 'N3-whole-without-flush': ('src/fs.rs', [('        device.flush().map_err(|_| Unsettled::Flush)?;\n        let mut b0 = alloc::vec![0u8; BLOCK_SIZE as usize];', '        let _ = device.flush();\n        let mut b0 = alloc::vec![0u8; BLOCK_SIZE as usize];')]),
 'N4-whole-ignores-block0': ('src/fs.rs', [('            None => return Err(Unsettled::Superblock),\n            Some(v) if v != self.b0 && Some(v) != self.b0_alt => return Err(Unsettled::OtherVolume),\n            Some(_) => {}\n        }\n        match crate::root::read_active(device) {\n            Err(_) => Err(Unsettled::Read),', '            _ => {}\n        }\n        match crate::root::read_active(device) {\n            Err(_) => Err(Unsettled::Read),')]),
 'N5-classify-no-put-back': ('src/fs.rs', [('                                    let _ = w;\n                                    let _ = crate::root::write_slot(&mut self.device, self.active_slot, &a.old).and_then(|_| self.device.flush());', '                                    let _ = w;')]),
 'N6-damage-not-recorded': ('src/fs.rs', [('                                Err(w) if w.is_damage() => {\n                                    u.why = Some(w);', '                                Err(w) if w.is_damage() => {\n                                    let _ = w;')]),
 'N7-damaged-always-false': ('src/fs.rs', [('        self.write_failed && self.why.is_some_and(Unsettled::is_damage)', '        false && self.write_failed && self.why.is_some_and(Unsettled::is_damage)')]),
 'N8-no-look-after-failed-put-back': ('src/fs.rs', [('                        let _ = crate::root::write_slot(&mut self.device, self.active_slot, &a.old).and_then(|_| self.device.flush());\n                        l = d.resolve(&mut self.device);', '                        if crate::root::write_slot(&mut self.device, self.active_slot, &a.old).and_then(|_| self.device.flush()).is_ok() {\n                            l = d.resolve(&mut self.device);\n                        } else {\n                            l = d.unsettled(why.unwrap_or(Unsettled::NoRoot));\n                        }')]),
 'N9-block0-one-look': ('src/fs.rs', [('        let mut why = Unsettled::Flush;\n        for _ in 0..3 {', '        let mut why = Unsettled::Flush;\n        for _ in 0..1 {')]),
 'N10-block0-why-always-damage': ('src/fs.rs', [('            Ok(_) => Unsettled::Superblock,\n            Err(w) => w,\n        };', '            Ok(_) => Unsettled::Superblock,\n            Err(_) => Unsettled::Superblock,\n        };')]),
 'N11-drop-doubt-not-handed': ('src/fs.rs', [('                    CommitFate::Unknown(d) if d.at_risk() => FileSystemError::DropVolumeAtRisk(alloc::boxed::Box::new(d)),\n                    CommitFate::Unknown(d) => FileSystemError::DropInDoubt(alloc::boxed::Box::new(d)),\n                    CommitFate::NotLanded | CommitFate::Refused => Self::drop_cause(self.standing, e.cause),', '                    _ => Self::drop_cause(self.standing, e.cause),')]),
 'N12-drop-at-risk-not-split': ('src/fs.rs', [('                    CommitFate::Unknown(d) if d.at_risk() => FileSystemError::DropVolumeAtRisk(alloc::boxed::Box::new(d)),\n', '')]),
 'N13-dropped-not-counted-at-flip': ('src/fs.rs', [('        self.stats.versions_dropped += core::mem::take(&mut self.txn_versions_dropped); // UNAFSCONTRACT5 (SR10261)', '')]),
 'N14-dropped-not-counted-at-settle': ('src/fs.rs', [('                        self.stats.versions_dropped += core::mem::take(&mut self.txn_versions_dropped); // UNAFSCONTRACT5', '')]),
 'N15-dropped-not-zeroed-on-unwind': ('src/fs.rs', [('        self.txn_versions_dropped = 0; // UNAFSCONTRACT5 (SR10261): what did not land removed nothing', '')]),
 'N16-dropped-added-not-taken': ('src/fs.rs', [('        self.stats.versions_dropped += core::mem::take(&mut self.txn_versions_dropped); // UNAFSCONTRACT5 (SR10261)', '        self.stats.versions_dropped += self.txn_versions_dropped;')]),
 'N17-ring-cap-not-counted': ('src/versions.rs', [('            self.txn_versions_dropped += 1; // UNAFSCONTRACT5 (SR10261): counted where the transaction lands\n', '')]),
 'G8-mut-fn-on-doubt': ('src/fs.rs', [('/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT', 'impl Doubt {\n    pub fn forget_risk(&mut self) { self.write_failed = false; }\n}\n\n/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT')]),
 'G9-pub-field-on-doubt': ('src/fs.rs', [('    write_failed: bool,', '    pub write_failed: bool,')]),
 'G10-derive-default-on-doubt': ('src/fs.rs', [('#[derive(Debug, Clone, PartialEq, Eq)]\npub struct Doubt {', '#[derive(Debug, Clone, PartialEq, Eq, Default)]\npub struct Doubt {')]),
}

def main():
    wt = sys.argv[1]
    crate = os.path.join(wt, "unaos/libs/fs/unafs")
    orig = os.path.join(os.path.dirname(os.path.abspath(__file__)), "mut-orig")
    if sys.argv[2] == "list":
        print("\n".join(M)); return
    # restore every file a mutation can touch from the saved originals
    for f in {v[0] for v in M.values()}:
        src = os.path.join(orig, f.replace("/", "__"))
        if not os.path.exists(src):
            shutil.copy(os.path.join(crate, f), src)
        shutil.copy(src, os.path.join(crate, f))
    if sys.argv[2] == "restore":
        print("restored"); return
    name = sys.argv[3]
    f, subs = M[name]
    p = os.path.join(crate, f); s = open(p).read()
    for old, new in subs:
        n = s.count(old)
        assert n >= 1, f"{name}: pattern occurs {n} times"
        s = s.replace(old, new, 1)
    open(p, "w").write(s)
    print("applied", name)

if __name__ == "__main__":
    main()
