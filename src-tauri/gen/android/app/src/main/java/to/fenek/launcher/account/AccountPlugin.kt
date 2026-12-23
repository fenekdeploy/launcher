package to.fenek.launcher.account

import android.app.Activity
import to.fenek.launcher.MainActivity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import java.security.MessageDigest
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class KeyArgs {
  lateinit var key: String
}

@InvokeArg
class PagesArgs {
  lateinit var url: String
  lateinit var origin: String
  var ground: Int = 0
}

@InvokeArg
class BrowserArgs {
  lateinit var url: String
  lateinit var origin: String
}

@InvokeArg
class PutArgs {
  lateinit var key: String
  lateinit var value: String
}

// The launcher account on a phone (stage 6, src-tauri/src/auth/phone.rs).
//
// `pages` opens the account's pages on our server in a screen of the app's own
// (AccountActivity), as a computer opens them in a window of its own, and answers once the
// pages finish or the player leaves them. `handoffBrowser` opens the system browser for
// third-party sign-in or passkeys and answers when the verified App Link returns `/app/done`.
//
// The rest is the phone's credential store (src-tauri/src/auth/vault.rs): what a computer
// keeps in its system vault, a phone keeps here. Each secret is sealed with AES-256-GCM
// under a key that lives in the Android Keystore and never leaves it, bound to its own
// name, and kept in the app's private preferences, which no backup takes
// (data_extraction_rules.xml). No capability names this plugin: only the core reaches it.
// Nothing here is logged, and an error says only its kind.
@TauriPlugin
class AccountPlugin(private val activity: Activity) : Plugin(activity) {
  private val prefs by lazy { activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE) }
  private var waitingHandoff: Invoke? = null
  private var handoffOrigin: Uri = Uri.EMPTY

  override fun onNewIntent(intent: Intent) {
    handoff(intent)
  }

  // The browser's App Link for the waiting sign-in: true when it was that and answered.
  private fun handoff(intent: Intent?): Boolean {
    if (intent?.action != Intent.ACTION_VIEW) return false
    val uri = intent.data ?: return false
    val origin = handoffOrigin
    val pending = waitingHandoff ?: return false
    if (uri.scheme == origin.scheme && uri.host == origin.host && uri.port == origin.port && uri.path == "/app/done") {
      waitingHandoff = null
      handoffOrigin = Uri.EMPTY
      pending.resolve(JSObject().put("done", uri.toString()))
      return true
    }
    return false
  }

  // The launcher is in front again while a browser sign-in waits: the browser's App Link
  // comes as a new intent just before this, so one that has not come by a moment later
  // will not (the player came back with Back, or the browser kept the address). The
  // sign-in answers that it was left instead of waiting for ever.
  override fun onResume(activity: AppCompatActivity) {
    // A screen Android made again while the browser was open gets the App Link as the
    // intent it starts with, not as a new one: read it there, once.
    val screen = MainActivity.screen(activity)
    if (handoff(screen.intent)) {
      screen.intent = Intent(screen.intent).setData(null)
      return
    }
    val pending = waitingHandoff ?: return
    android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
      if (waitingHandoff === pending) {
        waitingHandoff = null
        handoffOrigin = Uri.EMPTY
        pending.resolve(JSObject())
      }
    }, HANDOFF_GRACE_MS)
  }

  // One sign-in at a time: a new one ends the screen of the old one, which then answers
  // that it was left.
  @Command
  fun pages(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PagesArgs::class.java)
      val origin = Uri.parse(args.origin)
      require(origin.scheme == "https" && !origin.host.isNullOrEmpty() && args.url.startsWith(args.origin + "/")) {
        "not our pages"
      }
      activity.runOnUiThread {
        waitingHandoff?.resolve(JSObject())
        waitingHandoff = null
        handoffOrigin = Uri.EMPTY
      }
      AccountActivity.open(MainActivity.screen(activity), invoke, args.url, args.origin, args.ground)
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  @Command
  fun handoffBrowser(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(BrowserArgs::class.java)
      val origin = Uri.parse(args.origin)
      require(origin.scheme == "https" && !origin.host.isNullOrEmpty() && args.url.startsWith(args.origin + "/")) {
        "not our pages"
      }
      activity.runOnUiThread {
        waitingHandoff?.resolve(JSObject())
        waitingHandoff = invoke
        handoffOrigin = origin
        try {
          val intent = Intent(Intent.ACTION_VIEW, Uri.parse(args.url))
          MainActivity.screen(activity).startActivity(intent)
        } catch (e: Exception) {
          waitingHandoff = null
          handoffOrigin = Uri.EMPTY
          invoke.reject(e.javaClass.simpleName)
        }
      }
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  @Command
  fun probe(invoke: Invoke) {
    vault.execute {
      try {
        key()
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.javaClass.simpleName)
      }
    }
  }

  @Command
  fun put(invoke: Invoke) {
    vault.execute {
      try {
        val args = invoke.parseArgs(PutArgs::class.java)
        checkKey(args.key)
        val plain = args.value.toByteArray(Charsets.UTF_8)
        require(plain.size <= MAX_VALUE) { "too long" }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, checkNotNull(key()))
        cipher.updateAAD(args.key.toByteArray(Charsets.UTF_8))
        val sealed = cipher.iv + cipher.doFinal(plain)
        // commit, not apply: the core goes on only once the secret is on the disk.
        check(prefs.edit().putString(name(args.key), Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()) {
          "not written"
        }
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.javaClass.simpleName)
      }
    }
  }

  @Command
  fun get(invoke: Invoke) {
    vault.execute {
      try {
        val args = invoke.parseArgs(KeyArgs::class.java)
        checkKey(args.key)
        val kept = prefs.getString(name(args.key), null)
        if (kept == null) {
          invoke.resolve(JSObject())
          return@execute
        }
        // Only an entry that can never open goes: sealed under a key the Keystore no longer
        // has (the app's data came back without it), or changed on the disk. Any other
        // failure is the Keystore's for a moment (after a restart, on a locked phone) and
        // is refused, so the sign-in is still there the next time.
        val sealed =
          try {
            Base64.decode(kept, Base64.NO_WRAP).also { require(it.size > IV_BYTES) { "too short" } }
          } catch (e: IllegalArgumentException) {
            null
          }
        val key = if (sealed == null) null else key(create = false)
        val plain =
          if (sealed == null || key == null) {
            null
          } else {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            try {
              cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
              cipher.updateAAD(args.key.toByteArray(Charsets.UTF_8))
              cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
            } catch (e: KeyPermanentlyInvalidatedException) {
              null
            } catch (e: AEADBadTagException) {
              null
            }
          }
        if (plain == null) {
          prefs.edit().remove(name(args.key)).commit()
          invoke.resolve(JSObject())
          return@execute
        }
        invoke.resolve(JSObject().put("value", String(plain, Charsets.UTF_8)))
      } catch (e: Exception) {
        invoke.reject(e.javaClass.simpleName)
      }
    }
  }

  @Command
  fun delete(invoke: Invoke) {
    vault.execute {
      try {
        val args = invoke.parseArgs(KeyArgs::class.java)
        checkKey(args.key)
        check(prefs.edit().remove(name(args.key)).commit()) { "not removed" }
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.javaClass.simpleName)
      }
    }
  }

  private fun checkKey(key: String) {
    require(key.isNotEmpty() && key.length <= MAX_KEY) { "bad key" }
  }

  // The entry's name in the preferences: the secret's name hashed, so the file does not
  // even say which accounts it holds.
  private fun name(key: String): String =
    MessageDigest.getInstance("SHA-256").digest(key.toByteArray(Charsets.UTF_8)).joinToString("") {
      "%02x".format(it)
    }

  // The launcher's key; a new one only where one is to seal with (`create`): reading
  // never makes a key, which would take the place of one the Keystore merely failed to
  // give for a moment.
  private fun key(create: Boolean = true): SecretKey? {
    val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let {
      return it
    }
    // Something under the name that the Keystore would not give: refused, never replaced.
    if (store.containsAlias(ALIAS)) throw UnrecoverableKeyException("not given")
    if (!create) return null
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
    generator.init(
      KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .setRandomizedEncryptionRequired(true)
        .build(),
    )
    return generator.generateKey()
  }

  private companion object {
    // The Keystore answers for seconds at times, and commands come on the main thread: its
    // work goes on a thread of its own, one command after another, also when the screen
    // was made anew.
    val vault: ExecutorService =
        Executors.newSingleThreadExecutor { task -> Thread(task, "vault").apply { isDaemon = true } }

    const val HANDOFF_GRACE_MS = 1500L
    const val KEYSTORE = "AndroidKeyStore"
    const val ALIAS = "launcher-secrets"
    const val PREFS = "secrets"
    const val TRANSFORMATION = "AES/GCM/NoPadding"
    const val IV_BYTES = 12
    const val TAG_BITS = 128
    const val MAX_KEY = 256
    const val MAX_VALUE = 64 * 1024
  }
}
