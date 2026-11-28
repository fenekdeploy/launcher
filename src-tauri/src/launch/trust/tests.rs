use super::*;

fn mozilla() -> impl Iterator<Item = &'static [u8]> {
    webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|c| c.as_ref())
}

/// The entries of a JKS file as (alias, DER), after checking its frame and digest.
fn read_jks(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let (body, digest) = bytes.split_at(bytes.len() - 20);
    let mut sha = sha1::Sha1::new();
    for unit in PASSWORD.encode_utf16() {
        sha.update(unit.to_be_bytes());
    }
    sha.update(b"Mighty Aphrodite");
    sha.update(body);
    assert_eq!(sha.finalize().as_slice(), digest, "Java's integrity check");
    let mut at = 0;
    let u32_at = |at: &mut usize| {
        let v = u32::from_be_bytes(body[*at..*at + 4].try_into().unwrap());
        *at += 4;
        v
    };
    assert_eq!(u32_at(&mut at), 0xFEED_FEED);
    assert_eq!(u32_at(&mut at), 2);
    let count = u32_at(&mut at);
    let mut entries = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(&mut at), 2, "a trusted certificate entry");
        let utf = |at: &mut usize| {
            let n = u16::from_be_bytes([body[*at], body[*at + 1]]) as usize;
            let s = String::from_utf8(body[*at + 2..*at + 2 + n].to_vec()).unwrap();
            *at += 2 + n;
            s
        };
        let alias = utf(&mut at);
        at += 8;
        assert_eq!(utf(&mut at), "X.509");
        let n = u32_at(&mut at) as usize;
        entries.push((alias, body[at..at + n].to_vec()));
        at += n;
    }
    assert_eq!(at, body.len(), "nothing after the entries");
    entries
}

#[test]
fn the_file_holds_mozillas_roots_each_once_as_java_reads_them() {
    let (bytes, added) = keystore(mozilla(), mozilla());
    assert_eq!(
        added, 0,
        "the system's copies of Mozilla's roots are not added again"
    );
    let entries = read_jks(&bytes);
    assert_eq!(
        entries.len(),
        webpki_root_certs::TLS_SERVER_ROOT_CERTS.len()
    );
    assert!(entries.len() > 100);
    assert!(entries.iter().all(|(alias, _)| {
        alias.starts_with("mozilla-")
            && alias.len() == "mozilla-".len() + 64
            && alias
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    }));
}

#[test]
fn a_system_root_is_added_beside_mozillas() {
    let all: Vec<&[u8]> = mozilla().collect();
    // As if the antivirus's root were one Mozilla does not have.
    let (bytes, added) = keystore(all[1..].iter().copied(), all[..3].iter().copied());
    assert_eq!(added, 1);
    let entries = read_jks(&bytes);
    assert_eq!(entries.len(), all.len());
    let system: Vec<_> = entries
        .iter()
        .filter(|(a, _)| a.starts_with("system-"))
        .collect();
    assert_eq!(system.len(), 1);
    assert_eq!(system[0].1, all[0]);
}

#[test]
fn the_same_certificates_make_the_same_bytes_in_any_order() {
    let all: Vec<&[u8]> = mozilla().collect();
    let (one, _) = keystore(std::iter::empty(), all.iter().copied());
    let (two, _) = keystore(std::iter::empty(), all.iter().rev().copied());
    assert_eq!(one, two);
}

#[test]
fn junk_and_oversized_certificates_are_left_out() {
    let real = mozilla().next().unwrap();
    let mut big = real.to_vec();
    big.resize(MAX_CERT_BYTES + 1, 0);
    let mut cut = real.to_vec();
    cut.truncate(real.len() / 2);
    let mut flipped = real.to_vec();
    flipped[0] = 0x31;
    let mut trailing = real.to_vec();
    trailing.push(0);
    let junk: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0; 10],
        vec![0x30, 0x82, 0xff, 0xff],
        b"-----BEGIN CERTIFICATE-----".to_vec(),
        "\u{202e}<script>'; DROP TABLE".as_bytes().to_vec(),
        vec![0xff; MAX_CERT_BYTES],
        big,
        cut,
        flipped,
        trailing,
    ];
    for one in &junk {
        assert!(!acceptable(one), "{} bytes", one.len());
    }
    let (bytes, added) = keystore(std::iter::empty(), junk.iter().map(Vec::as_slice));
    assert_eq!(added, 0);
    assert!(read_jks(&bytes).is_empty());
    assert!(acceptable(real));
}

#[test]
fn no_more_than_the_cap_is_read_of_the_system() {
    let real = mozilla().next().unwrap();
    let mut read = 0usize;
    let endless = std::iter::repeat(real).inspect(|_| read += 1);
    let (_, added) = keystore(std::iter::empty(), endless);
    assert_eq!(added, 1);
    assert_eq!(read, MAX_SYSTEM_CERTS);
}

#[test]
fn java_is_pointed_at_the_file_as_jks() {
    let file = Path::new("/data/launcher/java-trust.jks");
    let [store, kind] = jvm_args(file).unwrap();
    assert_eq!(
        store,
        "-Djavax.net.ssl.trustStore=/data/launcher/java-trust.jks"
    );
    assert_eq!(kind, "-Djavax.net.ssl.trustStoreType=JKS");
    // A phone's allowlist refuses them both.
    assert!(!crate::launch::phone::jvm_option_allowed(&store));
}

#[test]
fn the_games_pkix_failure_is_seen_in_its_log() {
    assert!(is_pkix(
        "[Thread-1/WARN]: Couldn't look up profile properties: javax.net.ssl.SSLHandshakeException: \
         sun.security.validator.ValidatorException: PKIX path building failed: \
         sun.security.provider.certpath.SunCertPathBuilderException"
    ));
    assert!(!is_pkix("[Render thread/INFO]: Setting user: Player"));
    let far = format!("{}{PKIX}", "x".repeat(5000));
    assert!(!is_pkix(&far), "only the start of a long line is read");
    let wide = format!("{}{PKIX}", "ж".repeat(100));
    assert!(is_pkix(&wide));
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn the_file_is_written_once_and_again_only_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let Prepared::Ready { file, .. } = prepare(&root) else {
        panic!("the file was not written");
    };
    assert_eq!(file, dir.path().join(FILE));
    let entries = read_jks(&std::fs::read(&file).unwrap());
    assert!(entries.len() >= webpki_root_certs::TLS_SERVER_ROOT_CERTS.len());
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(matches!(prepare(&root), Prepared::Ready { .. }));
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        written,
        "the same content is not written again"
    );
    std::fs::write(&file, b"junk").unwrap();
    assert!(matches!(prepare(&root), Prepared::Ready { .. }));
    assert_eq!(
        read_jks(&std::fs::read(&file).unwrap()).len(),
        entries.len()
    );
}
