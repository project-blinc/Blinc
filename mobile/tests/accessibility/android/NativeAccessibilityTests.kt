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

            perform(name, AccessibilityNodeInfo.ACTION_SET_TEXT, Bundle().apply {
                putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, "Ada")
            })
            eventually("text is replaced") { refreshed(name)?.text?.toString() == "Ada" }

            perform(name, AccessibilityNodeInfo.ACTION_SET_SELECTION, Bundle().apply {
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, 1)
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, 1)
            })
            eventually("caret moves") { refreshed(name)?.textSelectionStart == 1 }
            val granularity = Bundle().apply {
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER)
            }
            onMain { provider ->
                // The UI thread cannot process the next native snapshot between these commands.
                val action = AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
                assertTrue(provider!!.performAction(name.id, action, granularity))
                assertTrue(provider.performAction(name.id, action, granularity))
            }
            eventually("two rapid traversals move the caret twice") {
                refreshed(name)?.textSelectionStart == 3
            }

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
