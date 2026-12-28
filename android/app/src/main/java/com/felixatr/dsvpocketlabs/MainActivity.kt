package com.felixatr.dsvpocketlabs

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.webkit.URLUtil
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity() {

    companion object {
        private const val SERVER_PORT = 8765
        private const val DSL_VENDOR_ID = 0x2A0E
        private const val DSLOGIC_U3PRO16_PID = 0x002A
        private const val DSCOPE_U3P100_PID = 0x002B
        private const val ACTION_USB_PERMISSION = "com.felixatr.dsvpocketlabs.USB_PERMISSION"
    }

    private lateinit var webView: WebView
    private lateinit var usbManager: UsbManager
    private lateinit var firmwareDir: File
    private val ioExecutor = Executors.newSingleThreadExecutor()

    // Keep open UsbDeviceConnections alive while attached so their FDs remain valid
    private val openConnections = mutableMapOf<String, UsbDeviceConnection>()
    private var firmwarePromptShown = false

    private val usbReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val device: UsbDevice? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra(UsbManager.EXTRA_DEVICE)
            }

            when (intent.action) {
                ACTION_USB_PERMISSION -> {
                    val granted = intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)
                    if (granted && device != null) {
                        attachDevice(device)
                    } else if (device != null) {
                        Toast.makeText(
                            this@MainActivity,
                            "USB permission denied for ${device.deviceName}",
                            Toast.LENGTH_SHORT
                        ).show()
                    }
                }
                UsbManager.ACTION_USB_DEVICE_ATTACHED -> {
                    if (device != null && isSupportedDevice(device)) {
                        requestOrAttachDevice(device)
                    }
                }
                UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                    if (device != null && isSupportedDevice(device)) {
                        detachDevice(device)
                    }
                }
            }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        WindowCompat.setDecorFitsSystemWindows(window, true)
        usbManager = getSystemService(Context.USB_SERVICE) as UsbManager
        firmwareDir = File(filesDir, "firmware").apply { mkdirs() }
        val webDir = File(filesDir, "web")

        webView = WebView(this).apply {
            setBackgroundColor(0xFF0B0F17.toInt())
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.allowFileAccess = false
            settings.builtInZoomControls = false
            settings.displayZoomControls = false
            webViewClient = WebViewClient()
            webChromeClient = object : WebChromeClient() {
                override fun onShowCustomView(
                    view: android.view.View?,
                    callback: CustomViewCallback?
                ) {
                    setImmersiveFullscreen(true)
                    super.onShowCustomView(view, callback)
                }

                override fun onHideCustomView() {
                    setImmersiveFullscreen(false)
                    super.onHideCustomView()
                }
            }
            setDownloadListener { url, _, contentDisposition, mimeType, _ ->
                downloadCaptureToStorage(url, contentDisposition, mimeType)
            }
        }
        setContentView(webView)

        val filter = IntentFilter().apply {
            addAction(ACTION_USB_PERMISSION)
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
        }
        ContextCompat.registerReceiver(this, usbReceiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)

        ioExecutor.execute {
            extractWebAssetsIfNeeded(webDir)
            NativeBridge.startServer(webDir.absolutePath, firmwareDir.absolutePath, SERVER_PORT)
            runOnUiThread {
                webView.loadUrl("http://127.0.0.1:$SERVER_PORT")
                scanConnectedUsbDevices()
                maybePromptFirmwareDownload()
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.action == UsbManager.ACTION_USB_DEVICE_ATTACHED) {
            val device: UsbDevice? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
            } else {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra(UsbManager.EXTRA_DEVICE)
            }
            if (device != null && isSupportedDevice(device)) {
                requestOrAttachDevice(device)
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        try {
            unregisterReceiver(usbReceiver)
        } catch (_: Exception) {
        }
        for ((id, conn) in openConnections) {
            NativeBridge.detachUsbDevice(id)
            conn.close()
        }
        openConnections.clear()
        ioExecutor.shutdown()
    }

    private fun isSupportedDevice(device: UsbDevice): Boolean =
        device.vendorId == DSL_VENDOR_ID &&
            (device.productId == DSLOGIC_U3PRO16_PID || device.productId == DSCOPE_U3P100_PID)

    private fun deviceSessionId(device: UsbDevice): String {
        val slug = if (device.productId == DSLOGIC_U3PRO16_PID) "u3pro16" else "u3p100"
        return "otg-$slug-${device.deviceId}"
    }

    private fun scanConnectedUsbDevices() {
        for (device in usbManager.deviceList.values) {
            if (isSupportedDevice(device)) {
                requestOrAttachDevice(device)
            }
        }
    }

    private fun requestOrAttachDevice(device: UsbDevice) {
        if (usbManager.hasPermission(device)) {
            attachDevice(device)
        } else {
            val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
            } else {
                PendingIntent.FLAG_UPDATE_CURRENT
            }
            val permIntent = PendingIntent.getBroadcast(
                this,
                device.deviceId,
                Intent(ACTION_USB_PERMISSION).setPackage(packageName),
                flags
            )
            usbManager.requestPermission(device, permIntent)
        }
    }

    private fun attachDevice(device: UsbDevice) {
        val id = deviceSessionId(device)
        if (openConnections.containsKey(id)) return

        val conn = usbManager.openDevice(device) ?: run {
            Toast.makeText(this, "Failed opening USB device ${device.deviceName}", Toast.LENGTH_SHORT).show()
            return
        }

        // Heuristic: SuperSpeed bulk endpoints report maxPacketSize == 1024; HighSpeed == 512
        var isSuperSpeed = false
        for (i in 0 until device.interfaceCount) {
            val intf = device.getInterface(i)
            for (e in 0 until intf.endpointCount) {
                if (intf.getEndpoint(e).maxPacketSize >= 1024) {
                    isSuperSpeed = true
                }
            }
        }

        openConnections[id] = conn
        ioExecutor.execute {
            val ok = NativeBridge.attachUsbDevice(id, device.productId, conn.fileDescriptor, isSuperSpeed)
            runOnUiThread {
                if (ok) {
                    Toast.makeText(
                        this,
                        "Connected ${device.productName ?: id} (${if (isSuperSpeed) "USB 3.0" else "USB 2.0"})",
                        Toast.LENGTH_SHORT
                    ).show()
                    webView.reload()
                    maybePromptFirmwareDownload()
                } else {
                    openConnections.remove(id)?.close()
                }
            }
        }
    }

    private fun detachDevice(device: UsbDevice) {
        val id = deviceSessionId(device)
        val conn = openConnections.remove(id)
        ioExecutor.execute {
            NativeBridge.detachUsbDevice(id)
            conn?.close()
            runOnUiThread { webView.reload() }
        }
    }

    private fun maybePromptFirmwareDownload() {
        if (firmwarePromptShown || FirmwareManager.allVerified(firmwareDir)) return
        firmwarePromptShown = true

        AlertDialog.Builder(this)
            .setTitle("Download FPGA Firmware?")
            .setMessage(
                "To talk to a physical DSLogic U3Pro16 or DSCope U3P100 over USB-C OTG, " +
                    "DSV-PocketLabs needs DreamSourceLab's two FPGA bitstream files " +
                    "(DSLogicU3Pro16.bin & DSCopeU3P100.bin). They are verified against " +
                    "hardcoded SHA-256 checksums before use."
            )
            .setPositiveButton("Download & Verify") { _, _ ->
                Toast.makeText(this, "Downloading FPGA bitstreams...", Toast.LENGTH_SHORT).show()
                ioExecutor.execute {
                    val res = FirmwareManager.downloadAndVerifyAll(firmwareDir)
                    runOnUiThread {
                        res.onSuccess {
                            Toast.makeText(this, "Firmware verified and ready!", Toast.LENGTH_LONG).show()
                            webView.reload()
                        }.onFailure { err ->
                            Toast.makeText(
                                this,
                                "Firmware download failed: ${err.message}",
                                Toast.LENGTH_LONG
                            ).show()
                        }
                    }
                }
            }
            .setNegativeButton("Demo Mode for Now", null)
            .show()
    }

    private fun extractWebAssetsIfNeeded(destDir: File) {
        val stamp = File(destDir, ".version")
        val versionTag = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "dev"
        } catch (_: Exception) {
            "dev"
        }
        if (stamp.isFile && stamp.readText().trim() == versionTag && File(destDir, "index.html").isFile) {
            return
        }
        if (destDir.exists()) destDir.deleteRecursively()
        destDir.mkdirs()
        copyAssetTree("web", destDir)
        stamp.writeText(versionTag)
    }

    private fun copyAssetTree(assetPath: String, destDir: File) {
        val entries = assets.list(assetPath) ?: return
        if (entries.isEmpty()) {
            destDir.parentFile?.mkdirs()
            assets.open(assetPath).use { input ->
                destDir.outputStream().use { output -> input.copyTo(output) }
            }
        } else {
            destDir.mkdirs()
            for (entry in entries) {
                copyAssetTree("$assetPath/$entry", File(destDir, entry))
            }
        }
    }

    private fun downloadCaptureToStorage(
        url: String,
        contentDisposition: String?,
        mimeType: String?
    ) {
        val filename = URLUtil.guessFileName(url, contentDisposition, mimeType)
        ioExecutor.execute {
            runCatching {
                val conn = URL(url).openConnection() as HttpURLConnection
                val bytes = try {
                    conn.inputStream.use { it.readBytes() }
                } finally {
                    conn.disconnect()
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val values = ContentValues().apply {
                        put(MediaStore.Downloads.DISPLAY_NAME, filename)
                        put(MediaStore.Downloads.MIME_TYPE, mimeType ?: "application/octet-stream")
                        put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
                    }
                    val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                        ?: error("MediaStore insert failed")
                    contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
                } else {
                    val outDir = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: filesDir
                    File(outDir, filename).writeBytes(bytes)
                }
            }.onSuccess {
                runOnUiThread {
                    Toast.makeText(this, "Saved $filename to Downloads", Toast.LENGTH_SHORT).show()
                }
            }.onFailure { err ->
                runOnUiThread {
                    Toast.makeText(this, "Export failed: ${err.message}", Toast.LENGTH_LONG).show()
                }
            }
        }
    }

    private fun setImmersiveFullscreen(enabled: Boolean) {
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        if (enabled) {
            controller.hide(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
        }
    }
}
