//! `gpt::choose_volume`: the volume the loader came from, wherever it stands in the table.
use amber_core::gpt::{choose_volume, MAX_CANDIDATES};

/// A disk by partition: `Ok(Some(serial))` a FAT volume, `Ok(None)` another system's, `Err` unreadable.
type Disk = Vec<Result<Option<u32>, &'static str>>;

fn choose(disk: &Disk, boot: Option<u32>) -> (Result<Option<usize>, &'static str>, usize) {
    let spans: Vec<(u64, u64)> = (0..disk.len() as u64).map(|i| (i, 1)).collect();
    let mut reads = 0;
    let r = choose_volume(&spans, boot, |(i, _)| {
        reads += 1;
        disk[i as usize].map(|v| v.map(|serial| (serial, i as usize)))
    }, |e| *e == "busy");
    // "Passed over" is said when, and only when, a volume that was not the sought one is given on a disk with an unreadable partition.
    let (errs, unread) = (disk.iter().take(MAX_CANDIDATES).any(|v| v.is_err()), r.as_ref().is_ok_and(|c| c.as_ref().is_some_and(|c| c.passed)));
    let other = r.as_ref().is_ok_and(|c| c.as_ref().is_some_and(|c| disk[c.at] != Ok(boot)));
    assert_eq!(unread, boot.is_some() && errs && other, "{disk:?}");
    (r.map(|v| v.map(|c| { assert_eq!(c.at, c.volume); c.volume })), reads)
}

const MAC: u32 = 0x0B0B_0B0B;
const OURS: u32 = 0xA5A5_0001;

#[test]
fn beside_macos_the_loaders_volume_not_the_macs() {
    let d: Disk = vec![Ok(Some(MAC)), Ok(None), Ok(Some(OURS)), Ok(None)];
    assert_eq!(choose(&d, Some(OURS)), (Ok(Some(2)), 3));
}

/// The four tables of the other seat's fixture. With ours first a reader by order looks right too, and of two start partitions
/// of ours the first is not always the one the loader came from.
#[test]
fn four_tables_and_the_loader_from_each_of_ours() {
    const SECOND: u32 = 0xA5A5_0002;
    let (mac, apfs, ours, unafs, second) = (Ok(Some(MAC)), Ok(None), Ok(Some(OURS)), Ok(None), Ok(Some(SECOND)));
    let tables: [(Disk, &[(u32, usize)]); 4] = [
        (vec![mac, apfs, ours, unafs], &[(OURS, 2), (MAC, 0)]),
        (vec![ours, unafs, mac, apfs], &[(OURS, 0), (MAC, 2)]),
        (vec![ours, unafs, second], &[(OURS, 0), (SECOND, 2)]),
        (vec![second, ours, unafs], &[(OURS, 1), (SECOND, 0)]),
    ];
    for (disk, want) in &tables {
        for &(boot, at) in *want {
            assert_eq!(choose(disk, Some(boot)).0, Ok(Some(at)), "{disk:?} from {boot:#x}");
        }
        assert_eq!(choose(disk, None).0, Ok(Some(0)));
    }
}

#[test]
fn a_start_from_elsewhere_or_unnamed_is_the_first() {
    let d: Disk = vec![Ok(None), Ok(Some(MAC)), Ok(Some(OURS))];
    assert_eq!(choose(&d, Some(7)).0, Ok(Some(1)));
    assert_eq!(choose(&d, None), (Ok(Some(1)), 2)); // as before: nothing is read past the first
    assert_eq!(choose(&vec![Ok(None)], Some(7)).0, Ok(None));
    assert_eq!(choose(&vec![], Some(7)).0, Ok(None));
}

#[test]
fn an_unreadable_candidate_never_hides_the_loaders_volume() {
    assert_eq!(choose(&vec![Err("io"), Ok(Some(OURS))], Some(OURS)).0, Ok(Some(1)));
    assert_eq!(choose(&vec![Ok(Some(MAC)), Err("io"), Ok(Some(OURS))], Some(OURS)).0, Ok(Some(2)));
    assert_eq!(choose(&vec![Ok(Some(OURS)), Err("io")], Some(OURS)).0, Ok(Some(0)));
}

/// A busy disk is asked again: the Mac's volume is not the answer while ours may be the one that did not get its turn.
#[test]
fn a_busy_candidate_is_asked_again_unless_ours_is_found() {
    assert_eq!(choose(&vec![Ok(Some(MAC)), Err("busy")], Some(OURS)).0, Err("busy"));
    assert_eq!(choose(&vec![Ok(Some(MAC)), Ok(None), Err("busy"), Err("io")], Some(OURS)).0, Err("busy"));
    assert_eq!(choose(&vec![Err("io"), Err("busy")], Some(OURS)).0, Err("busy"));
    assert_eq!(choose(&vec![Err("busy"), Ok(Some(OURS))], Some(OURS)).0, Ok(Some(1)));
    assert_eq!(choose(&vec![Err("busy"), Ok(Some(MAC))], None), (Err("busy"), 1));
}

/// The rule before there was a choice: in table order the first volume, or the first error.
#[test]
fn with_no_match_the_answer_is_the_old_one() {
    let kinds = [Ok(None), Ok(Some(MAC)), Err("io")];
    for n in 0..81usize {
        let d: Disk = (0..4).map(|k| kinds[n / 3usize.pow(k) % 3]).collect();
        let old = d.iter().enumerate().find(|(_, v)| **v != Ok(None)).map_or(Ok(None), |(i, v)| v.map(|_| Some(i)));
        assert_eq!(choose(&d, Some(OURS)).0, old, "{d:?}");
        assert_eq!(choose(&d, None).0, old, "{d:?}");
    }
}

#[test]
fn twins_give_the_first_and_the_walk_is_bounded() {
    assert_eq!(choose(&vec![Ok(Some(MAC)), Ok(Some(OURS)), Ok(Some(OURS))], Some(OURS)).0, Ok(Some(1)));
    let mut d: Disk = vec![Ok(Some(MAC)); 500];
    d[400] = Ok(Some(OURS));
    assert_eq!(choose(&d, Some(OURS)), (Ok(Some(0)), MAX_CANDIDATES));
}
