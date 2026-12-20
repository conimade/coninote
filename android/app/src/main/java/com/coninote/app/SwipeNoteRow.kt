package com.coninote.app

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.abs

/**
 * iOS Notes-style swipeable row. Swipe right for Pin / Restore and swipe left for Delete.
 * Long press opens the context action sheet.
 */
class SwipeNoteRow(
    context: Context,
    pinned: Boolean,
    deleted: Boolean,
    private val onTap: () -> Unit,
    private val onLongPress: () -> Unit,
    private val onPinAction: () -> Unit,
    private val onDeleteAction: () -> Unit
) : FrameLayout(context) {

    val content: FrameLayout = FrameLayout(context).apply {
        setBackgroundColor(Color.WHITE)
    }

    private val density = resources.displayMetrics.density
    private val actionWidthPx = dp(92)
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val handler = Handler(Looper.getMainLooper())

    private val leftAction: LinearLayout
    private val rightAction: LinearLayout

    private var downX = 0f
    private var downY = 0f
    private var startTx = 0f
    private var dragging = false
    private var longFired = false

    private val longPressRunnable = Runnable {
        if (!dragging && !longFired) {
            longFired = true
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            onLongPress()
        }
    }

    init {
        clipChildren = true
        clipToPadding = true
        isClickable = true
        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)

        leftAction = buildAction(
            iconRes = if (deleted) "ic_restore" else "ic_pin",
            label = if (deleted) "Restore" else if (pinned) "Unpin" else "Pin",
            bgColor = if (deleted) Color.parseColor("#34C759") else Color.parseColor("#FFC300"),
            fgColor = if (deleted) Color.WHITE else Color.parseColor("#1C1C1E")
        ) {
            animateTo(0f)
            onPinAction()
        }
        rightAction = buildAction(
            iconRes = "ic_delete",
            label = "Delete",
            bgColor = Color.parseColor("#FF3B30"),
            fgColor = Color.WHITE
        ) {
            animateTo(0f)
            onDeleteAction()
        }

        addView(leftAction, LayoutParams(actionWidthPx, LayoutParams.MATCH_PARENT, Gravity.START))
        addView(rightAction, LayoutParams(actionWidthPx, LayoutParams.MATCH_PARENT, Gravity.END))
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
    }

    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    private fun buildAction(iconRes: String, label: String, bgColor: Int, fgColor: Int, onClick: () -> Unit): LinearLayout {
        val resId = resources.getIdentifier(iconRes, "drawable", context.packageName)
        val box = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(bgColor)
            isClickable = false
        }
        val icon = ImageView(context).apply {
            setImageResource(resId)
            setColorFilter(fgColor)
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        box.addView(icon, LinearLayout.LayoutParams(dp(22), dp(22)))
        val tv = TextView(context).apply {
            text = label
            textSize = 11f
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            setTextColor(fgColor)
            gravity = Gravity.CENTER
        }
        box.addView(tv, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(3)
        })
        return box
    }

    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean {
        // Route every gesture through this row so the hidden action panes
        // behind the content can never steal touches or swallow a swipe.
        return true
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        val h = measuredHeight
        if (h > 0) {
            val childW = MeasureSpec.makeMeasureSpec(actionWidthPx, MeasureSpec.EXACTLY)
            val childH = MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY)
            leftAction.measure(childW, childH)
            rightAction.measure(childW, childH)
        }
    }

    private fun animateTo(target: Float) {
        if (content.translationX == target) return
        content.animate().translationX(target).setDuration(180).start()
    }

    fun close(immediate: Boolean = true) {
        content.animate().cancel()
        content.translationX = 0f
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.rawX
                downY = event.rawY
                startTx = content.translationX
                dragging = false
                longFired = false
                handler.removeCallbacks(longPressRunnable)
                handler.postDelayed(longPressRunnable, ViewConfiguration.getLongPressTimeout().toLong())
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = event.rawX - downX
                val dy = event.rawY - downY
                if (!dragging && abs(dx) > touchSlop && abs(dx) > abs(dy)) {
                    dragging = true
                    handler.removeCallbacks(longPressRunnable)
                    parent?.requestDisallowInterceptTouchEvent(true)
                }
                if (dragging) {
                    val raw = startTx + dx
                    content.translationX = raw.coerceIn(-actionWidthPx.toFloat(), actionWidthPx.toFloat())
                } else if (abs(dy) > touchSlop) {
                    handler.removeCallbacks(longPressRunnable)
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                handler.removeCallbacks(longPressRunnable)
                parent?.requestDisallowInterceptTouchEvent(false)
                if (dragging) {
                    val tx = content.translationX
                    val target = when {
                        tx > actionWidthPx * 0.36f -> actionWidthPx.toFloat()
                        tx < -actionWidthPx * 0.36f -> -actionWidthPx.toFloat()
                        else -> 0f
                    }
                    animateTo(target)
                } else if (!longFired) {
                    val tx = content.translationX
                    if (tx > 0f && event.x < actionWidthPx) {
                        animateTo(0f)
                        onPinAction()
                    } else if (tx < 0f && event.x > width - actionWidthPx) {
                        animateTo(0f)
                        onDeleteAction()
                    } else if (tx != 0f) {
                        animateTo(0f)
                    } else {
                        onTap()
                    }
                }
                dragging = false
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                handler.removeCallbacks(longPressRunnable)
                parent?.requestDisallowInterceptTouchEvent(false)
                if (dragging) animateTo(0f)
                dragging = false
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun onDetachedFromWindow() {
        handler.removeCallbacks(longPressRunnable)
        super.onDetachedFromWindow()
    }
}
