package com.blinc

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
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
import java.text.BreakIterator
import kotlin.math.roundToInt

/** Publishes Blinc's rendered controls to accessibility services as virtual views of the native content view. */
internal object BlincAccessibility {
    private var provider = WeakReference<BlincNodeProvider>(null)

    fun install(context: Context) {
        val manager = context.applicationContext.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager ?: return
        val publish = { BlincNativeBridge.nativeAccessibilityEnabled(manager.isEnabled, manager.isTouchExplorationEnabled) }
        manager.addAccessibilityStateChangeListener { publish() }
        manager.addTouchExplorationStateChangeListener { publish() }
        BlincIme.accessibilityInputFocus = { provider.get()?.inputFocus() }
        publish()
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
        val blincId: String, val role: String, val label: String,
        val x: Float, val y: Float, val width: Float, val height: Float,
        val disabled: Boolean, val activatable: Boolean, val checked: Boolean?, val selected: Boolean,
        val value: String, val range: Range?, val increment: Boolean, val decrement: Boolean,
        val editable: Boolean, val focusable: Boolean, val inputFocused: Boolean,
        val placeholder: String, val secure: Boolean, val selection: Pair<Int, Int>?, val live: Int,
    ) {
        val textField get() = role == "textfield"
        val className get() = when (role) {
            "textfield" -> EDIT_TEXT
            "slider" -> SEEKBAR
            "checkbox" -> CHECKBOX
            "switch" -> SWITCH
            "radio" -> RADIO_BUTTON
            "image" -> IMAGE_VIEW
            "text", "heading" -> TEXT_VIEW
            else -> BUTTON
        }
        val clickable get() = (activatable || (textField && focusable)) && !disabled
        val canEdit get() = textField && editable && !disabled
        val canIncrease get() = range != null && increment && !disabled && range.current < range.max
        val canDecrease get() = range != null && decrement && !disabled && range.current > range.min
        val caret get() = selection ?: (value.length to value.length)
        fun contains(px: Float, py: Float) = px >= x && py >= y && px < x + width && py < y + height
    }

    private data class Traversal(
        val id: Int, val text: String, val selection: Pair<Int, Int>,
        val from: Int, val to: Int, val action: Int, val granularity: Int,
    )

    private val traversals = LinkedHashMap<Long, Traversal>()

    // Blinc's 64-bit stable IDs map to Android's int virtual IDs; numbers are never reused.
    private val ids = HashMap<String, Int>()
    private var nextId = 1
    private var nodes = LinkedHashMap<Int, Node>()
    private var scale = 1f
    private var focused = INVALID
    private var hovered = INVALID

