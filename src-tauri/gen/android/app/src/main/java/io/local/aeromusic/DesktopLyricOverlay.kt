package io.local.aeromusic

import android.content.Context
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.SpannableString
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.abs

class DesktopLyricOverlay(
    private val context: Context,
    private val onStateChanged: (enabled: Boolean, locked: Boolean) -> Unit,
    private val onMediaAction: (cmd: String) -> Unit
) {
    private val appCtx = context.applicationContext
    private val wm = appCtx.getSystemService(Context.WINDOW_SERVICE) as WindowManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val prefs = appCtx.getSharedPreferences("aeromusic_prefs", Context.MODE_PRIVATE)

    private var rootView: LinearLayout? = null
    private var controlsRow: LinearLayout? = null
    private var activeTv: TextView? = null
    private var nextTv: TextView? = null
    private var playPauseBtn: TextView? = null
    private var dualBtn: TextView? = null
    private var layoutParams: WindowManager.LayoutParams? = null

    @Volatile
    var isShown: Boolean = false
        private set

    @Volatile
    var isLocked: Boolean = false
        private set

    private var controlsVisible = false
    private var fontSizeSp = prefs.getFloat("dl_font_sp", 17f).coerceIn(13f, 24f)
    private var dualLine = prefs.getBoolean("dl_dual_line", true)
    private var lastLine = "AeroMusic · 桌面歌词"
    private var lastNextLine = "轻触歌词可展开控制栏，上下拖动调整位置"
    private var lastSungChars = 0
    private var lastPlaying = false

    private val autoHideRunnable = Runnable {
        controlsVisible = false
        applyPanelStyle()
    }

    private fun dp(value: Float): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, appCtx.resources.displayMetrics).toInt()

    fun hasPermission(): Boolean {
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(appCtx)
    }

    fun show(): Boolean {
        if (!hasPermission()) return false
        mainHandler.post {
            if (rootView != null) {
                isShown = true
                applyPanelStyle()
                onStateChanged(true, isLocked)
                return@post
            }
            try {
                createAndAttach()
                isShown = true
                onStateChanged(true, isLocked)
            } catch (_: Throwable) {
                isShown = false
                rootView = null
                onStateChanged(false, false)
            }
        }
        return true
    }

    fun hide() {
        mainHandler.post {
            mainHandler.removeCallbacks(autoHideRunnable)
            val v = rootView
            rootView = null
            controlsRow = null
            activeTv = null
            nextTv = null
            playPauseBtn = null
            dualBtn = null
            layoutParams = null
            isShown = false
            isLocked = false
            controlsVisible = false
            if (v != null) {
                try { wm.removeViewImmediate(v) } catch (_: Throwable) {}
            }
            onStateChanged(false, false)
        }
    }

    fun setLocked(locked: Boolean) {
        mainHandler.post {
            isLocked = locked
            if (locked) {
                controlsVisible = false
                mainHandler.removeCallbacks(autoHideRunnable)
            }
            val v = rootView
            val lp = layoutParams
            if (v != null && lp != null) {
                lp.flags = if (locked) {
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                        WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                        WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                } else {
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                        WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                }
                try { wm.updateViewLayout(v, lp) } catch (_: Throwable) {}
                applyPanelStyle()
            }
            onStateChanged(isShown, isLocked)
        }
    }

    fun updateLyric(line: String, nextLine: String, sungChars: Int, isPlaying: Boolean) {
        val cleanLine = line.trim().ifEmpty { "AeroMusic · 桌面歌词" }
        val cleanNext = nextLine.trim()
        val clampedSung = sungChars.coerceIn(0, cleanLine.length)
        if (
            cleanLine == lastLine &&
            cleanNext == lastNextLine &&
            clampedSung == lastSungChars &&
            isPlaying == lastPlaying &&
            rootView != null
        ) {
            return
        }
        lastLine = cleanLine
        lastNextLine = cleanNext
        lastSungChars = clampedSung
        lastPlaying = isPlaying

        mainHandler.post {
            renderLyricsInternal()
        }
    }

    fun destroy() {
        hide()
    }

    private fun makePillButton(label: String, danger: Boolean = false, onClick: () -> Unit): TextView {
        return TextView(appCtx).apply {
            text = label
            setTextColor(if (danger) Color.parseColor("#FCA5A5") else Color.parseColor("#F1F5F9"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            setPadding(dp(8f), dp(4f), dp(8f), dp(4f))
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(99f).toFloat()
                setColor(if (danger) Color.parseColor("#33EF4444") else Color.parseColor("#24FFFFFF"))
            }
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                marginEnd = dp(5f)
            }
            layoutParams = lp
            setOnClickListener {
                scheduleAutoHide()
                onClick()
            }
        }
    }

    private fun createAndAttach() {
        val dm = appCtx.resources.displayMetrics
        val defaultY = (dm.heightPixels * 0.12f).toInt()
        val savedY = prefs.getInt("dl_overlay_y", defaultY).coerceIn(dp(24f), (dm.heightPixels - dp(120f)).coerceAtLeast(dp(40f)))
        val overlayWidth = (dm.widthPixels * 0.92f).toInt()

        val container = LinearLayout(appCtx).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(14f), dp(9f), dp(14f), dp(10f))
        }

        val ctrl = LinearLayout(appCtx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            visibility = View.GONE
            setPadding(0, 0, 0, dp(7f))
        }

        val prevBtn = makePillButton("⏮") { onMediaAction("prev") }
        val playBtn = makePillButton(if (lastPlaying) "⏸" else "▶") {
            onMediaAction(if (lastPlaying) "pause" else "play")
        }
        val nextBtn = makePillButton("⏭") { onMediaAction("next") }
        val smallBtn = makePillButton("A-") {
            fontSizeSp = (fontSizeSp - 1.5f).coerceIn(13f, 24f)
            prefs.edit().putFloat("dl_font_sp", fontSizeSp).apply()
            renderLyricsInternal()
        }
        val largeBtn = makePillButton("A+") {
            fontSizeSp = (fontSizeSp + 1.5f).coerceIn(13f, 24f)
            prefs.edit().putFloat("dl_font_sp", fontSizeSp).apply()
            renderLyricsInternal()
        }
        val dualToggleBtn = makePillButton(if (dualLine) "双行" else "单行") {
            dualLine = !dualLine
            prefs.edit().putBoolean("dl_dual_line", dualLine).apply()
            dualBtn?.text = if (dualLine) "双行" else "单行"
            renderLyricsInternal()
        }
        val lockBtn = makePillButton("锁") { setLocked(true) }
        val closeBtn = makePillButton("×", danger = true) { hide() }

        ctrl.addView(prevBtn)
        ctrl.addView(playBtn)
        ctrl.addView(nextBtn)
        ctrl.addView(smallBtn)
        ctrl.addView(largeBtn)
        ctrl.addView(dualToggleBtn)
        ctrl.addView(lockBtn)
        ctrl.addView(closeBtn)

        val primaryTv = TextView(appCtx).apply {
            gravity = Gravity.CENTER
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            typeface = Typeface.DEFAULT_BOLD
            setShadowLayer(5.5f, 0f, 1.5f, Color.parseColor("#D8000000"))
        }

        val secondaryTv = TextView(appCtx).apply {
            gravity = Gravity.CENTER
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(Color.parseColor("#C2DDE9F5"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(0, dp(3f), 0, 0)
            setShadowLayer(4.5f, 0f, 1f, Color.parseColor("#CC000000"))
        }

        container.addView(ctrl)
        container.addView(primaryTv)
        container.addView(secondaryTv)

        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        } else {
            @Suppress("DEPRECATION")
            WindowManager.LayoutParams.TYPE_PHONE
        }

        val lp = WindowManager.LayoutParams(
            overlayWidth,
            WindowManager.LayoutParams.WRAP_CONTENT,
            type,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            x = 0
            y = savedY
        }

        // 支持上下顺滑拖动定位，轻触唤出/收起控制条
        var downRawY = 0f
        var startY = 0
        var moved = false
        val touchSlop = dp(7f)

        container.setOnTouchListener { _, event ->
            if (isLocked) return@setOnTouchListener false
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downRawY = event.rawY
                    startY = lp.y
                    moved = false
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dy = (event.rawY - downRawY).toInt()
                    if (abs(dy) > touchSlop) moved = true
                    if (moved) {
                        val maxY = (appCtx.resources.displayMetrics.heightPixels - dp(96f)).coerceAtLeast(dp(40f))
                        lp.y = (startY + dy).coerceIn(dp(16f), maxY)
                        try { wm.updateViewLayout(container, lp) } catch (_: Throwable) {}
                    }
                    true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    if (moved) {
                        prefs.edit().putInt("dl_overlay_y", lp.y).apply()
                    } else if (event.actionMasked == MotionEvent.ACTION_UP) {
                        controlsVisible = !controlsVisible
                        applyPanelStyle()
                        if (controlsVisible) scheduleAutoHide() else mainHandler.removeCallbacks(autoHideRunnable)
                    }
                    true
                }
                else -> false
            }
        }

        rootView = container
        controlsRow = ctrl
        activeTv = primaryTv
        nextTv = secondaryTv
        playPauseBtn = playBtn
        dualBtn = dualToggleBtn
        layoutParams = lp

        applyPanelStyle()
        renderLyricsInternal()
        wm.addView(container, lp)
    }

    private fun scheduleAutoHide() {
        mainHandler.removeCallbacks(autoHideRunnable)
        mainHandler.postDelayed(autoHideRunnable, 4500L)
    }

    private fun applyPanelStyle() {
        val root = rootView ?: return
        controlsRow?.visibility = if (controlsVisible && !isLocked) View.VISIBLE else View.GONE
        if (isLocked) {
            root.background = null
        } else {
            root.background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(if (controlsVisible) 22f else 18f).toFloat()
                setColor(if (controlsVisible) Color.parseColor("#C80D131E") else Color.parseColor("#5C0B1018"))
                setStroke(dp(1f), if (controlsVisible) Color.parseColor("#38FFFFFF") else Color.parseColor("#1CFFFFFF"))
            }
        }
    }

    private fun renderLyricsInternal() {
        val primary = activeTv ?: return
        val secondary = nextTv ?: return
        playPauseBtn?.text = if (lastPlaying) "⏸" else "▶"
        primary.setTextSize(TypedValue.COMPLEX_UNIT_SP, fontSizeSp)
        secondary.setTextSize(TypedValue.COMPLEX_UNIT_SP, (fontSizeSp * 0.72f).coerceIn(11f, 15.5f))

        val span = SpannableString(lastLine)
        if (lastSungChars > 0) {
            val end = lastSungChars.coerceAtMost(lastLine.length)
            span.setSpan(
                ForegroundColorSpan(Color.parseColor("#E6D394")),
                0,
                end,
                Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
            )
            if (end < lastLine.length) {
                span.setSpan(
                    ForegroundColorSpan(Color.parseColor("#EEF5FC")),
                    end,
                    lastLine.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
                )
            }
        } else {
            span.setSpan(
                ForegroundColorSpan(Color.parseColor("#EEF5FC")),
                0,
                lastLine.length,
                Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
            )
        }
        primary.text = span

        if (dualLine && lastNextLine.isNotEmpty()) {
            secondary.text = lastNextLine
            secondary.visibility = View.VISIBLE
        } else {
            secondary.visibility = View.GONE
        }
    }
}
