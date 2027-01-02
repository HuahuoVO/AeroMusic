package io.local.aeromusic

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import java.util.concurrent.Executors

class MainActivity : TauriActivity() {

    private var webViewRef: WebView? = null
    private var receiverRegistered = false
    private var lastTopInsetDp = 0
    private var lastBottomInsetDp = 0
    private var pendingOverlayEnable = false
    private lateinit var desktopLyricOverlay: DesktopLyricOverlay
    private val cacheExecutor = Executors.newSingleThreadExecutor()

    private fun pushDesktopLyricStateToWebView(enabled: Boolean, locked: Boolean) {
        val wv = webViewRef ?: return
        val js = "window.__aeroDesktopLyricChanged && window.__aeroDesktopLyricChanged($enabled, $locked);"
        runOnUiThread {
            try { wv.evaluateJavascript(js, null) } catch (_: Throwable) {}
        }
    }

    private fun pushMediaActionToWebView(cmd: String, pos: Long = -1L) {
        val wv = webViewRef ?: return
        val js = "window.__aeroMediaAction && window.__aeroMediaAction('$cmd', $pos);"
        runOnUiThread {
            try { wv.evaluateJavascript(js, null) } catch (_: Throwable) {}
        }
    }

    private fun pushSystemInsetsToWebView() {
        val wv = webViewRef ?: return
        val js = "document.documentElement.style.setProperty('--sat','${lastTopInsetDp}px');document.documentElement.style.setProperty('--sab','${lastBottomInsetDp}px');"
        runOnUiThread {
            try { wv.evaluateJavascript(js, null) } catch (_: Throwable) {}
        }
    }

    private fun getCacheLimitBytes(): Long {
        val prefs = getSharedPreferences("aeromusic_prefs", Context.MODE_PRIVATE)
        val mb = prefs.getInt("max_cache_mb", 100).coerceIn(30, 500)
        return mb.toLong() * 1024L * 1024L
    }

    private fun folderSize(dir: File?): Long {
        if (dir == null || !dir.exists()) return 0L
        var sum = 0L
        dir.walkTopDown().forEach { f -> if (f.isFile) sum += f.length() }
        return sum
    }

    private fun trimCacheToLimit() {
        try {
            val limit = getCacheLimitBytes()
            val dirs = listOfNotNull(cacheDir, codeCacheDir, externalCacheDir)
            val files = mutableListOf<File>()
            var total = 0L
            for (d in dirs) {
                if (!d.exists()) continue
                d.walkTopDown().forEach { f ->
                    if (f.isFile) {
                        files.add(f)
                        total += f.length()
                    }
                }
            }
            if (total <= limit) return
            // 按最后修改时间升序删除最旧的缓存文件，绝不触碰 filesDir (session.json / WebView 登录态)
            files.sortBy { it.lastModified() }
            val target = (limit * 75L) / 100L
            for (f in files) {
                if (total <= target) break
                val len = f.length()
                if (f.delete()) total -= len
            }
        } catch (_: Throwable) {}
    }

