package io.local.aeromusic

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

/**
 * 原生 Android 媒体通知栏服务（参考 QQ 音乐通知栏体验）：
 * - 下滑通知栏与锁屏展示封面大图、歌名、歌手、进度条与 上一首/播放暂停/下一首 按钮
 * - 使用系统原生 MediaSession + Notification.MediaStyle，零额外第三方依赖
 */
class MusicMediaService : Service() {

    companion object {
        const val CHANNEL_ID = "aeromusic_playback"
        const val NOTIFICATION_ID = 10086

        const val ACTION_UPDATE = "io.local.aeromusic.ACTION_UPDATE"
        const val ACTION_STOP = "io.local.aeromusic.ACTION_STOP"
        const val ACTION_MEDIA_CMD = "io.local.aeromusic.ACTION_MEDIA_CMD"
        const val ACTION_PREV = "io.local.aeromusic.ACTION_PREV"
        const val ACTION_TOGGLE = "io.local.aeromusic.ACTION_TOGGLE"
        const val ACTION_NEXT = "io.local.aeromusic.ACTION_NEXT"

        const val EXTRA_TITLE = "title"
        const val EXTRA_ARTIST = "artist"
        const val EXTRA_COVER = "cover"
        const val EXTRA_PLAYING = "playing"
        const val EXTRA_DURATION = "duration"
        const val EXTRA_POSITION = "position"
        const val EXTRA_CMD = "cmd"
        const val EXTRA_POS_MS = "posMs"
    }

    private lateinit var mediaSession: MediaSession
    private lateinit var nm: NotificationManager
    private var wakeLock: PowerManager.WakeLock? = null
    private val executor = Executors.newSingleThreadExecutor()

    private var curTitle = "AeroMusic"
    private var curArtist = "准备播放"
    private var curCoverUrl = ""
    private var curCoverBmp: Bitmap? = null
    private var curPlaying = false
    private var curDuration = 0L
    private var curPosition = 0L

    override fun onCreate() {
        super.onCreate()
        nm = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        ensureChannel()

        val pm = getSystemService(POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "AeroMusic::Playback")

        mediaSession = MediaSession(this, "AeroMusicSession").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = dispatchCmd("play")
                override fun onPause() = dispatchCmd("pause")
                override fun onSkipToNext() = dispatchCmd("next")
                override fun onSkipToPrevious() = dispatchCmd("prev")
                override fun onSeekTo(pos: Long) = dispatchCmd("seek", pos)
            })
            isActive = true
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_UPDATE -> {
                curTitle = intent.getStringExtra(EXTRA_TITLE) ?: curTitle
                curArtist = intent.getStringExtra(EXTRA_ARTIST) ?: curArtist
                val cover = intent.getStringExtra(EXTRA_COVER) ?: ""
                curPlaying = intent.getBooleanExtra(EXTRA_PLAYING, curPlaying)
                curDuration = intent.getLongExtra(EXTRA_DURATION, curDuration)
                curPosition = intent.getLongExtra(EXTRA_POSITION, curPosition)

                if (cover.isEmpty()) {
                    curCoverUrl = ""
                    curCoverBmp = null
                } else if (cover != curCoverUrl) {
                    curCoverUrl = cover
                    curCoverBmp = null
                    fetchCoverAsync(cover)
                }

                updateWakeLock(curPlaying)
                updateSession()
                showNotification()
            }
            ACTION_PREV -> dispatchCmd("prev")
            ACTION_TOGGLE -> dispatchCmd(if (curPlaying) "pause" else "play")
            ACTION_NEXT -> dispatchCmd("next")
            ACTION_STOP -> {
                updateWakeLock(false)
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
        return START_NOT_STICKY
    }

    private fun updateWakeLock(hold: Boolean) {
        val wl = wakeLock ?: return
        try {
            if (hold && !wl.isHeld) wl.acquire(60 * 60 * 1000L)
            else if (!hold && wl.isHeld) wl.release()
        } catch (_: Throwable) {}
    }

    private fun dispatchCmd(cmd: String, posMs: Long = -1L) {
        val b = Intent(ACTION_MEDIA_CMD).apply {
            setPackage(packageName)
            putExtra(EXTRA_CMD, cmd)
            putExtra(EXTRA_POS_MS, posMs)
        }
        sendBroadcast(b)
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val ch = NotificationChannel(
                CHANNEL_ID,
                "音乐播放控制",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "在通知栏与锁屏控制 AeroMusic 播放"
                setShowBadge(false)
                lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            }
            nm.createNotificationChannel(ch)
        }
    }

    private fun updateSession() {
        val meta = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, curTitle)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, curArtist)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, curDuration)
            .apply {
                curCoverBmp?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
            }
            .build()
        mediaSession.setMetadata(meta)

        val actions = PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_SEEK_TO

        val state = if (curPlaying) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        val pb = PlaybackState.Builder()
            .setActions(actions)
            .setState(state, curPosition, if (curPlaying) 1.0f else 0.0f)
            .build()
        mediaSession.setPlaybackState(pb)
    }

    private fun servicePending(action: String, reqCode: Int): PendingIntent {
        val i = Intent(this, MusicMediaService::class.java).apply { this.action = action }
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getService(this, reqCode, i, flags)
    }

    private fun contentPending(): PendingIntent {
        val i = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        return PendingIntent.getActivity(this, 10, i, flags)
    }

    private fun showNotification() {
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }

        val playPauseIcon = if (curPlaying) {
            android.R.drawable.ic_media_pause
        } else {
            android.R.drawable.ic_media_play
        }

        val notification = builder
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle(curTitle)
            .setContentText(curArtist)
            .setContentIntent(contentPending())
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(true)
            .setOngoing(curPlaying)
            .apply {
                curCoverBmp?.let { setLargeIcon(it) }
            }
            .addAction(
                Notification.Action.Builder(
                    android.R.drawable.ic_media_previous,
                    "上一首",
                    servicePending(ACTION_PREV, 1)
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    playPauseIcon,
                    if (curPlaying) "暂停" else "播放",
                    servicePending(ACTION_TOGGLE, 2)
                ).build()
            )
            .addAction(
                Notification.Action.Builder(
                    android.R.drawable.ic_media_next,
                    "下一首",
                    servicePending(ACTION_NEXT, 3)
                ).build()
            )
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(mediaSession.sessionToken)
                    .setShowActionsInCompactView(0, 1, 2)
            )
            .build()

        if (curPlaying) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                    NOTIFICATION_ID,
                    notification,
                    android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
                )
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
        } else {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                stopForeground(STOP_FOREGROUND_DETACH)
            } else {
                @Suppress("DEPRECATION")
                stopForeground(false)
            }
            nm.notify(NOTIFICATION_ID, notification)
        }
    }

    private fun fetchCoverAsync(urlStr: String) {
        executor.execute {
            try {
                val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 5000
                    readTimeout = 5000
                    doInput = true
                }
                conn.connect()
                conn.inputStream.use { input ->
                    val bmp = BitmapFactory.decodeStream(input)
                    if (bmp != null && urlStr == curCoverUrl) {
                        curCoverBmp = bmp
                        updateSession()
                        showNotification()
                    }
                }
            } catch (_: Throwable) {}
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        updateWakeLock(false)
        mediaSession.release()
        executor.shutdownNow()
        super.onDestroy()
    }
}
