//! Keep HTML controls in step with the semantic tree and route their events back into Blinc.
//!
//! The controls sit in a transparent layer over the canvas, at the bounds of the regions
//! they stand for, so screen-reader cursors and touch exploration land on the drawn
//! control. `<canvas data-semantics="fallback">` places them inside the canvas as its
//! fallback content instead.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use blinc_layout::accessibility::AccessibilityAction;
use blinc_layout::renderer::RenderTree;
use blinc_layout::tree::StableNodeId;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::WebApp;
use crate::error::{BlincError, Result};
use crate::web_accessibility::{ATTRIBUTES, DomNode, DomUpdate, SemanticDom, text_edit};

const NODE: &str = "data-node";
const KEY_TAB: u32 = 9;
const SYNC_MS: u64 = 100;
const IDLE_SYNC_MS: u64 = 500;
const OVERLAY_STYLE: &str =
    "position:absolute;overflow:hidden;pointer-events:none;opacity:0;margin:0;padding:0;border:0";
const ELEMENT_STYLE: &str =
    "position:absolute;overflow:hidden;margin:0;padding:0;border:0;box-sizing:border-box";

pub(super) struct DomLayer {
    document: web_sys::Document,
    canvas: web_sys::HtmlCanvasElement,
    root: web_sys::HtmlElement,
    overlay: bool,
    placed: [i32; 4],
    elements: HashMap<u64, web_sys::HtmlElement>,
    semantics: SemanticDom,
    dirty: bool,
    composing: bool,
    synced_at: Option<u64>,
}

