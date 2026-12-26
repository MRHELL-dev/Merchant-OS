package com.merchantos.desktop

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.FileOutputStream
import java.io.IOException
import java.security.MessageDigest
import kotlin.math.max

class MainActivity : TauriActivity() {
  private var webViewRef: WebView? = null
  private lateinit var exportLauncher: ActivityResultLauncher<Intent>
  private lateinit var importLauncher: ActivityResultLauncher<Intent>

  @Volatile private var pendingExportRequestId: String? = null
  @Volatile private var pendingExportFileName: String? = null
  @Volatile private var pendingExportBytes: ByteArray? = null
  @Volatile private var pendingImportRequestId: String? = null

  private val maxBackupBytes = 100L * 1024L * 1024L // 100 MB safety cap

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()

    // Register Android Storage Access Framework (SAF) launchers before STARTED state.
    // Zero broad storage permissions required; fully scoped-storage compatible and offline.
    exportLauncher = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
      val reqId = pendingExportRequestId
      val expectedBytes = pendingExportBytes
      val expectedName = pendingExportFileName
      pendingExportRequestId = null
      pendingExportBytes = null
      pendingExportFileName = null
      if (reqId == null) return@registerForActivityResult

      val uri: Uri? = result.data?.data
      if (result.resultCode != Activity.RESULT_OK || uri == null) {
        emitSafResult(reqId, JSONObject().put("status", "CANCELLED"))
        return@registerForActivityResult
      }
      if (expectedBytes == null) {
        emitSafResult(reqId, JSONObject().put("status", "FAILED").put("error", "Export payload was unavailable."))
        return@registerForActivityResult
      }

