# Code added to the window library's Kotlin classes

The window library (wry) writes its Kotlin classes into
`app/src/main/java/<package>/generated` at build time, and puts into each the text of the
environment variable `WRY_<CLASS>_CLASS_EXTENSION`. `<Class>.kt.txt` here is that text
for the class `<Class>`: the Rust build task (`buildSrc/.../BuildTask.kt`) sets the
variable from the file when it runs the Rust build.

- `RustWebViewClient.kt.txt`: answers `onRenderProcessGone`, so Android ending the web
  view's renderer remakes the screen instead of ending the whole app.