impl DomLayer {
    pub fn new(canvas: &web_sys::HtmlCanvasElement) -> Option<Self> {
        let document = canvas.owner_document()?;
        let root: web_sys::HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
        let overlay = canvas.get_attribute("data-semantics").as_deref() != Some("fallback");
        if overlay {
            root.style().set_css_text(OVERLAY_STYLE);
            canvas
                .parent_node()?
                .insert_before(&root, canvas.next_sibling().as_ref())
                .ok()?;
        } else {
            canvas.append_child(&root).ok()?;
        }
        Some(Self {
            document,
            canvas: canvas.clone(),
            root,
            overlay,
            placed: [0; 4],
            elements: HashMap::new(),
            semantics: SemanticDom::default(),
            dirty: true,
            composing: false,
            synced_at: None,
        })
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether the focused control handles this key natively instead of Blinc.
    fn owns_key(&self, event: &web_sys::KeyboardEvent) -> bool {
        self.target(event)
            .and_then(|(id, _)| self.semantics.node(id))
            .is_some_and(|node| node.owns_key(&event.key()))
    }

    fn owns_edit(&self, event: &web_sys::Event) -> bool {
        self.target(event)
            .and_then(|(id, _)| self.semantics.node(id))
            .is_some_and(DomNode::editable)
    }

    fn has_focus(&self) -> bool {
        self.document
            .active_element()
            .is_some_and(|active| self.root.contains(Some(active.as_ref())))
    }

    /// Whether keyboard input belongs to Blinc rather than to another control in the page.
    fn keyboard_is_ours(&self) -> bool {
        let Some(active) = self.document.active_element() else {
            return true;
        };
        self.root.contains(Some(active.as_ref()))
            || self.canvas.unchecked_ref::<web_sys::Element>() == &active
            || self
                .document
                .body()
                .is_some_and(|body| body.unchecked_ref::<web_sys::Element>() == &active)
            || self.document.document_element().as_ref() == Some(&active)
    }

    /// Mirror the semantic tree, at most every [`SYNC_MS`] while painting unless marked dirty.
    pub fn sync(&mut self, tree: &RenderTree, now: u64, painted: bool) {
        let interval = if painted { SYNC_MS } else { IDLE_SYNC_MS };
        if !self.dirty
            && self
                .synced_at
                .is_some_and(|at| now.saturating_sub(at) < interval)
        {
            return;
        }
        self.dirty = false;
        self.synced_at = Some(now);
        if self.overlay {
            self.place();
        }
        if let Some(update) = self.semantics.update(&tree.accessibility_nodes()) {
            self.apply(update);
        }
    }

    fn place(&mut self) {
        let c = &self.canvas;
        let placed = [
            c.offset_left(),
            c.offset_top(),
            c.client_width(),
            c.client_height(),
        ];
        if placed == self.placed {
            return;
        }
        self.placed = placed;
        let style = self.root.style();
        for (name, value) in ["left", "top", "width", "height"].into_iter().zip(placed) {
            let _ = style.set_property(name, &format!("{value}px"));
        }
    }

    fn apply(&mut self, update: DomUpdate) {
        for id in update.removed {
            if let Some(element) = self.elements.remove(&id) {
                element.remove();
            }
        }
        for (id, node) in &update.nodes {
            if let Some(element) = self.element(*id, node) {
                self.write(&element, node);
            }
        }
        for (parent, ids) in update.order {
            let parent: &web_sys::Node = match parent {
                None => self.root.as_ref(),
                Some(id) => match self.elements.get(&id) {
                    Some(element) => element.as_ref(),
                    None => continue,
                },
            };
            for id in ids {
                if let Some(element) = self.elements.get(&id) {
                    let _ = parent.append_child(element);
                }
            }
        }
        let Some(focus) = update.focus else {
            return;
        };
        let active = self.document.active_element();
        match focus.and_then(|id| Some((id, self.elements.get(&id)?))) {
            Some((id, element)) => {
                if active.as_ref() != Some(element.unchecked_ref()) {
                    let _ = element.focus();
                    if let Some(node) = self.semantics.node(id) {
                        self.write(element, node);
                    }
                }
            }
            None => {
                if let Some(active) = active.and_then(|a| a.dyn_into::<web_sys::HtmlElement>().ok())
                    && self.root.contains(Some(active.as_ref()))
                {
                    let _ = active.blur();
                }
            }
        }
    }

    fn element(&mut self, id: u64, node: &DomNode) -> Option<web_sys::HtmlElement> {
        if let Some(element) = self.elements.get(&id) {
            return Some(element.clone());
        }
        let element: web_sys::HtmlElement = self
            .document
            .create_element(node.tag)
            .ok()?
            .dyn_into()
            .ok()?;
        element.set_attribute(NODE, &id.to_string()).ok()?;
        match node.tag {
            "button" => element.set_attribute("type", "button").ok()?,
            "a" => element.set_attribute("href", "#").ok()?,
            _ => {}
        }
        if let Some(kind) = node.kind {
            element.set_attribute("type", kind).ok()?;
        }
        if node.editable() {
            element.set_attribute("autocomplete", "off").ok()?;
        }
        if self.overlay {
            element.style().set_css_text(ELEMENT_STYLE);
        }
        self.elements.insert(id, element.clone());
        Some(element)
    }

    fn write(&self, element: &web_sys::HtmlElement, node: &DomNode) {
        for &name in ATTRIBUTES {
            match node.attributes.iter().find(|(n, _)| *n == name) {
                Some((_, value)) => {
                    if element.get_attribute(name).as_deref() != Some(value) {
                        let _ = element.set_attribute(name, value);
                    }
                }
                None => {
                    if element.has_attribute(name) {
                        let _ = element.remove_attribute(name);
                    }
                }
            }
        }
        self.set_text(element, &node.text);
        if self.overlay {
            let style = element.style();
            for (name, value) in ["left", "top", "width", "height"]
                .into_iter()
                .zip(node.rect)
            {
                let _ = style.set_property(name, &format!("{value}px"));
            }
        }
        let Some(input) = element.dyn_ref::<web_sys::HtmlInputElement>() else {
            return;
        };
        if let Some(checked) = node.checked {
            input.set_checked(checked);
        }
        let focused = self.document.active_element().as_ref() == Some(element.unchecked_ref());
        if focused && self.composing {
            return;
        }
        if let Some(value) = &node.value
            && input.value() != *value
        {
            input.set_value(value);
        }
        if let Some([anchor, caret]) = node.selection
            && focused
            && selection(input) != Some([anchor, caret])
        {
            let _ = input.set_selection_range_with_direction(
                anchor.min(caret) as u32,
                anchor.max(caret) as u32,
                if caret < anchor {
                    "backward"
                } else {
                    "forward"
                },
            );
        }
    }

    /// Update the element's own text in place, so live regions announce the change.
    fn set_text(&self, element: &web_sys::HtmlElement, text: &str) {
        let mut existing = None;
        let mut child = element.first_child();
        while let Some(node) = child {
            child = node.next_sibling();
            if node.node_type() == web_sys::Node::TEXT_NODE {
                if existing.is_none() {
                    existing = Some(node);
                } else {
                    let _ = element.remove_child(&node);
                }
            }
        }
        match existing {
            Some(node) if text.is_empty() => {
                let _ = element.remove_child(&node);
            }
            Some(node) => {
                if node.text_content().as_deref() != Some(text) {
                    node.set_text_content(Some(text));
                }
            }
            None if !text.is_empty() => {
                let _ = element.insert_before(
                    &self.document.create_text_node(text).unchecked_into(),
                    element.first_child().as_ref(),
                );
            }
            None => {}
        }
    }

    fn target(&self, event: &web_sys::Event) -> Option<(u64, web_sys::Element)> {
        let element: web_sys::Element = event.target()?.dyn_into().ok()?;
        self.node_element(element)
    }

    fn node_element(&self, element: web_sys::Element) -> Option<(u64, web_sys::Element)> {
        let element = element.closest(&format!("[{NODE}]")).ok()??;
        if !self.root.contains(Some(element.as_ref())) {
            return None;
        }
        Some((element.get_attribute(NODE)?.parse().ok()?, element))
    }
}

impl WebApp {
    /// Whether a key event belongs to the page or a focused control rather than to Blinc.
    /// Tab from the first or last stop leaves the UI for the browser to move focus on.
    pub(super) fn yields_key(&self, event: &web_sys::KeyboardEvent) -> bool {
        let Some(layer) = self.accessibility.as_ref() else {
            return false;
        };
        if layer.owns_key(event) || !layer.keyboard_is_ours() {
            return true;
        }
        event.type_() == "keydown"
            && event.key() == "Tab"
            && !(event.ctrl_key() || event.alt_key() || event.meta_key())
            && layer.has_focus()
            && self
                .current_tree
                .as_ref()
                .is_some_and(|tree| tree.tab_leaves(&self.ctx.event_router, event.shift_key()))
    }

