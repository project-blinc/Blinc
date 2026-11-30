package com.blinc

import android.os.Bundle
import android.test.ActivityInstrumentationTestCase2
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import com.blinc.example.MainActivity

/** Completes the accessibility fixture's form through the virtual views TalkBack reads and operates. */
@Suppress("DEPRECATION")
class NativeAccessibilityTests : ActivityInstrumentationTestCase2<MainActivity>(MainActivity::class.java) {
    private class Found(val id: Int, val info: AccessibilityNodeInfo)

    private fun eventually(message: String, check: () -> Boolean) {
        val deadline = System.nanoTime() + 30_000_000_000L
        while (!check() && System.nanoTime() < deadline) Thread.sleep(25)
        assertTrue(message, check())
    }

    private fun <T> onMain(block: (AccessibilityNodeProvider?) -> T): T {
        var result: Result<T>? = null
        instrumentation.runOnMainSync {
            val content = activity.findViewById<ViewGroup>(android.R.id.content)
            result = runCatching { block(content?.getChildAt(0)?.accessibilityNodeProvider) }
        }
        return result!!.getOrThrow()
    }

    // Virtual IDs are handed out from 1 in snapshot order, so a short scan finds every node.
    private fun find(className: String, name: String): Found? = onMain { provider ->
        (1..256).firstNotNullOfOrNull { id ->
            provider?.createAccessibilityNodeInfo(id)
                ?.takeIf { it.className == className && (it.hintText ?: it.text)?.toString()?.startsWith(name) == true }
                ?.let { Found(id, it) }
        }
    }

    private fun require(className: String, name: String): Found {
        eventually("$className \"$name\" is exposed") { find(className, name) != null }
        return find(className, name)!!
    }

    private fun perform(node: Found, action: Int, arguments: Bundle? = null) =
        assertTrue("action $action on ${node.info.text}", onMain { it!!.performAction(node.id, action, arguments) })

    private fun refreshed(node: Found): AccessibilityNodeInfo? = onMain { it?.createAccessibilityNodeInfo(node.id) }

    private fun setText(node: Found, text: String) {
        perform(node, AccessibilityNodeInfo.ACTION_SET_TEXT, Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        })
        eventually("field shows $text") { refreshed(node)?.text?.toString() == text }
    }

    private fun selectionArguments(anchor: Int, caret: Int) = Bundle().apply {
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, anchor)
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret)
    }

    private fun expectSelection(node: Found, anchor: Int, caret: Int) {
        eventually("selection is $anchor to $caret") {
            val info = refreshed(node)
            info?.textSelectionStart == anchor && info.textSelectionEnd == caret
        }
    }

    private fun movementArguments(granularity: Int, extend: Boolean = false) = Bundle().apply {
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, granularity)
        putBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN, extend)
    }

    private fun verifyTextTraversal(node: Found) {
        setText(node, "abcdef")
        val character = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER
        val extend = movementArguments(character, extend = true)
        val next = AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
        val previous = AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
        onMain { nullableProvider ->
            val provider = checkNotNull(nullableProvider)
            assertTrue(provider.performAction(node.id, AccessibilityNodeInfo.ACTION_SET_SELECTION, selectionArguments(2, 2)))
            repeat(2) { assertTrue(provider.performAction(node.id, next, extend)) }
        }
        expectSelection(node, 2, 4)
        perform(node, previous, extend)
        expectSelection(node, 2, 3)
        onMain { nullableProvider ->
            val provider = checkNotNull(nullableProvider)
            repeat(2) { assertTrue(provider.performAction(node.id, previous, extend)) }
        }
        expectSelection(node, 2, 1)
        perform(node, next, extend)
        expectSelection(node, 2, 2)

        val word = movementArguments(AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD)
        for (text in listOf("Ada Lovelace", "Ada, Lovelace")) {
            setText(node, text)
            perform(node, AccessibilityNodeInfo.ACTION_SET_SELECTION, selectionArguments(0, 0))
            expectSelection(node, 0, 0)
            perform(node, next, word)
            expectSelection(node, 3, 3)
            perform(node, next, word)
            expectSelection(node, text.length, text.length)
            val lastWord = text.indexOf('L')
            perform(node, previous, word)
            expectSelection(node, lastWord, lastWord)
            perform(node, previous, word)
            expectSelection(node, 0, 0)
        }

        val graphemes = "e\u0301👩‍💻"
        setText(node, graphemes)
        perform(node, AccessibilityNodeInfo.ACTION_SET_SELECTION, selectionArguments(0, 0))
        expectSelection(node, 0, 0)
        perform(node, next, movementArguments(character))
        expectSelection(node, 2, 2)
        perform(node, next, movementArguments(character))
        expectSelection(node, graphemes.length, graphemes.length)
    }

    fun testTheFormCanBeDiscoveredCompletedAndSubmitted() {
        // Starting the activity loads the JNI library and installs the host bridge.
        activity
        BlincNativeBridge.nativeAccessibilityEnabled(true, false)
        try {
            require(BUTTON, "Increment")
            val submit = require(BUTTON, "Submit")
            val checkbox = require(CHECKBOX, "Enable notifications")
            val slider = require(SEEKBAR, "Volume")
            val name = require(EDIT_TEXT, "Name")
            val result = require(TEXT_VIEW, "Not submitted")
            assertFalse(require(BUTTON, "Unavailable").info.isEnabled)
            assertEquals(android.view.View.ACCESSIBILITY_LIVE_REGION_POLITE, result.info.liveRegion)
            assertTrue(name.info.actionList.contains(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT))

            val wasChecked = checkbox.info.isChecked
            perform(checkbox, AccessibilityNodeInfo.ACTION_CLICK)
            eventually("checkbox toggles") { refreshed(checkbox)?.isChecked == !wasChecked }

            val volume = slider.info.rangeInfo.current
            perform(slider, AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)
            eventually("slider steps up") { refreshed(slider)?.rangeInfo?.current == volume + 5f }

            verifyTextTraversal(name)
            setText(name, "Ada")

            perform(submit, AccessibilityNodeInfo.ACTION_CLICK)
            val state = if (wasChecked) "unchecked" else "checked"
            val expected = "Submitted: Ada, $state, ${(volume + 5f).toInt()}"
            eventually("live result reads \"$expected\"") { refreshed(result)?.text?.toString() == expected }
        } finally {
            BlincNativeBridge.nativeAccessibilityEnabled(false, false)
        }
    }

    private companion object {
        const val BUTTON = "android.widget.Button"
        const val CHECKBOX = "android.widget.CheckBox"
        const val SEEKBAR = "android.widget.SeekBar"
        const val EDIT_TEXT = "android.widget.EditText"
        const val TEXT_VIEW = "android.widget.TextView"
    }
}
