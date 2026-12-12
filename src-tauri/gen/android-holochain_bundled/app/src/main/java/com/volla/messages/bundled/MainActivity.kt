package com.volla.messages.bundled

import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  // Android's back gesture on a top-level screen (one without a back arrow,
  // reported by the UI through `VollaBack`) sends the app to the background,
  // as back on an app's start screen does. Everywhere else it goes on to
  // Tauri, which hands it to the page's handler.
  //
  // Left to Tauri, a top-level screen went back through the web view's
  // history instead: in Lite, where Tauri watches the main web view, back on
  // the conversation list returned to the last conversation and never left
  // the app.
  @Volatile private var topLevel = false
  private var backRegistered = false

  private val backOnTopLevel =
    object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        if (topLevel) {
          moveTaskToBack(true)
          return
        }
        // Pass it on to the callbacks registered before this one (Tauri's).
        isEnabled = false
        onBackPressedDispatcher.onBackPressed()
        isEnabled = true
      }
    }

  private inner class BackBridge {
    @JavascriptInterface
    fun setTopLevel(value: Boolean) {
      runOnUiThread {
        topLevel = value
        // Registered on the first report, once Tauri's callback exists: the
        // callback registered last runs first.
        if (!backRegistered) {
          onBackPressedDispatcher.addCallback(this@MainActivity, backOnTopLevel)
          backRegistered = true
        }
      }
    }
  }

  // The splashscreen's web view, once the main window's exists. On Android
  // wry shows one web view at a time: the main window's takes over the screen,
  // but nothing destroys the splashscreen's, so it stayed in memory all
  // session, and the plugins loaded with it (Tauri's back handling among them)
  // kept using it instead of the app.
  private var previousWebView: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webView.addJavascriptInterface(BackBridge(), "VollaBack")
    previousWebView?.takeIf { it !== webView }?.let { old ->
      // Posted, so it runs after wry has put the new web view on screen.
      webView.post { old.destroy() }
    }
    previousWebView = webView
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

    // From targetSdk 35 Android draws apps under the status bar, the
    // navigation bar and the keyboard (edge-to-edge), and 36 removes the
    // opt-out; the web view does not account for them. Pad the content by
    // those areas instead, on every Android version, so the page keeps the
    // layout it had before and nothing hides behind the system bars.
    WindowCompat.setDecorFitsSystemWindows(window, false)

    val night =
      (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    val content = findViewById<View>(android.R.id.content)
    // Shows behind the now transparent system bars; matches the app's page.
    content.setBackgroundColor(if (night) Color.BLACK else Color.WHITE)

    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val covered =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime(),
        )
      view.setPadding(covered.left, covered.top, covered.right, covered.bottom)
      WindowInsetsCompat.CONSUMED
    }

    // Dark icons on the light page, light icons on the dark one.
    WindowCompat.getInsetsController(window, window.decorView).apply {
      isAppearanceLightStatusBars = !night
      isAppearanceLightNavigationBars = !night
    }
  }
}
