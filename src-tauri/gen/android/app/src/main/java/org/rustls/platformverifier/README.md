# rustls-platform-verifier's Kotlin part

`CertificateVerifier.kt` is the Android component of
[rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier), copied
unchanged from `android/rustls-platform-verifier/src/main/java/org/rustls/platformverifier/`
at commit `252e25161a91af476cbea620e29d277592d27ec7`, the commit crates.io names for
`rustls-platform-verifier-android` 0.2.0, the version Cargo.lock holds for
`rustls-platform-verifier` 0.7.1. Licence: MIT OR Apache-2.0 (upstream's
`LICENSE-MIT` and `LICENSE-APACHE`).

sha256 `251031aec27214398328c4755744cd3274c54e9d51e10952712bcd5ba64bc4ed`

It is built from source with the app instead of upstream's prebuilt AAR, which Gradle
would download from a GitHub branch. When `rustls-platform-verifier` moves to a new
version in Cargo.lock, copy the file again from the commit of the matching
`rustls-platform-verifier-android` and send it to security review. `BuildConfig.kt` stands
in for the library's own BuildConfig (TEST is false). Rust gives the verifier the JVM and
the application context in `src-tauri/src/android_tls.rs`.

Taken over unchanged, from the same commit: upstream's
`android/rustls-platform-verifier/src/main/res/xml/network_security_config.xml`, as
`res/xml/network_security_config.xml` (sha256
`a81434f9139f3780412c358d1cc782fe25339182d3dc141b35413f23d2b29f6a`). It keeps cleartext
off and allows it only to the certificate authorities' revocation list hosts that CCADB
names (upstream issue 221). Android checks a server certificate's revocation over the
network; a certificate that names no OCSP responder and comes without a stapled answer,
such as Let's Encrypt's and Google Trust Services' behind Cloudflare (Fabric's hosts and
ours), is checked against its CRL, which these hosts serve over plain HTTP, and without
them every such host was refused (found by the phone lab, 2026-11-10). The lists are
signed by their authority, so plain HTTP does not weaken the check. Copy it again with
`CertificateVerifier.kt`.
