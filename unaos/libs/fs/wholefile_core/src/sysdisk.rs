//! SYSDISK (LEDGER SR10494, SR10495, SR10498, SR10499): which disks a kernel with accounts may write, one disk at a time, and which one its own
//! files go to. Pure: the caller names the disks and says what it knows of them.

/// What is known of one disk when a write to it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    /// This kernel was found on it, or the accounts are on it.
    pub chosen: bool,
    /// It can be pulled out.
    pub removable: bool,
}

/// Is a write to `d` refused? `decided`: the accounts question is answered. Until then a disk that cannot be pulled stays open:
/// the question itself asks whether it can take accounts. `session`: a person is signed in, and may write any disk; their Log
/// Out closes it again.
pub fn held(d: Disk, decided: bool, session: bool) -> bool {
    !d.chosen && !session && (decided || d.removable)
}

/// The disk for the kernel's own files: the root's, else the accounts' when they are saved there. `None`: they stay in memory.
pub fn home<T>(root: Option<T>, accounts: Option<T>) -> Option<T> {
    root.or(accounts)
}

/// Which of the disks that carry the running kernel the computer started from (SR10499). `serials`: their FAT volumes' serials;
/// `loader`: the one the loader read from the volume it started from, `None` when it is missing or a placeholder.
pub fn started_from(serials: &[u32], loader: Option<u32>) -> Result<usize, Unknown> {
    let mut hits = (0..serials.len()).filter(|&i| loader.is_none_or(|l| serials[i] == l));
    match (hits.next(), hits.next()) {
        (Some(i), None) => Ok(i),
        (None, _) => Err(Unknown::NotHere),
        _ => Err(Unknown::Several),
    }
}

/// Why it is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unknown {
    /// More than one disk could be it.
    Several,
    /// None of them is.
    NotHere,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choosing_one_disk_opens_that_disk_only() {
        let stick = Disk { chosen: false, removable: true };
        let card = Disk { chosen: true, removable: false };
        for decided in [false, true] {
            assert!(!held(card, decided, false));
            assert!(held(stick, decided, false));
        }
        // a second fixed disk too, once the accounts question has a screen
        let other = Disk { chosen: false, removable: false };
        assert!(!held(other, false, false));
        assert!(held(other, true, false));
    }

    #[test]
    fn a_person_writes_any_disk_and_the_log_out_closes_it() {
        for b in 0..8u8 {
            let (d, decided) = (Disk { chosen: b & 1 != 0, removable: b & 2 != 0 }, b & 4 != 0);
            assert!(!held(d, decided, true), "{d:?}");
            assert_eq!(held(d, decided, false), !d.chosen && (decided || d.removable), "{d:?}");
        }
    }

    #[test]
    fn the_kernels_files_go_to_the_root_then_to_the_accounts_disk_and_nowhere_else() {
        assert_eq!(home(Some("root"), Some("accounts")), Some("root"));
        assert_eq!(home(None, Some("accounts")), Some("accounts"));
        assert_eq!(home::<&str>(None, None), None);
    }

    #[test]
    fn the_update_goes_to_the_disk_the_computer_started_from() {
        // the stick and the microSD cloned from it: the loader's serial tells them apart
        assert_eq!(started_from(&[7, 9], Some(9)), Ok(1));
        assert_eq!(started_from(&[7, 9], Some(7)), Ok(0));
        // one disk, and a loader that could not read a serial
        assert_eq!(started_from(&[7], None), Ok(0));
        // it cannot be told
        assert_eq!(started_from(&[7, 9], None), Err(Unknown::Several));
        assert_eq!(started_from(&[7, 7], Some(7)), Err(Unknown::Several));
        assert_eq!(started_from(&[7], Some(9)), Err(Unknown::NotHere));
        assert_eq!(started_from(&[], None), Err(Unknown::NotHere));
    }
}
