package to.fenek.launcher.voice

import android.Manifest
import android.app.Activity
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

private const val MICROPHONE = "microphone"

// The microphone for calls with friends on a phone (src-tauri/src/voice/
// phone.rs). Android lets an app record only once the player allows it: the core asks
// here right before a call or the microphone check opens the microphone, and Android asks
// the player (or answers at once when the player allowed or refused it for good). No
// capability names this plugin, so only the core reaches it. Nothing here is logged.
@TauriPlugin(
  permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)],
)
class VoicePlugin(activity: Activity) : Plugin(activity) {
  @Command
  fun microphone(invoke: Invoke) {
    if (allowed()) {
      invoke.resolve(JSObject().put("allowed", true))
      return
    }
    requestPermissionForAlias(MICROPHONE, invoke, "answered")
  }

  @PermissionCallback
  private fun answered(invoke: Invoke) {
    invoke.resolve(JSObject().put("allowed", allowed()))
  }

  private fun allowed() = getPermissionState(MICROPHONE) == PermissionState.GRANTED
}
