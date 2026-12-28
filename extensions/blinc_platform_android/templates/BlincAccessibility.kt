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
import android.icu.text.BreakIterator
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
            "button" -> if (checked != null) TOGGLE_BUTTON else BUTTON
            else -> BUTTON
        }
        val clickable get() = (activatable || (textField && focusable)) && !disabled
        val canEdit get() = textField && editable && !disabled
        val canIncrease get() = range != null && increment && !disabled && range.current < range.max
        val canDecrease get() = range != null && decrement && !disabled && range.current > range.min
        val caret get() = selection ?: (value.length to value.length)
        fun contains(px: Float, py: Float) = px >= x && py >= y && px < x + width && py < y + height
    }

    private data class Traversal(val from: Int, val to: Int, val action: Int, val granularity: Int)

    private data class PendingSelection(
        val id: Int, val text: String, val range: Pair<Int, Int>, val traversal: Traversal?,
    )

    private val selections = LinkedHashMap<Long, PendingSelection>()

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
                if (item.isNull("checked")) null else item.getBoolean("checked"), item.optBoolean("selected"),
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
        value.optJSONArray("selections")?.let { results ->
            for (i in 0 until results.length()) {
                val result = results.getJSONArray(i)
                val selection = selections.remove(result.getLong(0)) ?: continue
                val traversal = selection.traversal ?: continue
                if (!result.getBoolean(1) || nodes[selection.id]?.value != selection.text) continue
                send(selection.id, AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY) { event ->
                    event.fromIndex = traversal.from
                    event.toIndex = traversal.to
                    event.action = traversal.action
                    event.movementGranularity = traversal.granularity
                }
            }
        }
        selections.values.removeAll { it.id !in nodes }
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
        if (node.textField) describeTextField(info, virtualViewId, node)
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

    private fun describeTextField(info: AccessibilityNodeInfo, id: Int, node: Node) {
        info.isEditable = node.canEdit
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
        val (anchor, caret) = currentSelection(id, node)
        if (!node.secure && anchor != caret) {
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
                val (from, to) = if (start < 0 || end < 0) length to length else start to end
                node.canEdit && from <= length && to <= length && select(virtualViewId, node, Pair(from, to))
            }
            AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY ->
                node.canEdit && traverse(virtualViewId, node, forward = true, arguments)
            AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY ->
                node.canEdit && traverse(virtualViewId, node, forward = false, arguments)
            AccessibilityNodeInfo.ACTION_COPY -> node.canEdit && !node.secure && copySelection(virtualViewId, node)
            AccessibilityNodeInfo.ACTION_CUT -> node.canEdit && !node.secure && copySelection(virtualViewId, node) && replaceSelection(virtualViewId, node, "")
            AccessibilityNodeInfo.ACTION_PASTE -> {
                val clip = clipboard()?.primaryClip?.takeIf { it.itemCount > 0 } ?: return false
                val text = clip.getItemAt(0).coerceToText(host.context)?.toString() ?: return false
                node.canEdit && replaceSelection(virtualViewId, node, text)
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

    private fun currentSelection(id: Int, node: Node): Pair<Int, Int> =
        selections.values.lastOrNull { it.id == id && it.text == node.value }?.range ?: node.caret

    private fun select(id: Int, node: Node, range: Pair<Int, Int>, traversal: Traversal? = null): Boolean {
        val token = nextSelectionRequest++
        val argument = JSONObject()
            .put("start", range.first)
            .put("end", range.second)
            .put("selectionRequest", token)
        if (!dispatch(node, SET_SELECTION, argument.toString())) return false
        selections[token] = PendingSelection(id, node.value, range, traversal)
        return true
    }

    private fun replaceSelection(id: Int, node: Node, text: String): Boolean {
        val (anchor, caret) = currentSelection(id, node)
        val argument = JSONObject().put("start", minOf(anchor, caret)).put("end", maxOf(anchor, caret))
            .put("text", text)
        return dispatch(node, REPLACE_TEXT, argument.toString())
    }

    private fun clipboard() = host.context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    private fun copySelection(id: Int, node: Node): Boolean {
        val (anchor, caret) = currentSelection(id, node)
        if (anchor == caret) return false
        val manager = clipboard() ?: return false
        val text = node.value.substring(minOf(anchor, caret), maxOf(anchor, caret))
        manager.setPrimaryClip(ClipData.newPlainText(node.label, text))
        return true
    }

    // Find a word segment in the movement direction. ICU classifies spaces and punctuation as WORD_NONE.
    private fun wordRange(text: String, caret: Int, forward: Boolean): Pair<Int, Int>? {
        val words = BreakIterator.getWordInstance(host.resources.configuration.locales[0])
        words.setText(text)
        var boundary = if (forward) words.following(caret) else words.preceding(caret)
        while (boundary != BreakIterator.DONE) {
            if (forward) {
                val isWord = words.ruleStatus >= BreakIterator.WORD_NONE_LIMIT
                val start = words.previous()
                if (isWord) return maxOf(caret, start) to boundary
                words.next()
                boundary = words.next()
            } else {
                val end = words.next()
                val isWord = words.ruleStatus >= BreakIterator.WORD_NONE_LIMIT
                words.previous()
                if (isWord) return boundary to minOf(caret, end)
                boundary = words.previous()
            }
        }
        return null
    }

    private fun traverse(id: Int, node: Node, forward: Boolean, arguments: Bundle?): Boolean {
        val granularity = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT) ?: return false
        val extend = arguments.getBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN)
        val text = node.value
        val (anchor, caret) = currentSelection(id, node)
        val segment = when (granularity) {
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER -> {
                val characters = BreakIterator.getCharacterInstance(host.resources.configuration.locales[0])
                characters.setText(text)
                val boundary = if (forward) characters.following(caret) else characters.preceding(caret)
                if (boundary == BreakIterator.DONE) return false
                minOf(caret, boundary) to maxOf(caret, boundary)
            }
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD -> wordRange(text, caret, forward) ?: return false
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_LINE,
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PARAGRAPH,
            AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PAGE -> if (forward) caret to text.length else 0 to caret
            else -> return false
        }
        val nextCaret = if (forward) segment.second else segment.first
        if (nextCaret == caret) return false
        val action = if (forward) AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
            else AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
        val range = (if (extend) anchor else nextCaret) to nextCaret
        return select(id, node, range, Traversal(segment.first, segment.second, action, granularity))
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
        var nextSelectionRequest = 1L
        const val INVALID = Int.MIN_VALUE
        const val CHECKBOX = "android.widget.CheckBox"
        const val SWITCH = "android.widget.Switch"
        const val RADIO_BUTTON = "android.widget.RadioButton"
        const val BUTTON = "android.widget.Button"
        const val TOGGLE_BUTTON = "android.widget.ToggleButton"
        const val SEEKBAR = "android.widget.SeekBar"
        const val EDIT_TEXT = "android.widget.EditText"
        const val TEXT_VIEW = "android.widget.TextView"
        const val IMAGE_VIEW = "android.widget.ImageView"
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
