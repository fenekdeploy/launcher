use super::*;

/// An APK's shape: files, a signing block with a v2 entry (and apksigner's padding when
/// `padded`), a central directory and its end record with a comment.
fn apk(padded: bool, comment: &[u8]) -> Vec<u8> {
    let mut out = b"PK\x03\x04 the files ".repeat(50);
    let start = out.len() as u64;
    let mut body = Vec::new();
    entry(&mut body, 0x7109_871a, b"a v2 signature");
    entry(&mut body, 0x6dff_800d, b"a source stamp");
    if padded {
        let fill = (PAGE - (start + 8 + body.len() as u64 + 12 + 24) % PAGE) % PAGE;
        entry(&mut body, PADDING, &vec![0; fill as usize]);
    }
    let size = (body.len() as u64 + 24).to_le_bytes();
    out.extend_from_slice(&size);
    out.extend_from_slice(&body);
    out.extend_from_slice(&size);
    out.extend_from_slice(MAGIC);
    let directory = out.len() as u32;
    let entries = b"PK\x01\x02 the central directory ".repeat(20);
    out.extend_from_slice(&entries);
    out.extend_from_slice(&END_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&directory.to_le_bytes());
    out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
    out.extend_from_slice(comment);
    out
}

/// The file with `value` in entry LINK, as the download host makes it.
fn mark(file: &[u8], value: &[u8]) -> Result<Vec<u8>, Error> {
    let start = file.len().saturating_sub(END_REACH as usize) as u64;
    let (directory, _) = directory(&file[start as usize..], start)?;
    let footer = &file[directory as usize - 24..directory as usize];
    let block = block_start(footer, directory)?;
    let tail = marked(&file[block as usize..], block, LINK, value)?;
    let mut out = file[..block as usize].to_vec();
    out.extend_from_slice(&tail);
    Ok(out)
}

fn link_of(file: &[u8]) -> Option<Vec<u8>> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "apk-mark-{}-{}.apk",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, file).unwrap();
    let out = read_file(&path, LINK);
    std::fs::remove_file(&path).unwrap();
    out
}

#[test]
fn a_mark_is_read_back_and_the_rest_stays() {
    for padded in [false, true] {
        for comment in [&b""[..], b"a comment"] {
            let file = apk(padded, comment);
            let out = mark(&file, b"tt2").unwrap();
            assert_eq!(link_of(&out).as_deref(), Some(&b"tt2"[..]));
            assert_eq!(link_of(&file), None);
            // The files before the block, the central directory and the end record but
            // its offset are the same bytes.
            let (old_dir, old_end) = directory(&file, 0).unwrap();
            let (new_dir, new_end) = directory(&out, 0).unwrap();
            let block = block_start(&file[old_dir as usize - 24..old_dir as usize], old_dir);
            let block = block.unwrap() as usize;
            assert_eq!(&out[..block], &file[..block]);
            assert_eq!(
                &out[new_dir as usize..new_end as usize],
                &file[old_dir as usize..old_end as usize]
            );
            assert_eq!(
                &out[new_end as usize..][..16],
                &file[old_end as usize..][..16]
            );
            assert_eq!(
                &out[new_end as usize + 20..],
                &file[old_end as usize + 20..]
            );
            // The signature's own entries are there, unchanged.
            let tail = &out[block..];
            assert_eq!(
                read(tail, 0x7109_871a).unwrap(),
                Some(&b"a v2 signature"[..])
            );
            assert_eq!(
                read(tail, 0x6dff_800d).unwrap(),
                Some(&b"a source stamp"[..])
            );
            if padded {
                assert_eq!(new_dir % PAGE, 0, "the directory stays on a page");
            }
        }
    }
}

#[test]
fn a_second_mark_takes_the_first_one_s_place() {
    let file = apk(true, b"");
    let once = mark(&file, b"tt2").unwrap();
    let twice = mark(&once, b"yt15").unwrap();
    assert_eq!(link_of(&twice).as_deref(), Some(&b"yt15"[..]));
    assert_eq!(mark(&file, b"yt15").unwrap(), twice);
}

#[test]
fn what_is_not_a_signed_apk_is_refused() {
    let file = apk(false, b"");
    // Not a ZIP, cut short, no block.
    assert_eq!(mark(b"", b"tt2"), Err(Error::NoEnd));
    assert_eq!(mark(&[0; 100], b"tt2"), Err(Error::NoEnd));
    assert_eq!(mark(&file[..file.len() - 1], b"tt2"), Err(Error::NoEnd));
    let mut no_magic = file.clone();
    let (dir, _) = directory(&file, 0).unwrap();
    no_magic[dir as usize - 1] ^= 1;
    assert_eq!(mark(&no_magic, b"tt2"), Err(Error::NoBlock));
    assert_eq!(link_of(&no_magic), None);
    // ZIP64.
    let mut zip64 = file.clone();
    let end = zip64.len() - 22;
    zip64[end + 16..end + 20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(mark(&zip64, b"tt2"), Err(Error::Zip64));
    // Only a v1 signature: no v2 or v3 entry.
    let mut unsigned = file.clone();
    let at = unsigned
        .windows(4)
        .position(|w| w == 0x7109_871au32.to_le_bytes())
        .unwrap();
    unsigned[at..at + 4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    assert_eq!(mark(&unsigned, b"tt2"), Err(Error::NotSigned));
    // A value too long, or an ID that is Android's.
    assert_eq!(mark(&file, &[b'a'; MAX_VALUE + 1]), Err(Error::TooBig));
    let block = block_start(&file[dir as usize - 24..dir as usize], dir).unwrap();
    for id in [PADDING, 0x7109_871a, 0xf053_68c0] {
        assert_eq!(
            marked(&file[block as usize..], block, id, b"x"),
            Err(Error::TooBig)
        );
    }
}

#[test]
fn junk_never_panics() {
    let file = apk(true, b"c");
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..300 {
        let mut junk = file.clone();
        for _ in 0..4 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let at = (seed % junk.len() as u64) as usize;
            junk[at] = (seed >> 32) as u8;
        }
        seed ^= seed << 13;
        let cut = (seed % 64) as usize;
        junk.truncate(junk.len() - cut);
        let _ = mark(&junk, b"tt2");
        for at in (0..junk.len()).step_by(211) {
            let _ = read(&junk[at..], LINK);
            let _ = directory(&junk[at..], at as u64);
        }
    }
    let _ = link_of(&[0; 30]);
}