      Thread {
        try {
          val expectedSha = sha256Hex(expectedBytes)
          val pfd = contentResolver.openFileDescriptor(uri, "wt")
            ?: throw IOException("Unable to open selected destination for writing.")
          pfd.use { descriptor ->
            FileOutputStream(descriptor.fileDescriptor).use { out ->
              out.write(expectedBytes)
              out.flush()
              try {
                descriptor.fileDescriptor.sync()
              } catch (_: Exception) {
                // Some SAF document providers do not support direct fsync on pipes/virtual docs.
              }
            }
          }

          // Read back and verify written bytes via SHA-256 before reporting SAVED!
          val verifyBytes = readUriBytesBounded(uri)
          val actualSha = sha256Hex(verifyBytes)
          val verified = verifyBytes.size == expectedBytes.size && actualSha == expectedSha
          if (!verified) {
            emitSafResult(
              reqId,
              JSONObject()
                .put("status", "FAILED")
                .put("error", "Saved backup failed read-back integrity verification (expected $expectedSha, got $actualSha).")
            )
            return@Thread
          }

          val displayName = queryDisplayName(uri) ?: expectedName ?: "backup.mosbackup"
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "SAVED")
              .put("fileName", displayName)
              .put("bytesWritten", verifyBytes.size)
              .put("archiveSha256", actualSha)
              .put("verified", true)
              .put("uri", uri.toString())
          )
        } catch (se: SecurityException) {
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "PERMISSION_DENIED")
              .put("error", "Permission denied while writing to the selected location.")
          )
        } catch (ioe: IOException) {
          val msg = (ioe.message ?: "").lowercase()
          val status = if (msg.contains("enospc") || msg.contains("no space") || msg.contains("disk full")) {
            "INSUFFICIENT_STORAGE"
          } else {
            "FAILED"
          }
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", status)
              .put("error", ioe.message ?: "Failed to save backup archive.")
          )
        } catch (ex: Exception) {
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "FAILED")
              .put("error", ex.message ?: "Unexpected error while saving backup archive.")
          )
        }
      }.start()
    }

    importLauncher = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
      val reqId = pendingImportRequestId
      pendingImportRequestId = null
      if (reqId == null) return@registerForActivityResult

      val uri: Uri? = result.data?.data
      if (result.resultCode != Activity.RESULT_OK || uri == null) {
        emitSafResult(reqId, JSONObject().put("status", "CANCELLED"))
        return@registerForActivityResult
      }

      Thread {
        try {
          val bytes = readUriBytesBounded(uri)
          if (bytes.isEmpty()) {
            emitSafResult(
              reqId,
              JSONObject()
                .put("status", "FAILED")
                .put("error", "Selected backup file is empty.")
            )
            return@Thread
          }
          val displayName = queryDisplayName(uri) ?: "imported.mosbackup"
          val archiveSha = sha256Hex(bytes)
          val contentJson = String(bytes, Charsets.UTF_8)
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "SELECTED")
              .put("fileName", displayName)
              .put("sizeBytes", bytes.size)
              .put("archiveSha256", archiveSha)
              .put("contentJson", contentJson)
          )
        } catch (se: SecurityException) {
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "PERMISSION_DENIED")
              .put("error", "Permission denied while reading the selected backup file.")
          )
        } catch (ioe: IOException) {
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "FAILED")
              .put("error", ioe.message ?: "Failed to read selected backup file.")
          )
        } catch (ex: Exception) {
          emitSafResult(
            reqId,
            JSONObject()
              .put("status", "FAILED")
              .put("error", ex.message ?: "Unexpected error while reading backup file.")
          )
        }
      }.start()
    }

    super.onCreate(savedInstanceState)

    // Ensure status bar and navigation bar icons have readable dark contrast on light theme
    WindowCompat.getInsetsController(window, window.decorView).apply {
      isAppearanceLightStatusBars = true
      isAppearanceLightNavigationBars = true
    }

    // Apply system bars, display cutout, and IME insets to root content container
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

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webViewRef = webView
    webView.addJavascriptInterface(MerchantOsSafBridge(), "MerchantOsSaf")
  }

  private inner class MerchantOsSafBridge {
    @JavascriptInterface
    fun isAvailable(): Boolean = true

    @JavascriptInterface
    fun exportBackup(requestId: String, fileName: String, contentJson: String) {
      val safeName = fileName.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "backup.mosbackup" }
      val bytes = contentJson.toByteArray(Charsets.UTF_8)
      if (bytes.size.toLong() > maxBackupBytes) {
        emitSafResult(
          requestId,
          JSONObject().put("status", "FAILED").put("error", "Backup exceeds 100 MB safety limit.")
        )
        return
      }
      pendingExportRequestId = requestId
      pendingExportFileName = safeName
      pendingExportBytes = bytes
      runOnUiThread {
        try {
          val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/octet-stream"
            putExtra(Intent.EXTRA_TITLE, safeName)
          }
          exportLauncher.launch(intent)
        } catch (ex: Exception) {
          pendingExportRequestId = null
          pendingExportFileName = null
          pendingExportBytes = null
          emitSafResult(
            requestId,
            JSONObject()
              .put("status", "UNSUPPORTED")
              .put("error", ex.message ?: "Android document picker is unavailable on this device.")
          )
        }
      }
    }

    @JavascriptInterface
    fun importBackup(requestId: String) {
      pendingImportRequestId = requestId
      runOnUiThread {
        try {
          val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
          }
          importLauncher.launch(intent)
        } catch (ex: Exception) {
          pendingImportRequestId = null
          emitSafResult(
            requestId,
            JSONObject()
              .put("status", "UNSUPPORTED")
              .put("error", ex.message ?: "Android document picker is unavailable on this device.")
          )
        }
      }
    }
  }

  private fun readUriBytesBounded(uri: Uri): ByteArray {
    val input = contentResolver.openInputStream(uri)
      ?: throw IOException("Unable to open selected document for reading.")
    input.use { stream ->
      val out = ByteArrayOutputStream()
      val buf = ByteArray(16 * 1024)
      var total = 0L
      while (true) {
        val read = stream.read(buf)
        if (read <= 0) break
        total += read
        if (total > maxBackupBytes) {
          throw IOException("Selected backup file exceeds the 100 MB safety limit.")
        }
        out.write(buf, 0, read)
      }
      return out.toByteArray()
    }
  }

  private fun queryDisplayName(uri: Uri): String? {
    return try {
      contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) {
          val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
          if (idx >= 0) cursor.getString(idx) else null
        } else null
      }
    } catch (_: Exception) {
      null
    }
  }

  private fun sha256Hex(bytes: ByteArray): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
    val sb = StringBuilder(digest.size * 2)
    for (b in digest) {
      sb.append(String.format("%02x", b))
    }
    return sb.toString()
  }

  private fun emitSafResult(requestId: String, payload: JSONObject) {
    val quotedReq = JSONObject.quote(requestId)
    val jsonStr = payload.toString()
    val js = "window.__MOS_SAF_CALLBACK__ && window.__MOS_SAF_CALLBACK__($quotedReq, $jsonStr);"
    runOnUiThread {
      webViewRef?.evaluateJavascript(js, null)
    }
  }
}
