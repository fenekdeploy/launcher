package to.fenek.launcher.account

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.security.KeyStore
import java.security.MessageDigest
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
    if (intent.action != Intent.ACTION_VIEW) return
    val uri = intent.data ?: return
    val origin = handoffOrigin
    val pending = waitingHandoff ?: return
    if (uri.scheme == origin.scheme && uri.host == origin.host && uri.port == origin.port && uri.path == "/app/done") {
      waitingHandoff = null
      handoffOrigin = Uri.EMPTY
      pending.resolve(JSObject().put("done", uri.toString()))
    }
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
      AccountActivity.open(activity, invoke, args.url, args.origin, args.ground)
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
          activity.startActivity(intent)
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
    try {
      key()
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  @Command
  fun put(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PutArgs::class.java)
      checkKey(args.key)
      val plain = args.value.toByteArray(Charsets.UTF_8)
      require(plain.size <= MAX_VALUE) { "too long" }
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.ENCRYPT_MODE, key())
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

  @Command
  fun get(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(KeyArgs::class.java)
      checkKey(args.key)
      val kept = prefs.getString(name(args.key), null)
      if (kept == null) {
        invoke.resolve(JSObject())
        return
      }
      val plain =
        try {
          val sealed = Base64.decode(kept, Base64.NO_WRAP)
          require(sealed.size > IV_BYTES) { "too short" }
          val cipher = Cipher.getInstance(TRANSFORMATION)
          cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
          cipher.updateAAD(args.key.toByteArray(Charsets.UTF_8))
          cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        } catch (e: Exception) {
          // Sealed under a key the Keystore no longer has (the app's data came back
          // without it) or changed on the disk: it opens nothing, so it goes.
          prefs.edit().remove(name(args.key)).commit()
          null
        }
      invoke.resolve(if (plain == null) JSObject() else JSObject().put("value", String(plain, Charsets.UTF_8)))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  @Command
  fun delete(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(KeyArgs::class.java)
      checkKey(args.key)
      check(prefs.edit().remove(name(args.key)).commit()) { "not removed" }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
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

  private fun key(): SecretKey {
    val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let {
      return it
    }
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
