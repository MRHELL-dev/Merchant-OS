package com.merchantos.desktop

import android.graphics.Color
import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.max

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Ensure status bar and navigation bar icons have readable dark contrast on light theme
    WindowCompat.getInsetsController(window, window.decorView).apply {
      isAppearanceLightStatusBars = true
      isAppearanceLightNavigationBars = true
    }

    // Apply system bars, display cutout, and IME insets to root content container
    // so WebView content, onboarding forms, headers, and error banners never overlap
    // Android status or navigation bars.
    val contentView = findViewById<View>(android.R.id.content)
    contentView?.setBackgroundColor(Color.parseColor("#F5F6F3"))
    contentView?.let { root ->
      ViewCompat.setOnApplyWindowInsetsListener(root) { view, windowInsets ->
        val barInsets = windowInsets.getInsets(
          WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
        )
        val imeInsets = windowInsets.getInsets(WindowInsetsCompat.Type.ime())
        val bottomInset = max(barInsets.bottom, imeInsets.bottom)
        view.setPadding(barInsets.left, barInsets.top, barInsets.right, bottomInset)
        windowInsets
      }
      ViewCompat.requestApplyInsets(root)
    }
  }
}
