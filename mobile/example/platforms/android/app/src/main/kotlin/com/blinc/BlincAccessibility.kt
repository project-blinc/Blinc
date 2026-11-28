package com.blinc

import android.app.Activity
import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import org.json.JSONObject
import java.lang.ref.WeakReference
import kotlin.math.roundToInt

/** Publishes Blinc's rendered controls to accessibility services as virtual views of the native content view. */
internal object BlincAccessibility {
    private var provider = WeakReference<BlincNodeProvider>(null)

    fun install(context: Context) {
        val manager = context.applicationContext.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager ?: return
        manager.addAccessibilityStateChangeListener { BlincNativeBridge.nativeAccessibilityEnabled(it) }
        BlincIme.accessibilityInputFocus = { provider.get()?.inputFocus() }
        BlincNativeBridge.nativeAccessibilityEnabled(manager.isEnabled)
    }

    fun synchronize(activity: Activity, json: String) {
        val content = activity.findViewById<ViewGroup>(android.R.id.content) ?: return
        // NativeActivity's content view is the first child; BlincIme adds its editor after it.
        val host = content.getChildAt(0) ?: content
        val current = provider.get()?.takeIf { it.host === host } ?: BlincNodeProvider(host).also { created ->
            host.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            host.accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun getAccessibilityNodeProvider(view: View): AccessibilityNodeProvider = created

                // The host is only the canvas. It regains input focus whenever Blinc's field
                // blurs, and TalkBack must not follow that away from the control the user is on.
                override fun sendAccessibilityEvent(view: View, eventType: Int) {
                    if (eventType != AccessibilityEvent.TYPE_VIEW_FOCUSED) super.sendAccessibilityEvent(view, eventType)
                }
            }
            provider = WeakReference(created)
        }
        current.update(JSONObject(json))
    }

    fun hover(json: String) {
        provider.get()?.hover(if (json == "null") null else JSONObject(json))
    }
}

internal class BlincNodeProvider(val host: View) : AccessibilityNodeProvider() {
    private data class Range(val min: Float, val max: Float, val current: Float)

    private data class Node(
        val blincId: String, val label: String, val x: Float, val y: Float, val width: Float, val height: Float,
        val disabled: Boolean, val activatable: Boolean, val checked: Boolean?,
        val value: String, val range: Range?, val increment: Boolean, val decrement: Boolean,
        val editable: Boolean, val focusable: Boolean, val inputFocused: Boolean,
        val placeholder: String, val secure: Boolean, val selection: Pair<Int, Int>?,
        val text: Boolean, val live: Int,
    ) {
        val className get() = when {
            text -> TEXT_VIEW
            editable -> EDIT_TEXT
            range != null -> SEEKBAR
            checked != null -> CHECKBOX
            else -> BUTTON
        }
        val clickable get() = (activatable || (editable && focusable)) && !disabled
        val canIncrease get() = range != null && increment && !disabled && range.current < range.max
        val canDecrease get() = range != null && decrement && !disabled && range.current > range.min
        fun contains(px: Float, py: Float) = px >= x && py >= y && px < x + width && py < y + height
    }

    // Blinc's 64-bit stable IDs map to Android's int virtual IDs for the life of the view.
    private val ids = HashMap<String, Int>()
    private var nodes = LinkedHashMap<Int, Node>()
    private var scale = 1f
    private var focused = INVALID
    private var hovered = INVALID
    private val pendingCheckboxClicks = mutableSetOf<Int>()

