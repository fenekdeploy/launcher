package to.fenek.launcher.update

import android.app.Activity
import to.fenek.launcher.MainActivity
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import org.json.JSONObject
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class InstallArgs {
  // The checked APK: updates/launcher-<version>.apk in the app's own storage.
  var path: String = ""
  // Opens Android's page for allowing installs when the launcher may not install yet.
  var ask: Boolean = false
}

// Launcher updates on a phone (stage 8, src-tauri/src/update/phone.rs). The core
// checked the APK against the update key's signature; this hands it to Android's package
// installer as an update of this app only, and Android asks the player and checks that the
// APK is signed with the same key as the launcher on the phone. No capability names this
// plugin, so only the core reaches it. Nothing here is logged, and an error says only its
// kind.
@TauriPlugin
class UpdatePlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun install(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(InstallArgs::class.java)
      val context = activity.applicationContext
      val apk = ownApk(context, args.path)
      // The first time the launcher may not install apps: the player is shown how to allow
      // it, then (ask) Android's page for that opens; the core goes on when they come back.
      if (!context.packageManager.canRequestPackageInstalls()) {
        if (args.ask) {
          val allow =
            Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
          val screen = MainActivity.screen(activity)
          activity.runOnUiThread {
            try {
              screen.startActivity(allow)
            } catch (_: Exception) {
              // A phone without that page (some work and child profiles): nothing opens,
              // and the update waits as before.
            }
          }
        }
        invoke.resolve(JSObject().put("installing", false))
        return
      }
      val installer = context.packageManager.packageInstaller
      // A refusal of an earlier try is not this one's.
      UpdateReceiver.refused.set(null)
      val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
      // An update of this app only: Android refuses the session for any other package.
      params.setAppPackageName(context.packageName)
      params.setSize(apk.length())
      val id = installer.createSession(params)
      try {
        installer.openSession(id).use { session ->
          session.openWrite("launcher.apk", 0, apk.length()).use { out ->
            apk.inputStream().use { it.copyTo(out) }
            session.fsync(out)
          }
          // Android fills in the answer: mutable, and only for this app's own receiver.
          val answer = Intent(context, UpdateReceiver::class.java).setPackage(context.packageName)
          val flags =
            PendingIntent.FLAG_UPDATE_CURRENT or
              (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
          session.commit(PendingIntent.getBroadcast(context, id, answer, flags).intentSender)
        }
      } catch (e: Exception) {
        installer.abandonSession(id)
        throw e
      }
      invoke.resolve(JSObject().put("installing", true))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Mobile data or a hotspot: the core then downloads an update only on a press.
  @Command
  fun metered(invoke: Invoke) {
    val connectivity = activity.getSystemService(ConnectivityManager::class.java)
    invoke.resolve(JSObject().put("metered", connectivity?.isActiveNetworkMetered ?: false))
  }

  // Whether an app store put the launcher on this phone: then the store brings its
  // updates and the launcher downloads none. Android's own package installer (a browser's
  // or a file manager's APK) is a system app, and the launcher's own updates name the
  // launcher, so both keep updating here; any other app that installed it is a store
  // (IzzyOnDroid through an F-Droid client, RuStore, Uptodown, Obtainium, …). A store the
  // phone came with is a system app too, so those are known by name.
  @Command
  fun source(invoke: Invoke) {
    invoke.resolve(JSObject().put("store", fromStore(activity.applicationContext)))
  }

  // How Android's installer ended the last update it refused (UpdateReceiver), once: a
  // fixed word, or null while there is none.
  @Command
  fun refused(invoke: Invoke) {
    val word = UpdateReceiver.refused.getAndSet(null)
    invoke.resolve(JSObject().put("reason", word ?: JSONObject.NULL))
  }

  companion object {
    fun fromStore(context: Context): Boolean =
      try {
        val pm = context.packageManager
        val own = context.packageName
        val installer =
          if (Build.VERSION.SDK_INT >= 30) {
            pm.getInstallSourceInfo(own).installingPackageName
          } else {
            @Suppress("DEPRECATION") pm.getInstallerPackageName(own)
          }
        if (installer == null || installer == own) {
          false
        } else if (installer in SYSTEM_STORES) {
          true
        } else {
          val flags = pm.getApplicationInfo(installer, 0).flags
          (flags and (ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP)) == 0
        }
      } catch (e: Exception) {
        // An installer Android no longer knows (removed since): updates stay the launcher's.
        false
      }


    // Stores that phones come with, installed as system apps.
    private val SYSTEM_STORES =
      setOf(
        "com.android.vending", // Google Play
        "com.sec.android.app.samsungapps", // Galaxy Store
        "com.huawei.appmarket", // AppGallery
        "ru.vk.store", // RuStore
        "com.xiaomi.mipicks", // Xiaomi GetApps
        "com.xiaomi.market",
        "com.heytap.market", // OPPO and realme
        "com.oppo.market",
        "com.bbk.appstore", // vivo
        "com.hihonor.appmarket", // HONOR
        "com.amazon.venezia", // Amazon Appstore
      )

    private val NAME = Regex("^launcher-[0-9][0-9A-Za-z.+-]{0,39}\\.apk$")
    private const val MOST_BYTES = 512L * 1024 * 1024

    // The APK the core kept: a file of the app's own `updates` folder, by its name only.
    fun ownApk(context: Context, path: String): File {
      check(path.startsWith("/") && !path.contains('\u0000')) { "not an absolute path" }
      val base = File(context.applicationInfo.dataDir).canonicalFile
      val apk = File(path).canonicalFile
      check(apk.path.startsWith(base.path + File.separator)) { "a path outside the app" }
      check(NAME.matches(apk.name) && !apk.name.contains("..")) { "not a launcher APK" }
      check(apk.parentFile?.name == "updates") { "not the updates folder" }
      check(apk.isFile && apk.length() in 1..MOST_BYTES) { "not an APK file" }
      return apk
    }
  }
}
