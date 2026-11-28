# rustls-platform-verifier's Kotlin part (org/rustls/platformverifier/README.md): Rust
# finds these by name through JNI, so a release build keeps them as they are. From
# upstream's proguard-rules.pro at the same commit, without its -dontobfuscate.
-keep class org.rustls.platformverifier.CertificateVerifier {
    verifyCertificateChain(
        android.content.Context,
        java.lang.String,
        java.lang.String,
        java.lang.String[],
        byte[],
        long,
        byte[][]
    );
}
-keep class org.rustls.platformverifier.StatusCode { *; }
-keep class org.rustls.platformverifier.VerificationResult { *; }
