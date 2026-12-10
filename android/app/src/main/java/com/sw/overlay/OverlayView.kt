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

    private val safeFill = Paint().apply {
        color = Color.argb(95, 0, 220, 80)
        style = Paint.Style.FILL
    }
    private val safeBorder = Paint().apply {
        color = Color.argb(210, 0, 235, 90)
        style = Paint.Style.STROKE
        strokeWidth = 3f
    }
    private val mineFill = Paint().apply {
        color = Color.argb(110, 240, 40, 40)
        style = Paint.Style.FILL
    }
    private val mineBorder = Paint().apply {
        color = Color.argb(220, 255, 50, 50)
        style = Paint.Style.STROKE
        strokeWidth = 3f
    }
    private val warnFill = Paint().apply {
        color = Color.argb(80, 250, 185, 20)
        style = Paint.Style.FILL
    }
    private val warnBorder = Paint().apply {
        color = Color.argb(200, 250, 185, 20)
        style = Paint.Style.STROKE
        strokeWidth = 2.5f
    }
    private val textPaint = Paint().apply {
        color = Color.WHITE
        textSize = 24f
        textAlign = Paint.Align.CENTER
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
        while (i + 4 < boxes.size) {
            val l = boxes[i] * scaleX
            val t = boxes[i + 1] * scaleY
            val r = l + boxes[i + 2] * scaleX
            val b = t + boxes[i + 3] * scaleY
            val code = boxes[i + 4]

            when {
                code < 0f -> {
                    canvas.drawRect(l, t, r, b, safeFill)
                    canvas.drawRect(l, t, r, b, safeBorder)
                }
                code > 1.5f -> {
                    canvas.drawRect(l, t, r, b, mineFill)
                    canvas.drawRect(l, t, r, b, mineBorder)
                }
                else -> {
                    canvas.drawRect(l, t, r, b, warnFill)
                    canvas.drawRect(l, t, r, b, warnBorder)
                    val pct = "${(code * 100).toInt()}%"
                    canvas.drawText(pct, (l + r) / 2f, (t + b) / 2f + 8f, textPaint)
                }
            }
            i += 5
        }
    }
}
