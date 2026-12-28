//! Mirror the semantic tree as HTML controls that browsers expose to assistive technology.

use std::collections::{HashMap, HashSet};

use blinc_layout::accessibility::{
    AccessibilityAction, AccessibilityActions, AccessibilityLive, AccessibilityNode,
    AccessibilityRole,
};

/// Every attribute [`DomNode::attributes`] can carry, so stale ones can be removed.
pub(crate) const ATTRIBUTES: &[&str] = &[
    "role",
    "aria-label",
    "aria-roledescription",
    "aria-description",
    "aria-placeholder",
    "placeholder",
    "aria-disabled",
    "readonly",
    "tabindex",
    "aria-selected",
    "aria-checked",
    "aria-pressed",
    "aria-expanded",
    "aria-modal",
    "aria-valuenow",
    "aria-valuetext",
    "aria-live",
    "aria-atomic",
    "aria-busy",
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DomNode {
    pub parent: Option<u64>,
    pub tag: &'static str,
    /// The `type` of an `<input>`.
    pub kind: Option<&'static str>,
    pub attributes: Vec<(&'static str, String)>,
    pub text: String,
    pub value: Option<String>,
    pub checked: Option<bool>,
    /// Selection anchor and caret in UTF-16 code units.
    pub selection: Option<[usize; 2]>,
    /// Left, top, width and height in CSS pixels, relative to the parent.
    pub rect: [f32; 4],
}

impl DomNode {
    pub fn editable(&self) -> bool {
        self.tag == "input" && matches!(self.kind, Some("text" | "password"))
    }

    /// Whether the browser should handle `key` on this focused control instead of Blinc.
    pub fn owns_key(&self, key: &str) -> bool {
        match (self.tag, self.kind) {
            _ if self.editable() => {
                !matches!(key, "Tab" | "Escape" | "Enter" | "ArrowUp" | "ArrowDown")
            }
            ("button", _) => matches!(key, "Enter" | " "),
            ("input", Some("checkbox" | "radio")) => key == " ",
            ("a", _) => key == "Enter",
            _ => false,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct DomUpdate {
    /// Elements to discard. A node whose element type changed is removed and recreated.
    pub removed: Vec<u64>,
    pub nodes: Vec<(u64, DomNode)>,
    /// New child order for each parent that changed; `None` is the layer root.
    pub order: Vec<(Option<u64>, Vec<u64>)>,
    /// The new DOM focus target, when focus changed.
    pub focus: Option<Option<u64>>,
}

#[derive(Default)]
pub(crate) struct SemanticDom {
    nodes: HashMap<u64, DomNode>,
    children: HashMap<Option<u64>, Vec<u64>>,
    focus: Option<u64>,
}

impl SemanticDom {
    pub fn node(&self, id: u64) -> Option<&DomNode> {
        self.nodes.get(&id)
    }

    pub fn focus(&self) -> Option<u64> {
        self.focus
    }

    /// Record an edit the browser already shows, so later input diffs against it.
    pub fn note_value(&mut self, id: u64, value: String) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.value = Some(value);
        }
    }

    pub fn note_selection(&mut self, id: u64, selection: [usize; 2]) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.selection = Some(selection);
        }
    }

    pub fn update(&mut self, semantics: &[AccessibilityNode]) -> Option<DomUpdate> {
        let mut children: HashMap<Option<u64>, Vec<u64>> = HashMap::new();
        for n in semantics {
            children
                .entry(n.parent.map(|p| p.to_raw()))
                .or_default()
                .push(n.id.to_raw());
        }
        let origins: HashMap<u64, (f32, f32)> = semantics
            .iter()
            .map(|n| (n.id.to_raw(), (n.bounds.x, n.bounds.y)))
            .collect();
        let focusable =
            |n: &&AccessibilityNode| n.actions.contains(AccessibilityActions::FOCUS) && !n.disabled;
        // The layer is one stop in the page's tab order, so the browser's Tab can leave it.
        let entry = semantics
            .iter()
            .filter(focusable)
            .find(|n| n.focused)
            .or_else(|| semantics.iter().find(focusable))
            .map(|n| n.id.to_raw());
        let mut update = DomUpdate::default();
        let mut current = HashMap::with_capacity(semantics.len());
        let mut created = HashSet::new();
        for n in semantics {
            let id = n.id.to_raw();
            let origin = n
                .parent
                .and_then(|p| origins.get(&p.to_raw()).copied())
                .unwrap_or_default();
            let node = dom_node(
                n,
                origin,
                children.contains_key(&Some(id)),
                entry == Some(id),
            );
            match self.nodes.get(&id) {
                Some(old) if old.tag != node.tag || old.kind != node.kind => {
                    update.removed.push(id);
                    created.insert(id);
                    update.nodes.push((id, node.clone()));
                }
                Some(old) if *old == node => {}
                Some(_) => update.nodes.push((id, node.clone())),
                None => {
                    created.insert(id);
                    update.nodes.push((id, node.clone()));
                }
            }
            current.insert(id, node);
        }
        update.removed.extend(
            self.nodes
                .keys()
                .filter(|id| !current.contains_key(id))
                .copied(),
        );
        for (parent, ids) in &children {
            let recreated = parent.is_some_and(|p| created.contains(&p));
            if recreated
                || ids.iter().any(|id| created.contains(id))
                || self.children.get(parent) != Some(ids)
            {
                update.order.push((*parent, ids.clone()));
            }
        }
        let focus = semantics.iter().find(|n| n.focused).map(|n| n.id.to_raw());
        if focus != self.focus {
            update.focus = Some(focus);
        }
        self.nodes = current;
        self.children = children;
        self.focus = focus;
        (update != DomUpdate::default()).then_some(update)
    }
}

fn dom_node(n: &AccessibilityNode, origin: (f32, f32), has_children: bool, entry: bool) -> DomNode {
    use AccessibilityRole as R;
    let editable = n.role == R::TextField
        && n.selection.is_some()
        && n.actions.contains(AccessibilityActions::SET_VALUE);
    let (tag, kind, role) = match n.role {
        R::Button => ("button", None, None),
        R::Link => ("a", None, None),
        R::TextField if editable => (
            "input",
            Some(if n.secure { "password" } else { "text" }),
            None,
        ),
        R::TextField => ("div", None, Some("textbox")),
        R::Checkbox => ("input", Some("checkbox"), None),
        R::Switch => ("input", Some("checkbox"), Some("switch")),
        R::Radio => ("input", Some("radio"), None),
        R::Heading => ("h2", None, None),
        R::Text => ("span", None, None),
        R::Tab | R::MenuItem | R::MenuItemCheckbox | R::MenuItemRadio => {
            ("button", None, Some(n.role.as_str()))
        }
        R::Image => ("div", None, Some("img")),
        R::Custom(_) => ("div", None, Some("group")),
        _ => ("div", None, Some(n.role.as_str())),
    };
    // Live regions announce content changes, not name changes.
    let named_by_content = matches!(tag, "button" | "a" | "h2" | "span")
        || matches!(n.role, R::Status | R::Alert)
        || (!has_children && n.role == R::Region);
    let mut attributes = Vec::new();
    let mut set = |name: &'static str, value: &str| attributes.push((name, value.to_owned()));
    if let Some(role) = role {
        set("role", role);
    }
    if !named_by_content && !n.label.is_empty() {
        set("aria-label", &n.label);
    }
    if let R::Custom(name) = n.role {
        set("aria-roledescription", name);
    }
    if !n.hint.is_empty() {
        set("aria-description", &n.hint);
    }
    if !n.placeholder.is_empty() {
        set(
            if editable {
                "placeholder"
            } else {
                "aria-placeholder"
            },
            &n.placeholder,
        );
    }
    if n.disabled {
        set("aria-disabled", "true");
        if editable {
            set("readonly", "");
        }
    }
    if entry {
        set("tabindex", "0");
    } else if matches!(tag, "button" | "a" | "input")
        || n.actions.contains(AccessibilityActions::FOCUS) && !n.disabled
    {
        set("tabindex", "-1");
    }
    if matches!(n.role, R::Tab | R::TreeItem) {
        set("aria-selected", if n.selected { "true" } else { "false" });
    }
    let native_checked = matches!(kind, Some("checkbox" | "radio"));
    if let Some(checked) = n.checked
        && !native_checked
    {
        // A button holds a pressed state; the other roles hold a checked one.
        let name = if n.role == R::Button {
            "aria-pressed"
        } else {
            "aria-checked"
        };
        set(name, if checked { "true" } else { "false" });
    }
    if let Some(expanded) = n.expanded {
        set("aria-expanded", if expanded { "true" } else { "false" });
    }
    if n.modal {
        set("aria-modal", "true");
    }
    if n.role == R::Slider && !n.value.is_empty() {
        if let Ok(value) = n.value.parse::<f64>()
            && value.is_finite()
        {
            set("aria-valuenow", &n.value);
        }
        set("aria-valuetext", &n.value);
    }
    if n.live.root == Some(n.id) {
        set(
            "aria-live",
            match n.live.priority {
                AccessibilityLive::Off => "off",
                AccessibilityLive::Polite => "polite",
                AccessibilityLive::Assertive => "assertive",
            },
        );
        set("aria-atomic", if n.live.atomic { "true" } else { "false" });
        if n.live.busy {
            set("aria-busy", "true");
        }
    }
    let text = if editable || has_children {
        String::new()
    } else if named_by_content {
        n.label.clone()
    } else if n.role == R::TextField {
        n.value.clone()
    } else {
        String::new()
    };
    let b = n.bounds;
    DomNode {
        parent: n.parent.map(|p| p.to_raw()),
        tag,
        kind,
        attributes,
        text,
        value: editable.then(|| n.value.clone()),
        checked: if native_checked {
            Some(n.checked.unwrap_or(false))
        } else {
            None
        },
        selection: if editable { n.selection } else { None },
        rect: [b.x - origin.0, b.y - origin.1, b.width, b.height],
    }
}

/// The replacement that turns `old` into `new`, in UTF-16 code units.
pub(crate) fn text_edit(old: &str, new: &str) -> Option<AccessibilityAction> {
    let old: Vec<u16> = old.encode_utf16().collect();
    let new: Vec<u16> = new.encode_utf16().collect();
    if old == new {
        return None;
    }
    let low = |u: u16| (0xDC00..=0xDFFF).contains(&u);
    let mut prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if prefix > 0
        && [&old, &new]
            .iter()
            .any(|s| s.get(prefix).copied().is_some_and(low))
    {
        prefix -= 1;
    }
    let mut suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    if suffix > 0 && low(new[new.len() - suffix]) {
        suffix -= 1;
    }
    Some(AccessibilityAction::ReplaceText {
        start: prefix,
        end: old.len() - suffix,
        text: String::from_utf16_lossy(&new[prefix..new.len() - suffix]),
    })
}

#[cfg(test)]
mod tests;