    fun update(value: JSONObject) {
        val previousScale = scale
        scale = value.getDouble("scale").toFloat()
        val list = value.getJSONArray("nodes")
        val next = LinkedHashMap<Int, Node>()
        val present = HashSet<String>()
        for (i in 0 until list.length()) {
            val item = list.getJSONObject(i)
            val blincId = item.getString("id")
            val role = item.getString("role")
            present.add(blincId)
            val id = ids.getOrPut(blincId) { nextId++ }
            next[id] = Node(
                blincId, role, item.getString("label"),
                item.getDouble("x").toFloat(), item.getDouble("y").toFloat(),
                item.getDouble("width").toFloat(), item.getDouble("height").toFloat(),
                item.getBoolean("disabled"), item.getBoolean("activatable"),
                if (role in CHECKABLE_ROLES) item.optBoolean("checked") else null, item.optBoolean("selected"),
                item.optString("value"),
                item.optJSONObject("range")?.let {
                    Range(it.getDouble("min").toFloat(), it.getDouble("max").toFloat(), it.getDouble("value").toFloat())
                },
                item.optBoolean("increment"), item.optBoolean("decrement"),
                item.optBoolean("editable"), item.optBoolean("focusable"), item.optBoolean("focused"),
                item.optString("placeholder"), item.optBoolean("secure"),
                item.optJSONArray("selection")?.let { it.getInt(0) to it.getInt(1) },
                item.optInt("live"),
            )
        }
        ids.keys.retainAll(present)
        val previous = nodes
        nodes = next
        if (focused !in nodes) focused = INVALID
        if (hovered != AccessibilityNodeProvider.HOST_VIEW_ID && hovered !in nodes) hovered = INVALID
        val subtreeChanged = previousScale != scale || previous.keys.toList() != next.keys.toList()
        if (subtreeChanged) {
            send(AccessibilityNodeProvider.HOST_VIEW_ID, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        }
        for ((id, node) in next) {
            val before = previous[id]
            if (!subtreeChanged && before != node) {
                send(id, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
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
            if (node.textField && before != null) {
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
        value.optJSONArray("clicks")?.let { clicks ->
            for (i in 0 until clicks.length()) {
                val id = ids[clicks.getString(i)] ?: continue
                if (nodes[id] != null) send(id, AccessibilityEvent.TYPE_VIEW_CLICKED)
            }
        }
        value.optJSONArray("traversals")?.let { results ->
            for (i in 0 until results.length()) {
                val result = results.getJSONArray(i)
                val traversal = traversals.remove(result.getLong(0)) ?: continue
                if (!result.getBoolean(1) || nodes[traversal.id]?.value != traversal.text) continue
                send(traversal.id, AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY) { event ->
                    event.fromIndex = traversal.from
                    event.toIndex = traversal.to
                    event.action = traversal.action
                    event.movementGranularity = traversal.granularity
                }
            }
        }
        traversals.values.removeAll { it.id !in nodes }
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
        nodes.entries.firstOrNull { it.value.textField && it.value.inputFocused }?.let { createAccessibilityNodeInfo(it.key) }

    fun hover(point: JSONObject?) {
        // Exploring empty canvas lands on the host, as it would for a view without virtual children.
        val target = point?.let { p ->
            val x = p.getDouble("x").toFloat()
            val y = p.getDouble("y").toFloat()
            nodes.entries.lastOrNull { it.value.contains(x, y) }?.key ?: AccessibilityNodeProvider.HOST_VIEW_ID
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
        if (node.role == "image") info.contentDescription = node.label
        if (node.role == "heading" && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) info.isHeading = true
        if (node.textField) describeTextField(info, node)
        info.setParent(host)
        val local = Rect(
            (node.x * scale).roundToInt(), (node.y * scale).roundToInt(),
            ((node.x + node.width) * scale).roundToInt(), ((node.y + node.height) * scale).roundToInt(),
        )
        val origin = IntArray(2)
        host.getLocationOnScreen(origin)
        info.setBoundsInScreen(Rect(local).apply { offset(origin[0], origin[1]) })
        // Blinc leaves fully clipped elements out of the snapshot, so every node is on screen.
        info.isVisibleToUser = true
        info.liveRegion = node.live
        info.isEnabled = !node.disabled
        info.isCheckable = node.checked != null
        info.isChecked = node.checked == true
        info.isSelected = node.selected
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

    private fun describeTextField(info: AccessibilityNodeInfo, node: Node) {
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
        if (!node.canEdit) return
        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT)
        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_PASTE)
        if (node.value.isEmpty()) return
        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_SELECTION)
        info.movementGranularities = TEXT_GRANULARITIES
        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_NEXT_AT_MOVEMENT_GRANULARITY)
        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY)
        if (!node.secure && node.caret.first != node.caret.second) {
            info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_COPY)
            info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CUT)
        }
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
                val code = if (node.textField) FOCUS else ACTIVATE
                if (!node.clickable || !dispatch(node, code)) return false
                if (node.textField) send(virtualViewId, AccessibilityEvent.TYPE_VIEW_CLICKED)
                true
            }
            // Focusing a field taps it, which opens the keyboard through the existing IME sync.
            AccessibilityNodeInfo.ACTION_FOCUS ->
                node.textField && node.focusable && !node.disabled && dispatch(node, FOCUS)
            // Focus is left alone; the value announcement comes from the next snapshot.
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> node.canIncrease && dispatch(node, INCREMENT)
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> node.canDecrease && dispatch(node, DECREMENT)
            AccessibilityNodeInfo.ACTION_SET_TEXT -> node.canEdit && dispatch(
                node, SET_VALUE,
                arguments?.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE)?.toString().orEmpty(),
            )
            AccessibilityNodeInfo.ACTION_SET_SELECTION -> {
                val length = node.value.length
                val start = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, -1) ?: -1
                val end = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, -1) ?: -1
                // Android clears the selection with -1; Blinc then keeps a caret at the end.
                val (from, to) = if (start < 0 || end < 0) length to length else minOf(start, end) to maxOf(start, end)
                node.canEdit && to <= length && select(node, from, to)
            }
            AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY ->
                node.canEdit && traverse(virtualViewId, node, forward = true, arguments)
            AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY ->
                node.canEdit && traverse(virtualViewId, node, forward = false, arguments)
            AccessibilityNodeInfo.ACTION_COPY -> !node.secure && copySelection(node)
            AccessibilityNodeInfo.ACTION_CUT -> node.canEdit && !node.secure && copySelection(node) && replaceSelection(node, "")
            AccessibilityNodeInfo.ACTION_PASTE -> {
                val clip = clipboard()?.primaryClip?.takeIf { it.itemCount > 0 } ?: return false
                val text = clip.getItemAt(0).coerceToText(host.context)?.toString() ?: return false
                node.canEdit && replaceSelection(node, text)
            }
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

    private fun dispatch(node: Node, code: Int, argument: String? = null) =
        BlincNativeBridge.nativeAccessibilityAction(node.blincId, code, argument)

    private fun select(node: Node, start: Int, end: Int) =
        dispatch(node, SET_SELECTION, JSONObject().put("start", start).put("end", end).toString())

    private fun replaceSelection(node: Node, text: String): Boolean {
        val (start, end) = node.caret
        return dispatch(node, REPLACE_TEXT, JSONObject().put("start", start).put("end", end).put("text", text).toString())
    }

    private fun clipboard() = host.context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    private fun copySelection(node: Node): Boolean {
        val (start, end) = node.caret
        if (start == end) return false
        val manager = clipboard() ?: return false
        manager.setPrimaryClip(ClipData.newPlainText(node.label, node.value.substring(start, end)))
        return true
    }

    // Moves the caret by character, word or the whole single-line field, as TextView does for TalkBack.
    private fun traverse(id: Int, node: Node, forward: Boolean, arguments: Bundle?): Boolean {
        val granularity = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT) ?: return false
        val extend = arguments.getBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN)
        val text = node.value
        val pending = traversals.values.lastOrNull { it.id == id && it.text == text }
        val (selectionStart, selectionEnd) = pending?.selection ?: node.caret
        val from = if (forward) selectionEnd else selectionStart
        val to = when (granularity) {
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER ->
                if (forward) {
                    if (from < text.length) text.offsetByCodePoints(from, 1) else from
                } else {
                    if (from > 0) text.offsetByCodePoints(from, -1) else from
                }
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD -> {
                val words = BreakIterator.getWordInstance().apply { setText(text) }
                val boundary = if (forward) words.following(from) else words.preceding(from)
                if (boundary == BreakIterator.DONE) from else boundary
            }
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_LINE,
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PARAGRAPH,
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PAGE -> if (forward) text.length else 0
            else -> return false
        }
        if (to == from) return false
        val anchor = if (forward) selectionStart else selectionEnd
        val selection = if (extend) minOf(anchor, to) to maxOf(anchor, to) else Pair(to, to)
        val token = nextTraversal++
        val argument = JSONObject()
            .put("start", selection.first)
            .put("end", selection.second)
            .put("traversal", token)
        if (!dispatch(node, SET_SELECTION, argument.toString())) return false
        val action = if (forward) AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
            else AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
        traversals[token] = Traversal(id, text, selection, minOf(from, to), maxOf(from, to), action, granularity)
        return true
    }

    private fun send(virtualViewId: Int, type: Int, changeTypes: Int = 0, configure: (AccessibilityEvent) -> Unit = {}) {
        val manager = host.context.getSystemService(AccessibilityManager::class.java) ?: return
        if (!manager.isEnabled) return
        val parent = host.parent ?: return
        val event = newEvent(type)
        if (virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID) {
            host.onInitializeAccessibilityEvent(event)
            if (type == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                event.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
            }
        } else {
            val node = nodes[virtualViewId] ?: return
            event.text.add(if (node.textField) node.value else node.label)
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
        var nextTraversal = 1L
        const val INVALID = Int.MIN_VALUE
        const val CHECKBOX = "android.widget.CheckBox"
        const val SWITCH = "android.widget.Switch"
        const val RADIO_BUTTON = "android.widget.RadioButton"
        const val BUTTON = "android.widget.Button"
        const val SEEKBAR = "android.widget.SeekBar"
        const val EDIT_TEXT = "android.widget.EditText"
        const val TEXT_VIEW = "android.widget.TextView"
        const val IMAGE_VIEW = "android.widget.ImageView"
        val CHECKABLE_ROLES = setOf("checkbox", "switch", "radio")
        const val TEXT_GRANULARITIES = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER or
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD or AccessibilityNodeInfo.MOVEMENT_GRANULARITY_LINE or
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PARAGRAPH or AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PAGE

        // Codes decoded by `mobile_accessibility::decode_action` in Rust.
        const val ACTIVATE = 0
        const val FOCUS = 1
        const val SET_VALUE = 2
        const val INCREMENT = 3
        const val DECREMENT = 4
        const val REPLACE_TEXT = 5
        const val SET_SELECTION = 6
    }
}