    private val mediaCmdReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            val cmd = intent?.getStringExtra(MusicMediaService.EXTRA_CMD) ?: return
            val pos = intent.getLongExtra(MusicMediaService.EXTRA_POS_MS, -1L)
            val js = "window.__aeroMediaAction && window.__aeroMediaAction('$cmd', $pos);"
            runOnUiThread {
                webViewRef?.evaluateJavascript(js, null)
            }
        }
    }

    inner class AeroAndroidBridge {
        @JavascriptInterface
        fun updatePlayback(
            title: String,
            artist: String,
            coverUrl: String,
            isPlaying: Boolean,
            durationMs: Long,
            positionMs: Long
        ) {
            val intent = Intent(this@MainActivity, MusicMediaService::class.java).apply {
                action = MusicMediaService.ACTION_UPDATE
                putExtra(MusicMediaService.EXTRA_TITLE, title)
                putExtra(MusicMediaService.EXTRA_ARTIST, artist)
                putExtra(MusicMediaService.EXTRA_COVER, coverUrl)
                putExtra(MusicMediaService.EXTRA_PLAYING, isPlaying)
                putExtra(MusicMediaService.EXTRA_DURATION, durationMs)
                putExtra(MusicMediaService.EXTRA_POSITION, positionMs)
            }
            if (isPlaying && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                startForegroundService(intent)
            } else {
                try { startService(intent) } catch (_: Throwable) {}
            }
        }

        @JavascriptInterface
        fun stopPlayback() {
            val intent = Intent(this@MainActivity, MusicMediaService::class.java).apply {
                action = MusicMediaService.ACTION_STOP
            }
            try { startService(intent) } catch (_: Throwable) {}
        }

        @JavascriptInterface
        fun getCacheSizeBytes(): Long {
            return folderSize(cacheDir) + folderSize(codeCacheDir) + folderSize(externalCacheDir)
        }

        @JavascriptInterface
        fun clearAppCache(): Long {
            val before = getCacheSizeBytes()
            try {
                runOnUiThread {
                    try { webViewRef?.clearCache(true) } catch (_: Throwable) {}
                }
                listOfNotNull(cacheDir, codeCacheDir, externalCacheDir).forEach { dir ->
                    dir.listFiles()?.forEach { child ->
                        try { child.deleteRecursively() } catch (_: Throwable) {}
                    }
                }
            } catch (_: Throwable) {}
            val after = getCacheSizeBytes()
            return (before - after).coerceAtLeast(0L)
        }

        @JavascriptInterface
        fun setCacheLimitMb(limitMb: Int) {
            val clamped = limitMb.coerceIn(30, 500)
            getSharedPreferences("aeromusic_prefs", Context.MODE_PRIVATE)
                .edit()
                .putInt("max_cache_mb", clamped)
                .apply()
            cacheExecutor.execute { trimCacheToLimit() }
        }

        @JavascriptInterface
        fun hasOverlayPermission(): Boolean {
            return ::desktopLyricOverlay.isInitialized && desktopLyricOverlay.hasPermission()
        }

        @JavascriptInterface
        fun requestOverlayPermission() {
            pendingOverlayEnable = true
            runOnUiThread {
                try {
                    val intent = Intent(
                        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                        Uri.parse("package:$packageName")
                    ).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    startActivity(intent)
                } catch (_: Throwable) {
                    pendingOverlayEnable = false
                }
            }
        }

        @JavascriptInterface
        fun setDesktopLyricEnabled(enabled: Boolean): String {
            if (!::desktopLyricOverlay.isInitialized) return "off"
            if (!enabled) {
                pendingOverlayEnable = false
                desktopLyricOverlay.hide()
                return "off"
            }
            if (!desktopLyricOverlay.hasPermission()) {
                pendingOverlayEnable = true
                return "need_permission"
            }
            val ok = desktopLyricOverlay.show()
            return if (ok) "ok" else "off"
        }

        @JavascriptInterface
        fun setDesktopLyricLocked(locked: Boolean) {
            if (::desktopLyricOverlay.isInitialized) {
                desktopLyricOverlay.setLocked(locked)
            }
        }

        @JavascriptInterface
        fun isDesktopLyricEnabled(): Boolean {
            return ::desktopLyricOverlay.isInitialized && desktopLyricOverlay.isShown
        }

        @JavascriptInterface
        fun isDesktopLyricLocked(): Boolean {
            return ::desktopLyricOverlay.isInitialized && desktopLyricOverlay.isLocked
        }

        @JavascriptInterface
        fun updateDesktopLyric(line: String, nextLine: String, sungChars: Int, isPlaying: Boolean) {
            if (::desktopLyricOverlay.isInitialized && desktopLyricOverlay.isShown) {
                desktopLyricOverlay.updateLyric(line, nextLine, sungChars, isPlaying)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        desktopLyricOverlay = DesktopLyricOverlay(
            context = this,
            onStateChanged = { enabled, locked -> pushDesktopLyricStateToWebView(enabled, locked) },
            onMediaAction = { cmd -> pushMediaActionToWebView(cmd, -1L) }
        )

        // Android 13+ 动态申请通知权限，确保下滑通知栏可见播放控制卡片
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1001)
            }
        }

        val filter = IntentFilter(MusicMediaService.ACTION_MEDIA_CMD)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(mediaCmdReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(mediaCmdReceiver, filter)
        }
        receiverRegistered = true
        // 启动时后台检查缓存上限，防止图片与媒体缓存长期堆积占用手机空间
        cacheExecutor.execute { trimCacheToLimit() }
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        webViewRef = webView
        webView.settings.mediaPlaybackRequiresUserGesture = false
        webView.settings.mixedContentMode = WebSettings.MIXED_CONTENT_ALWAYS_ALLOW
        webView.addJavascriptInterface(AeroAndroidBridge(), "AeroAndroid")

        // 注入真实的 Android 状态栏与底部手势/导航栏高度（修复 edge-to-edge 下安全区为 0 导致顶部遮挡/底部偏低）
        ViewCompat.setOnApplyWindowInsetsListener(webView) { v, insets ->
            val sys = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val d = resources.displayMetrics.density.coerceAtLeast(1f)
            lastTopInsetDp = (sys.top / d + 0.5f).toInt()
            lastBottomInsetDp = (sys.bottom / d + 0.5f).toInt()
            pushSystemInsetsToWebView()
            insets
        }
        ViewCompat.requestApplyInsets(webView)
        webView.postDelayed({ pushSystemInsetsToWebView() }, 450)
        webView.postDelayed({ pushSystemInsetsToWebView() }, 1400)

        // 返回键优先关闭舞台/弹窗/抽屉；主页按返回则退到后台继续播放（保留通知栏控制）
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                webView.evaluateJavascript("(window.__aeroHandleBack ? window.__aeroHandleBack() : 'exit')") { res ->
                    if (res == null || !res.contains("handled")) {
                        moveTaskToBack(true)
                    }
                }
            }
        })
    }

    override fun onResume() {
        super.onResume()
        if (pendingOverlayEnable && ::desktopLyricOverlay.isInitialized && desktopLyricOverlay.hasPermission()) {
            pendingOverlayEnable = false
            desktopLyricOverlay.show()
        }
    }

    override fun onDestroy() {
        if (::desktopLyricOverlay.isInitialized) {
            desktopLyricOverlay.destroy()
        }
        if (receiverRegistered) {
            try { unregisterReceiver(mediaCmdReceiver) } catch (_: Throwable) {}
            receiverRegistered = false
        }
        cacheExecutor.shutdownNow()
        super.onDestroy()
    }
}
