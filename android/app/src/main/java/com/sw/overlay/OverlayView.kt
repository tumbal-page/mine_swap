package com.sw.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.View

class OverlayView(context: Context) : View(context) {
    private var boxes: FloatArray = FloatArray(0)
    private var scaleX: Float = 1f
    private var scaleY: Float = 1f

    private val safeBorder = Paint().apply {
        color = Color.argb(230, 0, 235, 95)
        style = Paint.Style.STROKE
        strokeWidth = 6f
        isAntiAlias = true
    }
    private val mineBorder = Paint().apply {
        color = Color.argb(235, 255, 50, 50)
        style = Paint.Style.STROKE
        strokeWidth = 6f
        isAntiAlias = true
    }
    private val warnBorder = Paint().apply {
        color = Color.argb(215, 250, 195, 20)
        style = Paint.Style.STROKE
        strokeWidth = 5f
        isAntiAlias = true
    }
    private val textPaint = Paint().apply {
        color = Color.argb(230, 255, 230, 120)
        textSize = 22f
        textAlign = Paint.Align.LEFT
        isAntiAlias = true
        setShadowLayer(3f, 0f, 0f, Color.BLACK)
    }

    fun updateBoxes(data: FloatArray, sx: Float, sy: Float) {
        boxes = data
        scaleX = sx
        scaleY = sy
        postInvalidate()
    }

    fun clear() {
        boxes = FloatArray(0)
        postInvalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        var i = 0
        while (i + 5 <= boxes.size) {
            // Rect is exactly the tile bounds; STROKE paints are centered on the
            // path, so the border lands precisely on the game tile edges.
            val l = boxes[i] * scaleX
            val t = boxes[i + 1] * scaleY
            val r = boxes[i] * scaleX + boxes[i + 2] * scaleX
            val b = boxes[i + 1] * scaleY + boxes[i + 3] * scaleY
            val code = boxes[i + 4]

            when {
                code < 0f -> canvas.drawRect(l, t, r, b, safeBorder)
                code > 1.5f -> canvas.drawRect(l, t, r, b, mineBorder)
                else -> {
                    canvas.drawRect(l, t, r, b, warnBorder)
                    val pct = "${(code * 100).toInt()}%"
                    canvas.drawText(pct, l + 6f, t + 24f, textPaint)
                }
            }
            i += 5
        }
    }
}
