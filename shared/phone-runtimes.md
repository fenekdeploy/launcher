# The Javas a phone downloads

A phone has four Javas, like a computer: 25 inside the APK, and 8, 17 and 21, which the
launcher downloads the first time an installation needs one. They are our own builds
(`android/jre`, the Android Java workflow) on the update server, and the app checks each
download against this list, which it carries built in. Until a Java is listed here, a
phone runs everything it can on 25, as before.

## phone-runtimes.json

```json
{
  "runtimes": [
    {
      "major": 8,
      "arch": "aarch64",
      "release": "8u492-1",
      "javaVersion": "1.8.0_492",
      "url": "https://upd.lapi.sh/phone-java/8u492-1/jre-8-android-arm64.tar.gz",
      "sha256": "<64 hex>",
      "size": 45000000
    }
  ]
}
```

- `major`: 8, 17 or 21 (25 is the APK's), at most one entry per major and processor.
- `arch`: `aarch64` (x86_64 and arm come with stage 9).
- `release`: the Java's update and our build number, as the folder on the update server.
- `javaVersion`: what the Java says it is (`java.version`).
- `url`: `https://upd.lapi.sh/phone-java/<release>/jre-<major>-android-<processor>.tar.gz`;
  nothing else is taken.
- `sha256`, `size`: of that file, as the workflow printed them.

The archive holds one folder, `jre-<major>`, with the Java's `bin/` and `lib/`.
