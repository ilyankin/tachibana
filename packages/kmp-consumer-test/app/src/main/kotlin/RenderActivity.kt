package io.github.ilyankin.consumer

import android.app.Activity
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Bundle
import android.view.View
import android.view.WindowManager

/** Test-only host that keeps the main Looper busy with one draw pass per frame, like a scrolling reader page. */
class RenderActivity : Activity() {
    lateinit var renderView: RenderView
        private set

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        @Suppress("DEPRECATION")
        window.addFlags(
            WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON or
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
        )
        renderView = RenderView(this)
        setContentView(renderView)
    }
}

class RenderView(context: Context) : View(context) {
    /** Written from the test thread; when false the view stops invalidating and the UI goes idle. */
    @Volatile
    var rendering = true
        set(value) {
            field = value
            if (value) postInvalidateOnAnimation()
        }

    @Volatile
    var frames = 0L
        private set

    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textSize = 54f
    }
    private val box = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(40, 120, 200) }
    private val lines = List(48) { "第${it}行 🍣食べました。猫が窓の外を静かに眺めている。" }

    init {
        setBackgroundColor(Color.BLACK)
    }

    override fun onDraw(canvas: Canvas) {
        val f = frames++
        val shift = (f * 9 % 900).toFloat()
        canvas.save()
        canvas.translate(0f, -shift)
        lines.forEachIndexed { i, line -> canvas.drawText(line, 24f, 70f + i * 70f, text) }
        canvas.restore()
        canvas.drawRoundRect(40f + (f * 5 % 600), 200f, 340f + (f * 5 % 600), 420f, 40f, 40f, box)
        if (rendering) postInvalidateOnAnimation()
    }
}