    pub(super) fn yields_paste(&self, event: &web_sys::Event) -> bool {
        self.accessibility
            .as_ref()
            .is_some_and(|layer| layer.owns_edit(event) || !layer.keyboard_is_ours())
    }

    /// Focus arriving from the page lands on the first stop, or the last for Shift+Tab, as
    /// Blinc's own Tab order has them.
    fn enter_from_page(&mut self, backward: bool) -> bool {
        let Some(tree) = self.current_tree.as_mut() else {
            return false;
        };
        blinc_layout::widgets::blur_all_text_inputs();
        self.ctx.event_router.set_focus(None);
        let entered = tree.handle_navigation_key(&mut self.ctx.event_router, KEY_TAB, backward);
        self.semantics_changed();
        blinc_layout::request_redraw();
        entered
    }

    pub(super) fn semantics_changed(&mut self) {
        if let Some(layer) = self.accessibility.as_mut() {
            layer.mark_dirty();
        }
    }

    fn perform_accessibility_action(&mut self, id: u64, action: AccessibilityAction) -> bool {
        let Some(tree) = self.current_tree.as_mut() else {
            return false;
        };
        let handled = tree.perform_accessibility_action_with_router(
            &mut self.ctx.event_router,
            StableNodeId::from_raw(id),
            action,
        );
        self.semantics_changed();
        blinc_layout::request_redraw();
        handled
    }

