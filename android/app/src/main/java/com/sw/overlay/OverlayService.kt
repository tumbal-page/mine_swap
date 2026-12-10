package com.sw.overlay

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.util.DisplayMetrics
import android.view.Gravity
import android.view.MotionEvent
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.app.NotificationCompat

class OverlayService : Service() {
    companion object {
        const val EXTRA_RESULT_CODE = "result_code"
        const val EXTRA_DATA = "data"
        private const val CHANNEL_ID = "sw_overlay_channel"
        private const val SCAN_INTERVAL_MS = 220L
    }

    private lateinit var wm: WindowManager
    private lateinit var overlayView: OverlayView
    private lateinit var bubbleLayout: LinearLayout
    private lateinit var toggleBtn: TextView
    private val mainHandler = Handler(Looper.getMainLooper())

    private var projection: MediaProjection? = null
    private var virtualDisplay: VirtualDisplay? = null
    private var imageReader: ImageReader? = null

    private lateinit var workerThread: HandlerThread
    private lateinit var workerHandler: Handler

    @Volatile
    private var isScanning = false
    private var screenW = 1280
    private var screenH = 720
    private var capW = 960
    private var capH = 540

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        workerThread = HandlerThread("SWAnalyzer").apply { start() }
        workerHandler = Handler(workerThread.looper)

        createNotificationChannel()
        val notif = buildNotification()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(1, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        } else {
            startForeground(1, notif)
        }

        setupOverlayCanvas()
        setupFloatingBubble()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val code = intent?.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED)
            ?: Activity.RESULT_CANCELED
        @Suppress("DEPRECATION")
        val data: Intent? = intent?.getParcelableExtra(EXTRA_DATA)

        if (code == Activity.RESULT_OK && data != null && projection == null) {
            val mgr = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
            projection = mgr.getMediaProjection(code, data)?.apply {
                registerCallback(object : MediaProjection.Callback() {
                    override fun onStop() {
                        stopSelf()
                    }
                }, workerHandler)
            }
            startCapture()
        }
        return START_NOT_STICKY
    }

    private fun readDisplaySize(): Pair<Int, Int> {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val b = wm.currentWindowMetrics.bounds
            Pair(b.width(), b.height())
        } else {
            val m = DisplayMetrics()
            @Suppress("DEPRECATION")
            wm.defaultDisplay.getRealMetrics(m)
            Pair(m.widthPixels, m.heightPixels)
        }
    }

    private fun updateScreenMetrics(): Boolean {
        val (w, h) = readDisplaySize()
        val changed = (w != screenW || h != screenH)
        screenW = w
        screenH = h
        val targetMax = 1000
        val maxDim = maxOf(screenW, screenH)
        val scale = if (maxDim > targetMax) targetMax.toFloat() / maxDim else 1f
        capW = (screenW * scale).toInt().coerceAtLeast(320)
        capH = (screenH * scale).toInt().coerceAtLeast(240)
        return changed
    }

    private fun resizeIfNeeded() {
        if (virtualDisplay != null && updateScreenMetrics()) {
            try {
                overlayView.clear()
                val oldReader = imageReader
                val newReader = ImageReader.newInstance(capW, capH, PixelFormat.RGBA_8888, 2)
                virtualDisplay?.resize(capW, capH, resources.displayMetrics.densityDpi)
                virtualDisplay?.surface = newReader.surface
                imageReader = newReader
                oldReader?.close()
            } catch (_: Exception) {
            }
        }
    }

    private fun setupOverlayCanvas() {
        overlayView = OverlayView(this)
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        )
        wm.addView(overlayView, params)
    }

    private fun setupFloatingBubble() {
        bubbleLayout = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(18, 12, 18, 12)
            setBackgroundColor(Color.argb(210, 24, 28, 36))
        }

        toggleBtn = TextView(this).apply {
            text = "OFF"
            setTextColor(Color.LTGRAY)
            textSize = 13f
            setPadding(10, 6, 16, 6)
        }

        val closeBtn = TextView(this).apply {
            text = "✕"
            setTextColor(Color.rgb(255, 110, 110))
            textSize = 14f
            setPadding(10, 6, 10, 6)
            setOnClickListener { stopSelf() }
        }

        bubbleLayout.addView(toggleBtn)
        bubbleLayout.addView(closeBtn)

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = 40
            y = 220
        }

        var initX = 0
        var initY = 0
        var touchX = 0f
        var touchY = 0f
        var moved = false

        toggleBtn.setOnTouchListener { _, ev ->
            when (ev.action) {
                MotionEvent.ACTION_DOWN -> {
                    initX = params.x
                    initY = params.y
                    touchX = ev.rawX
                    touchY = ev.rawY
                    moved = false
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (ev.rawX - touchX).toInt()
                    val dy = (ev.rawY - touchY).toInt()
                    if (kotlin.math.abs(dx) > 8 || kotlin.math.abs(dy) > 8) moved = true
                    params.x = initX + dx
                    params.y = initY + dy
                    wm.updateViewLayout(bubbleLayout, params)
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!moved) {
                        isScanning = !isScanning
                        if (isScanning) {
                            toggleBtn.text = "ON ..."
                            toggleBtn.setTextColor(Color.rgb(80, 240, 120))
                        } else {
                            toggleBtn.text = "OFF"
                            toggleBtn.setTextColor(Color.LTGRAY)
                            overlayView.clear()
                        }
                    }
                    true
                }
                else -> false
            }
        }

        wm.addView(bubbleLayout, params)
    }

    private fun startCapture() {
        updateScreenMetrics()
        imageReader = ImageReader.newInstance(capW, capH, PixelFormat.RGBA_8888, 2)
        virtualDisplay = projection?.createVirtualDisplay(
            "SWCapture",
            capW,
            capH,
            resources.displayMetrics.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            imageReader?.surface,
            null,
            workerHandler
        )
        workerHandler.post(scanLoop)
    }

    private val scanLoop = object : Runnable {
        override fun run() {
            resizeIfNeeded()

            val img = try {
                imageReader?.acquireLatestImage()
            } catch (_: Exception) {
                null
            }

            if (img != null) {
                try {
                    if (isScanning) {
                        val plane = img.planes[0]
                        val buf = plane.buffer
                        val boxes = NativeSolver.analyzeFrame(buf, img.width, img.height, plane.rowStride)
                        val sx = screenW.toFloat() / img.width.toFloat()
                        val sy = screenH.toFloat() / img.height.toFloat()
                        overlayView.updateBoxes(boxes, sx, sy)
                        val count = boxes.size / 5
                        val label = "ON ${img.width}x${img.height} [$count]"
                        mainHandler.post {
                            if (isScanning) toggleBtn.text = label
                        }
                    }
                } catch (_: Exception) {
                } finally {
                    img.close()
                }
            }

            workerHandler.postDelayed(this, SCAN_INTERVAL_MS)
        }
    }

    private fun createNotificationChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val ch = NotificationChannel(CHANNEL_ID, "SW Overlay", NotificationManager.IMPORTANCE_LOW)
        nm.createNotificationChannel(ch)
    }

    private fun buildNotification(): Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle("SW Overlay Aktif")
            .setContentText("Tap bubble ON/OFF untuk scan papan")
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .build()
    }

    override fun onDestroy() {
        super.onDestroy()
        workerHandler.removeCallbacksAndMessages(null)
        workerThread.quitSafely()
        virtualDisplay?.release()
        imageReader?.close()
        projection?.stop()
        if (::overlayView.isInitialized) wm.removeView(overlayView)
        if (::bubbleLayout.isInitialized) wm.removeView(bubbleLayout)
    }
}