    fun update(value: JSONObject) {
        val previousScale = scale
        scale = value.getDouble("scale").toFloat()
        val list = value.getJSONArray("nodes")
        val next = LinkedHashMap<Int, Node>()
        for (i in 0 until list.length()) {
            val item = list.getJSONObject(i)
            val blincId = item.getString("id")
            val id = ids.getOrPut(blincId) { ids.size + 1 }
            next[id] = Node(
                blincId, item.getString("label"),
                item.getDouble("x").toFloat(), item.getDouble("y").toFloat(),
                item.getDouble("width").toFloat(), item.getDouble("height").toFloat(),
                item.getBoolean("disabled"), item.getBoolean("activatable"),
                if (item.getString("role") == "checkbox") item.optBoolean("checked") else null,
                item.optString("value"),
                item.optJSONObject("range")?.let {
                    Range(it.getDouble("min").toFloat(), it.getDouble("max").toFloat(), it.getDouble("value").toFloat())
                },
                item.optBoolean("increment"), item.optBoolean("decrement"),
                item.getString("role") == "textfield", item.optBoolean("focusable"), item.optBoolean("focused"),
                item.optString("placeholder"), item.optBoolean("secure"),
                item.optJSONArray("selection")?.let { it.getInt(0) to it.getInt(1) },
                item.getString("role") == "text", item.optInt("live"),
            )
        }
        val previous = nodes
        nodes = next
        if (focused !in nodes) focused = INVALID
        if (hovered !in nodes) hovered = INVALID
        val subtreeChanged = previousScale != scale || previous.keys.toList() != next.keys.toList()
        if (subtreeChanged) {
            send(AccessibilityNodeProvider.HOST_VIEW_ID, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        }
        pendingCheckboxClicks.retainAll(next.keys)
        for ((id, node) in next) {
            val before = previous[id]
            if (!subtreeChanged && before != node) {
                send(id, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
            }
            if (node.checked != previous[id]?.checked && pendingCheckboxClicks.remove(id)) {
                send(id, AccessibilityEvent.TYPE_VIEW_CLICKED)
            }
            if (node.range != null && before != null && node.value != before.value) {
                // The same announcements a SeekBar makes when its progress changes.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    send(id, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED, AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION)
                } else {
                    send(id, AccessibilityEvent.TYPE_VIEW_SELECTED)
                }
            }
            if (node.live != View.ACCESSIBILITY_LIVE_REGION_NONE && before != null && node.label != before.label) {
                send(id, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED, AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT)
            }
            // The keyboard edits BlincIme's hidden editor, which is excluded from accessibility,
            // so the field's own virtual view reports focus, text and cursor changes.
            if (node.editable && before != null) {
                if (node.inputFocused && !before.inputFocused) send(id, AccessibilityEvent.TYPE_VIEW_FOCUSED)
                if (node.value != before.value) {
                    textChanged(id, before.value, node.value)
                } else if (node.selection != before.selection && node.selection != null) {
                    send(id, AccessibilityEvent.TYPE_VIEW_TEXT_SELECTION_CHANGED) { event ->
                        event.fromIndex = node.selection.first
                        event.toIndex = node.selection.second
                        event.itemCount = node.value.length
                    }
                }
            }
        }
    }

    private fun textChanged(id: Int, before: String, after: String) {
        var start = 0
        while (start < before.length && start < after.length && before[start] == after[start]) start++
        var end = 0
        while (end < before.length - start && end < after.length - start &&
            before[before.length - 1 - end] == after[after.length - 1 - end]) end++
        send(id, AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED) { event ->
            event.beforeText = before
            event.fromIndex = start
            event.removedCount = before.length - start - end
            event.addedCount = after.length - start - end
        }
    }

    fun inputFocus(): AccessibilityNodeInfo? =
        nodes.entries.firstOrNull { it.value.editable && it.value.inputFocused }?.let { createAccessibilityNodeInfo(it.key) }

    fun hover(point: JSONObject?) {
        val target = point?.let { p ->
            val x = p.getDouble("x").toFloat()
            val y = p.getDouble("y").toFloat()
            nodes.entries.lastOrNull { it.value.contains(x, y) }?.key
        } ?: INVALID
        if (target == hovered) return
        val previous = hovered
        hovered = target
        if (target != INVALID) send(target, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER)
        if (previous != INVALID) send(previous, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT)
    }

    override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
        if (virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID) {
            val info = newNodeInfo()
            host.onInitializeAccessibilityNodeInfo(info)
            nodes.keys.forEach { info.addChild(host, it) }
            return info
        }
        val node = nodes[virtualViewId] ?: return null
        val info = newNodeInfo(virtualViewId)
        info.packageName = host.context.packageName
        info.className = node.className
        info.text = node.label
        if (node.editable) {
            info.isEditable = true
            info.isFocusable = node.focusable
            info.isFocused = node.inputFocused
            info.isPassword = node.secure
            info.inputType = InputType.TYPE_CLASS_TEXT or
                (if (node.secure) InputType.TYPE_TEXT_VARIATION_PASSWORD else 0)
            // The label is the hint, as Material's labelled text fields report it, so TalkBack
            // reads "Name, Edit box" while empty and "Ada, Edit box, Name" once filled.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                info.text = node.value.ifEmpty { node.label }
                info.hintText = node.label
                info.isShowingHintText = node.value.isEmpty()
            } else if (node.value.isNotEmpty()) {
                info.text = node.value
                info.contentDescription = node.label
            }
            node.selection?.let { info.setTextSelection(it.first, it.second) }
            if (node.focusable && !node.disabled && !node.inputFocused) {
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS)
            }
        }
        info.setParent(host)
        val local = Rect(
            (node.x * scale).roundToInt(), (node.y * scale).roundToInt(),
            ((node.x + node.width) * scale).roundToInt(), ((node.y + node.height) * scale).roundToInt(),
        )
        val origin = IntArray(2)
        host.getLocationOnScreen(origin)
        info.setBoundsInScreen(Rect(local).apply { offset(origin[0], origin[1]) })
        info.isVisibleToUser = true
        info.liveRegion = node.live
        info.isEnabled = !node.disabled
        info.isCheckable = node.checked != null
        info.isChecked = node.checked == true
        info.isAccessibilityFocused = focused == virtualViewId
        info.isClickable = node.clickable
        if (node.clickable) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK)
        node.range?.let { range ->
            info.rangeInfo = newRangeInfo(range)
            // Speak the widget's readout ("50") rather than a percentage of the range.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) info.stateDescription = node.value
            if (node.canIncrease) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
            if (node.canDecrease) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
        }
        info.addAction(
            if (focused == virtualViewId) AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
            else AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS
        )
        return info
    }

    override fun findFocus(focus: Int): AccessibilityNodeInfo? = when (focus) {
        AccessibilityNodeInfo.FOCUS_ACCESSIBILITY -> createAccessibilityNodeInfo(focused)
        AccessibilityNodeInfo.FOCUS_INPUT -> inputFocus()
        else -> null
    }

    override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
        if (virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID) return host.performAccessibilityAction(action, arguments)
        val node = nodes[virtualViewId] ?: return false
        return when (action) {
            // Returning true stops TalkBack injecting a tap as well, so the form submits once.
            AccessibilityNodeInfo.ACTION_CLICK -> {
                val code = if (node.editable) FOCUS else ACTIVATE
                if (!node.clickable || !BlincNativeBridge.nativeAccessibilityAction(node.blincId, code)) return false
                if (node.checked == null) {
                    send(virtualViewId, AccessibilityEvent.TYPE_VIEW_CLICKED)
                } else {
                    // Wait for the Rust snapshot so TalkBack receives the new checked state.
                    pendingCheckboxClicks.add(virtualViewId)
                }
                true
            }
            // Focusing a field taps it, which opens the keyboard through the existing IME sync.
            AccessibilityNodeInfo.ACTION_FOCUS ->
                node.editable && node.focusable && !node.disabled &&
                    BlincNativeBridge.nativeAccessibilityAction(node.blincId, FOCUS)
            // Focus is left alone; the value announcement comes from the next snapshot.
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD ->
                node.canIncrease && BlincNativeBridge.nativeAccessibilityAction(node.blincId, INCREMENT)
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD ->
                node.canDecrease && BlincNativeBridge.nativeAccessibilityAction(node.blincId, DECREMENT)
            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> {
                if (focused == virtualViewId) return false
                val previous = focused
                focused = virtualViewId
                host.invalidate()
                if (previous != INVALID) send(previous, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                send(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
                true
            }
            AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                if (focused != virtualViewId) return false
                focused = INVALID
                host.invalidate()
                send(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                true
            }
            else -> false
        }
    }

    private fun send(virtualViewId: Int, type: Int, changeTypes: Int = 0, configure: (AccessibilityEvent) -> Unit = {}) {
        val parent = host.parent ?: return
        val event = newEvent(type)
        if (virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID) {
            host.onInitializeAccessibilityEvent(event)
            event.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
        } else {
            val node = nodes[virtualViewId] ?: return
            event.text.add(if (node.editable) node.value else node.label)
            event.className = node.className
            event.isPassword = node.secure
            event.isChecked = node.checked == true
            event.contentChangeTypes = changeTypes
            node.range?.let { range ->
                event.itemCount = (range.max - range.min).roundToInt()
                event.currentItemIndex = (range.current - range.min).roundToInt()
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) event.text.add(node.value)
            }
            event.packageName = host.context.packageName
            event.isEnabled = !node.disabled
            event.setSource(host, virtualViewId)
            configure(event)
        }
        parent.requestSendAccessibilityEvent(host, event)
    }

    // Public constructors arrived in API 30. The factories support API 24–29.
    private fun newNodeInfo(virtualViewId: Int = AccessibilityNodeProvider.HOST_VIEW_ID): AccessibilityNodeInfo {
        val isHost = virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return if (isHost) AccessibilityNodeInfo(host) else AccessibilityNodeInfo(host, virtualViewId)
        }
        @Suppress("DEPRECATION")
        return if (isHost) AccessibilityNodeInfo.obtain(host) else AccessibilityNodeInfo.obtain(host, virtualViewId)
    }

    private fun newRangeInfo(range: Range): AccessibilityNodeInfo.RangeInfo {
        val type = AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return AccessibilityNodeInfo.RangeInfo(type, range.min, range.max, range.current)
        }
        @Suppress("DEPRECATION")
        return AccessibilityNodeInfo.RangeInfo.obtain(type, range.min, range.max, range.current)
    }

    private fun newEvent(type: Int): AccessibilityEvent {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return AccessibilityEvent(type)
        }
        @Suppress("DEPRECATION")
        return AccessibilityEvent.obtain(type)
    }

    private companion object {
        const val INVALID = Int.MIN_VALUE
        const val CHECKBOX = "android.widget.CheckBox"
        const val BUTTON = "android.widget.Button"
        const val SEEKBAR = "android.widget.SeekBar"
        const val EDIT_TEXT = "android.widget.EditText"
        const val TEXT_VIEW = "android.widget.TextView"
        const val ACTIVATE = 0
        const val FOCUS = 1
        const val INCREMENT = 3
        const val DECREMENT = 4
    }
}
