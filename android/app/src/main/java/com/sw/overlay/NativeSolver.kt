package com.sw.overlay

import java.nio.ByteBuffer

object NativeSolver {
    init {
        System.loadLibrary("sw_core")
    }

    external fun analyzeFrame(
        buffer: ByteBuffer,
        width: Int,
        height: Int,
        rowStride: Int
    ): FloatArray
}
