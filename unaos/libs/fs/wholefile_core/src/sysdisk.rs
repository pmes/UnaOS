//! SYSDISK (LEDGER SR10494, SR10495): which disks a kernel with accounts may write, one disk at a time, and which one its own
//! files go to. Pure: the caller names the disks and says what it knows of them.

/// What is known of one disk when a write to it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    /// This kernel was found on it, or the accounts are on it.
    pub chosen: bool,
    /// A person was signed in while it was in the computer.
    pub opened: bool,
    /// It can be pulled out.
    pub removable: bool,
}

/// Is a write to `d` refused? `decided`: the accounts question is answered. Until then a disk that cannot be pulled stays open:
/// the question itself asks whether it can take accounts. `session`: a person is signed in, and may write any disk.
pub fn held(d: Disk, decided: bool, session: bool) -> bool {
    !d.chosen && !d.opened && !session && (decided || d.removable)
}

/// The disk for the kernel's own files: the root's, else the accounts' when they are saved there. `None`: they stay in memory.
pub fn home<T>(root: Option<T>, accounts: Option<T>) -> Option<T> {
    root.or(accounts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = (Disk, bool, bool)> {
        (0..32u8).map(|b| (Disk { chosen: b & 1 != 0, opened: b & 2 != 0, removable: b & 4 != 0 }, b & 8 != 0, b & 16 != 0))
    }

    #[test]
    fn choosing_one_disk_opens_that_disk_only() {
        let stick = Disk { chosen: false, opened: false, removable: true };
        let card = Disk { chosen: true, opened: false, removable: false };
        for decided in [false, true] {
            assert!(!held(card, decided, false));
            assert!(held(stick, decided, false));
        }
        // a second fixed disk too, once the accounts question is answered
        let other = Disk { chosen: false, opened: false, removable: false };
        assert!(!held(other, false, false));
        assert!(held(other, true, false));
    }

    #[test]
    fn a_person_writes_any_disk_and_a_write_begun_then_is_not_cut_by_the_log_out() {
        for (d, decided, session) in all() {
            if session || d.opened || d.chosen {
                assert!(!held(d, decided, session), "{d:?}");
            } else {
                assert_eq!(held(d, decided, session), decided || d.removable, "{d:?}");
            }
        }
    }

    #[test]
    fn the_kernels_files_go_to_the_root_then_to_the_accounts_disk_and_nowhere_else() {
        assert_eq!(home(Some("root"), Some("accounts")), Some("root"));
        assert_eq!(home(None, Some("accounts")), Some("accounts"));
        assert_eq!(home::<&str>(None, None), None);
    }
}
