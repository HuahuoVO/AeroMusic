package io.local.aeromusic

import android.Manifest
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.view.animation.OvershootInterpolator
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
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
    private val cacheExecutor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private var splashView: FrameLayout? = null
    private val splashAnimators = mutableListOf<ObjectAnimator>()
    private var splashShownAt = 0L
    private var splashDismissed = false

    private fun dp(v: Float): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics).toInt()

    private fun attachNativeSplashOverlay() {
        val root = findViewById<ViewGroup>(android.R.id.content) ?: return
        if (splashView != null) return
        val isDark = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

        val overlay = FrameLayout(this).apply {
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
            elevation = dp(40f).toFloat()
            isClickable = true
            isFocusable = true
            background = GradientDrawable(
                GradientDrawable.Orientation.TL_BR,
                if (isDark) intArrayOf(
                    Color.parseColor("#130F21"),
                    Color.parseColor("#1B1530"),
                    Color.parseColor("#0F1824")
                ) else intArrayOf(
                    Color.parseColor("#EDF3FD"),
                    Color.parseColor("#E3ECFA"),
                    Color.parseColor("#F5ECF9")
                )
            )
        }

        // 柔和极光背景光晕球（呼应主界面液态氛围背景）
        val orb1 = View(this).apply {
            val size = dp(320f)
            layoutParams = FrameLayout.LayoutParams(size, size, Gravity.TOP or Gravity.START).apply {
                leftMargin = -dp(95f)
                topMargin = -dp(70f)
            }
            background = GradientDrawable().apply {
                gradientType = GradientDrawable.RADIAL_GRADIENT
                gradientRadius = size / 2f
                colors = if (isDark) {
                    intArrayOf(Color.parseColor("#665B46A8"), Color.TRANSPARENT)
                } else {
                    intArrayOf(Color.parseColor("#8898C4FF"), Color.TRANSPARENT)
                }
            }
        }
        val orb2 = View(this).apply {
            val size = dp(290f)
            layoutParams = FrameLayout.LayoutParams(size, size, Gravity.BOTTOM or Gravity.END).apply {
                rightMargin = -dp(80f)
                bottomMargin = -dp(55f)
            }
            background = GradientDrawable().apply {
                gradientType = GradientDrawable.RADIAL_GRADIENT
                gradientRadius = size / 2f
                colors = if (isDark) {
                    intArrayOf(Color.parseColor("#55468A88"), Color.TRANSPARENT)
                } else {
                    intArrayOf(Color.parseColor("#77F2C6B0"), Color.TRANSPARENT)
                }
            }
        }
        overlay.addView(orb1)
        overlay.addView(orb2)

        // 中央液态玻璃圆角图标容器 + 品牌标题 + 律动音浪条
        val centerCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.CENTER
            ).apply {
                bottomMargin = dp(28f)
            }
        }

        val iconCard = FrameLayout(this).apply {
            val sz = dp(104f)
            layoutParams = LinearLayout.LayoutParams(sz, sz).apply {
                bottomMargin = dp(20f)
            }
            elevation = dp(14f).toFloat()
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(30f).toFloat()
                setColor(if (isDark) Color.parseColor("#CC231D36") else Color.parseColor("#ECFFFFFF"))
                setStroke(
                    dp(1.5f).coerceAtLeast(1),
                    if (isDark) Color.parseColor("#38FFFFFF") else Color.parseColor("#EEFFFFFF")
                )
            }
            scaleX = 0.80f
            scaleY = 0.80f
            alpha = 0f
        }
        val iconImg = ImageView(this).apply {
            val pad = dp(14f)
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
            setPadding(pad, pad, pad, pad)
            setImageResource(R.mipmap.ic_launcher)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        iconCard.addView(iconImg)
        centerCol.addView(iconCard)

        val titleView = TextView(this).apply {
            text = "AeroMusic"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 25f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            letterSpacing = 0.03f
            setTextColor(if (isDark) Color.parseColor("#F5F6FA") else Color.parseColor("#0F172A"))
            alpha = 0f
            translationY = dp(14f).toFloat()
        }
        centerCol.addView(titleView)

        val subtitleView = TextView(this).apply {
            text = "液态玻璃 · 轻量化音乐体验"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setTextColor(if (isDark) Color.parseColor("#AA9CC2C0") else Color.parseColor("#995C6678"))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(6f)
            }
            alpha = 0f
            translationY = dp(14f).toFloat()
        }
        centerCol.addView(subtitleView)

        // 5 柱微型呼吸音浪（呼应播放器音浪滑块语言）
        val waveRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                dp(26f)
            ).apply {
                topMargin = dp(22f)
            }
            alpha = 0f
        }
        val barHeights = floatArrayOf(11f, 20f, 26f, 18f, 12f)
        val barColor = if (isDark) Color.parseColor("#9CC2C0") else Color.parseColor("#0562EF")
        barHeights.forEachIndexed { idx, hDp ->
            val bar = View(this).apply {
                layoutParams = LinearLayout.LayoutParams(dp(4f), dp(hDp)).apply {
                    marginStart = dp(3.5f)
                    marginEnd = dp(3.5f)
                }
                background = GradientDrawable().apply {
                    shape = GradientDrawable.RECTANGLE
                    cornerRadius = dp(99f).toFloat()
                    setColor(barColor)
                }
            }
            waveRow.addView(bar)
            val anim = ObjectAnimator.ofFloat(bar, View.SCALE_Y, 0.42f, 1.0f).apply {
                duration = 540L
                startDelay = idx * 85L
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                interpolator = DecelerateInterpolator()
            }
            splashAnimators.add(anim)
            anim.start()
        }
        centerCol.addView(waveRow)
        overlay.addView(centerCol)

        val footerView = TextView(this).apply {
            text = "RUST + TAURI · HI-RES AUDIO"
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
            letterSpacing = 0.18f
            setTextColor(if (isDark) Color.parseColor("#66E8E8F2") else Color.parseColor("#665C6678"))
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            ).apply {
                bottomMargin = dp(42f)
            }
            alpha = 0f
        }
        overlay.addView(footerView)

        root.addView(overlay)
        splashView = overlay
        splashShownAt = SystemClock.elapsedRealtime()

        // 流畅弹性入场动画
        iconCard.animate().alpha(1f).scaleX(1f).scaleY(1f)
            .setDuration(460L).setInterpolator(OvershootInterpolator(1.22f)).start()
        titleView.animate().alpha(1f).translationY(0f)
            .setStartDelay(90L).setDuration(380L).setInterpolator(DecelerateInterpolator()).start()
        subtitleView.animate().alpha(1f).translationY(0f)
            .setStartDelay(150L).setDuration(380L).setInterpolator(DecelerateInterpolator()).start()
        waveRow.animate().alpha(0.92f)
            .setStartDelay(210L).setDuration(320L).start()
        footerView.animate().alpha(1f)
            .setStartDelay(240L).setDuration(340L).start()

        // 兜底超时关闭，防止极端情况卡在开屏页
        mainHandler.postDelayed({ dismissSplashOverlay() }, 1800L)
    }

    private fun dismissSplashOverlay() {
        mainHandler.post {
            if (splashDismissed) return@post
            val overlay = splashView ?: return@post
            val elapsed = SystemClock.elapsedRealtime() - splashShownAt
            val minShowMs = 680L
            if (elapsed < minShowMs) {
                mainHandler.postDelayed({ dismissSplashOverlay() }, minShowMs - elapsed)
                return@post
            }
            splashDismissed = true
            overlay.animate()
                .alpha(0f)
                .scaleX(1.06f)
                .scaleY(1.06f)
                .setDuration(360L)
                .setInterpolator(DecelerateInterpolator())
                .withEndAction {
                    splashAnimators.forEach { it.cancel() }
                    splashAnimators.clear()
                    (overlay.parent as? ViewGroup)?.removeView(overlay)
                    splashView = null
                }
                .start()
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
        fun notifyAppReady() {
            dismissSplashOverlay()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        attachNativeSplashOverlay()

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
        webView.setBackgroundColor(Color.TRANSPARENT)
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

    override fun onDestroy() {
        mainHandler.removeCallbacksAndMessages(null)
        splashAnimators.forEach { it.cancel() }
        splashAnimators.clear()
        if (receiverRegistered) {
            try { unregisterReceiver(mediaCmdReceiver) } catch (_: Throwable) {}
            receiverRegistered = false
        }
        cacheExecutor.shutdownNow()
        super.onDestroy()
    }
}
