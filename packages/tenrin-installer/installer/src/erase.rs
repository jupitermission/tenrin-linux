//! Takes away what would make a used disk's old contents be recognised.
use crate::{Slot, MIB};
use anyhow::{Context, Result};
use std::{fs::File, ops::Range, os::unix::fs::FileExt};

/// Enough for every signature kept near the start of a partition, the spare
/// LUKS2 header (up to 4 MiB in) among them.
const START: u64 = 16 * MIB;
/// RAID and ZFS keep theirs near the end.
const END: u64 = MIB;

/// The parts of the disk to write zeros over: what lies outside the new
/// partitions, which holds both copies of the old partition table, and the
/// start and end of each new one. The rest is left, as reading or writing a
/// whole disk takes hours; the new encryption covers it as it fills.
pub(crate) fn stale(disk_size: u64, slots: &[Slot; 2]) -> Vec<Range<u64>> {
    let mut ranges = vec![];
    let mut at = 0;
    for slot in slots {
        let end = slot.start + slot.size;
        ranges.extend([
            at..slot.start,
            slot.start..slot.start + START,
            end - END..end,
        ]);
        at = end;
    }
    ranges.push(at..disk_size);
    ranges.retain(|range| !range.is_empty());
    ranges
}

/// Only for a disk that is claimed and has just been checked.
pub(crate) fn wipe(file: &File, ranges: &[Range<u64>]) -> Result<()> {
    let zeros = vec![0; MIB as usize];
    for range in ranges {
        let mut at = range.start;
        while at < range.end {
            let size = (range.end - at).min(MIB);
            file.write_all_at(&zeros[..size as usize], at)
                .context("Could not erase the disk")?;
            at += size;
        }
    }
    file.sync_all().context("Could not erase the disk")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout, GIB};
    use uuid::Uuid;

    #[test]
    fn covers_the_tables_and_each_new_partition() {
        let size = 32 * GIB + 12345 * 512;
        let slots = layout(size, &Uuid::new_v4(), &Uuid::new_v4());
        let ranges = stale(size, &slots);
        let covers = |from: u64, to: u64| {
            (from..to)
                .step_by(512)
                .all(|at| ranges.iter().any(|r| r.contains(&at)))
        };
        // The first table, then the spare one, which is the last 33 sectors.
        assert!(covers(0, 34 * 4096));
        assert!(covers(size - 33 * 4096, size));
        for slot in &slots {
            let end = slot.start + slot.size;
            assert!(covers(slot.start, slot.start + START));
            assert!(covers(end - END, end));
            assert!(!covers(slot.start, slot.start + START + 512));
        }
        assert!(ranges.iter().all(|r| r.end <= size));
        assert!(ranges.iter().map(|r| r.end - r.start).sum::<u64>() < 40 * MIB);
    }
    #[test]
    fn writes_zeros_there_and_nowhere_else() {
        let path = std::env::temp_dir().join(format!("tenrin-wipe-{}", Uuid::new_v4()));
        std::fs::write(&path, vec![7; 3 * MIB as usize]).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        let ranges = [0..512, MIB..2 * MIB + 512];
        wipe(&file, &ranges).unwrap();
        for (at, byte) in std::fs::read(&path).unwrap().into_iter().enumerate() {
            let inside = ranges.iter().any(|r| r.contains(&(at as u64)));
            assert_eq!(byte, if inside { 0 } else { 7 }, "{at}");
        }
        // It can't be written, so nothing claims it was erased.
        let read_only = File::open(&path).unwrap();
        assert!(wipe(&read_only, &ranges).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
