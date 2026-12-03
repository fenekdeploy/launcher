package to.fenek.launcher.voice

import android.Manifest
import android.app.Activity
import android.content.Context
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.audiofx.AcousticEchoCanceler
import android.os.Build
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

private const val MICROPHONE = "microphone"

@InvokeArg
internal class EchoCancelerArgs {
  var sessionId: Int = 0
}

// The microphone and call audio routing for calls with friends on a phone
// (src-tauri/src/voice/phone.rs). Android lets an app record only once the player allows it:
// the core asks here right before a call or the microphone check opens the microphone, and
// switches the phone into voice-communication mode with speakerphone routing (unless a
// headset is connected) and hardware acoustic echo cancellation. No capability names this
// plugin, so only the core reaches it. Nothing here is logged.
@TauriPlugin(
  permissions = [Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = MICROPHONE)],
)
class VoicePlugin(private val activity: Activity) : Plugin(activity) {
  private var echoCanceler: AcousticEchoCanceler? = null
  private var active = false

  @Command
  fun microphone(invoke: Invoke) {
    if (allowed()) {
      invoke.resolve(JSObject().put("allowed", true))
      return
    }
    requestPermissionForAlias(MICROPHONE, invoke, "answered")
  }

  @Command
  @Synchronized
  fun startCallAudio(invoke: Invoke) {
    try {
      val audio = audioManager()
      if (audio != null) {
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        routeCallAudio(audio)
        active = true
      }
    } catch (_: Throwable) {
      // Fall back quietly if the device refuses communication routing.
    }
    invoke.resolve(JSObject())
  }

  @Command
  @Synchronized
  fun attachEchoCanceler(invoke: Invoke) {
    try {
      val sessionId = invoke.parseArgs(EchoCancelerArgs::class.java).sessionId
      echoCanceler?.release()
      echoCanceler = null
      if (sessionId > 0 && AcousticEchoCanceler.isAvailable()) {
        val created = AcousticEchoCanceler.create(sessionId)
        if (created != null) {
          created.enabled = true
          echoCanceler = created
        }
      }
    } catch (_: Throwable) {
      echoCanceler = null
    }
    invoke.resolve(JSObject())
  }

  @Command
  @Synchronized
  fun stopCallAudio(invoke: Invoke) {
    releaseCallAudio()
    invoke.resolve(JSObject())
  }

  @PermissionCallback
  private fun answered(invoke: Invoke) {
    invoke.resolve(JSObject().put("allowed", allowed()))
  }

  private fun allowed() = getPermissionState(MICROPHONE) == PermissionState.GRANTED

  private fun audioManager(): AudioManager? =
    activity.applicationContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager

  private fun routeCallAudio(audio: AudioManager) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      val devices = audio.availableCommunicationDevices
      val headset = devices.firstOrNull { isExternalAudioDevice(it.type) }
      val target = headset ?: devices.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
      if (target != null) {
        audio.setCommunicationDevice(target)
      }
    } else {
      @Suppress("DEPRECATION")
      val hasHeadset = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any {
        isExternalAudioDevice(it.type) || it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP
      }
      @Suppress("DEPRECATION")
      audio.isSpeakerphoneOn = !hasHeadset
    }
  }

  private fun isExternalAudioDevice(type: Int): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && type == AudioDeviceInfo.TYPE_BLE_HEADSET) {
      return true
    }
    return type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO ||
      type == AudioDeviceInfo.TYPE_WIRED_HEADSET ||
      type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES ||
      type == AudioDeviceInfo.TYPE_USB_HEADSET ||
      type == AudioDeviceInfo.TYPE_USB_DEVICE
  }

  private fun releaseCallAudio() {
    try {
      echoCanceler?.release()
    } catch (_: Throwable) {
      // Ignore OEM release failures.
    }
    echoCanceler = null
    if (!active) return
    active = false
    try {
      val audio = audioManager() ?: return
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        audio.clearCommunicationDevice()
      } else {
        @Suppress("DEPRECATION")
        audio.isSpeakerphoneOn = false
      }
      audio.mode = AudioManager.MODE_NORMAL
    } catch (_: Throwable) {
      // Ignore OEM audio manager failures on teardown.
    }
  }
}
