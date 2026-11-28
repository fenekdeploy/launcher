// Stands in for the BuildConfig of rustls-platform-verifier's own Android library, which
// CertificateVerifier.kt (kept as upstream wrote it) reads: the launcher never builds its
// test hooks (mock roots), so TEST is always false. See README.md here.
package org.rustls.platformverifier

internal object BuildConfig {
    const val TEST = false
}