    /// Route focus, activation and editing on the semantic controls into Blinc.
    pub(super) fn install_accessibility_listeners(app_rc: &Rc<RefCell<Self>>) -> Result<()> {
        let Some((root, document)) = app_rc
            .borrow()
            .accessibility
            .as_ref()
            .map(|layer| (layer.root.clone(), layer.document.clone()))
        else {
            return Ok(());
        };
        let app = Rc::clone(app_rc);
        listen(
            &root,
            "focusin",
            Box::new(move |event| {
                let Ok(mut app) = app.try_borrow_mut() else {
                    return;
                };
                let Some(layer) = app.accessibility.as_ref() else {
                    return;
                };
                let Some((id, _)) = layer.target(&event) else {
                    return;
                };
                let backward = event
                    .dyn_ref::<web_sys::FocusEvent>()
                    .and_then(|e| e.related_target())
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                    .filter(|from| !layer.root.contains(Some(from)))
                    .map(|from| {
                        layer.root.compare_document_position(&from)
                            & web_sys::Node::DOCUMENT_POSITION_FOLLOWING
                            != 0
                    });
                if let Some(backward) = backward
                    && app.enter_from_page(backward)
                {
                    return;
                }
                let Some(layer) = app.accessibility.as_ref() else {
                    return;
                };
                if layer.semantics.focus() == Some(id) {
                    return;
                }
                // Focus that reaches a control in this layer came from the keyboard or
                // assistive technology, so Blinc draws its focus ring on the canvas.
                app.ctx.event_router.note_keyboard(KEY_TAB);
                app.perform_accessibility_action(id, AccessibilityAction::Focus);
            }),
        )?;

        let app = Rc::clone(app_rc);
        listen(
            &root,
            "focusout",
            Box::new(move |event| {
                let Ok(mut app) = app.try_borrow_mut() else {
                    return;
                };
                let Some(layer) = app.accessibility.as_ref() else {
                    return;
                };
                // No related target also covers a click on the canvas and switching windows,
                // where Blinc keeps its focus.
                let Some(next) = event
                    .dyn_ref::<web_sys::FocusEvent>()
                    .and_then(|e| e.related_target())
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                else {
                    return;
                };
                if layer.root.contains(Some(&next))
                    || layer.canvas.unchecked_ref::<web_sys::Node>() == &next
                {
                    return;
                }
                blinc_core::BlincContextState::get().set_focus(None);
                app.semantics_changed();
                blinc_layout::request_redraw();
            }),
        )?;

        let app = Rc::clone(app_rc);
        listen(
            &root,
            "click",
            Box::new(move |event| {
                let Ok(mut app) = app.try_borrow_mut() else {
                    return;
                };
                let Some((id, _)) = app.accessibility.as_ref().and_then(|l| l.target(&event))
                else {
                    return;
                };
                // Blinc owns the checked state and links have no destination.
                event.prevent_default();
                app.perform_accessibility_action(id, AccessibilityAction::Activate);
            }),
        )?;

        let app = Rc::clone(app_rc);
        listen(
            &root,
            "input",
            Box::new(move |event| {
                let Ok(mut app) = app.try_borrow_mut() else {
                    return;
                };
                let Some(layer) = app.accessibility.as_ref() else {
                    return;
                };
                let Some((id, element)) = layer.target(&event) else {
                    return;
                };
                let Some(input) = element.dyn_ref::<web_sys::HtmlInputElement>() else {
                    return;
                };
                let Some(old) = layer
                    .semantics
                    .node(id)
                    .filter(|node| node.editable())
                    .and_then(|node| node.value.clone())
                else {
                    return;
                };
                let value = input.value();
                let selection = selection(input);
                let Some(edit) = text_edit(&old, &value) else {
                    return;
                };
                app.perform_accessibility_action(id, edit);
                if let Some(layer) = app.accessibility.as_mut() {
                    layer.semantics.note_value(id, value);
                    if let Some(selection) = selection {
                        layer.semantics.note_selection(id, selection);
                    }
                }
            }),
        )?;

        for (name, composing) in [("compositionstart", true), ("compositionend", false)] {
            let app = Rc::clone(app_rc);
            listen(
                &root,
                name,
                Box::new(move |_| {
                    if let Ok(mut app) = app.try_borrow_mut()
                        && let Some(layer) = app.accessibility.as_mut()
                    {
                        layer.composing = composing;
                        layer.mark_dirty();
                    }
                }),
            )?;
        }

        let app = Rc::clone(app_rc);
        listen(
            &document,
            "selectionchange",
            Box::new(move |_| {
                let Ok(mut app) = app.try_borrow_mut() else {
                    return;
                };
                let Some(layer) = app.accessibility.as_ref() else {
                    return;
                };
                let Some((id, element)) = layer
                    .document
                    .active_element()
                    .and_then(|active| layer.node_element(active))
                else {
                    return;
                };
                let Some(node) = layer.semantics.node(id).filter(|node| node.editable()) else {
                    return;
                };
                let Some([anchor, caret]) = element
                    .dyn_ref::<web_sys::HtmlInputElement>()
                    .and_then(selection)
                else {
                    return;
                };
                if node.selection == Some([anchor, caret]) {
                    return;
                }
                app.perform_accessibility_action(
                    id,
                    AccessibilityAction::SetSelection {
                        start: anchor,
                        end: caret,
                    },
                );
                if let Some(layer) = app.accessibility.as_mut() {
                    layer.semantics.note_selection(id, [anchor, caret]);
                }
            }),
        )?;
        Ok(())
    }
}

fn listen(
    target: &web_sys::EventTarget,
    name: &str,
    handler: Box<dyn FnMut(web_sys::Event)>,
) -> Result<()> {
    let closure = Closure::wrap(handler);
    target
        .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())
        .map_err(|e| BlincError::Platform(format!("add {name} listener failed: {e:?}")))?;
    closure.forget();
    Ok(())
}

/// The input's selection anchor and caret in UTF-16 code units.
fn selection(input: &web_sys::HtmlInputElement) -> Option<[usize; 2]> {
    let start = input.selection_start().ok()?? as usize;
    let end = input.selection_end().ok()?? as usize;
    let backward = input.selection_direction().ok().flatten().as_deref() == Some("backward");
    Some(if backward { [end, start] } else { [start, end] })
}
