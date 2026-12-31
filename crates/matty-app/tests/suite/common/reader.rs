//! What a screen reader is given: the accessibility tree the window sends to
//! the platform, which holds less than the element queries of [`super::Drive`]
//! see (an element without an id or a role is not in it).

use std::collections::{HashMap, HashSet};

use gpui_kit::{AccessibleAction, VisualTestContext};
use serde_json::Value;

use super::Drive as _;

/// One node of the tree, as `Window::debug_a11y_tree_json` writes it.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: u64,
    aria: Value,
    children: Vec<String>,
}

impl Node {
    fn get(&self, key: &str) -> &str {
        self.aria[key].as_str().unwrap_or_default()
    }

    pub fn role(&self) -> &str {
        self.get("role")
    }

    pub fn label(&self) -> &str {
        self.get("label")
    }

    pub fn value(&self) -> &str {
        self.get("value")
    }

    /// Whether the platform reads the node out as its text changes.
    pub fn is_live(&self) -> bool {
        matches!(self.get("live"), "Polite" | "Assertive")
    }

    /// Where it is, in the window's pixels: left, top, right and bottom.
    pub fn bounds(&self) -> [f64; 4] {
        let sides = self.aria["bounds"].as_array();
        let side = |at: usize| sides.and_then(|sides| sides[at].as_f64());
        [0, 1, 2, 3].map(|at| side(at).unwrap_or_default())
    }

    pub fn placeholder(&self) -> &str {
        self.get("placeholder")
    }

    /// The node in a failed test's words.
    pub fn text(&self) -> String {
        format!(
            "{} {:?} in the accessibility tree",
            self.role(),
            self.label()
        )
    }

    pub fn is(&self, key: &str) -> bool {
        self.aria[key] == Value::Bool(true)
    }

    /// Whether it is the chosen one of a set of radio buttons, with nothing
    /// left to press.
    pub fn is_chosen_radio(&self) -> bool {
        self.role() == "RadioButton" && (self.is("selected") || self.get("toggled") == "True")
    }

    pub fn does(&self, action: &str) -> bool {
        self.aria["on_action"]
            .as_array()
            .is_some_and(|actions| actions.iter().any(|does| does == action))
    }
}

pub struct Tree {
    root: String,
    focus: String,
    nodes: HashMap<String, Node>,
}

impl Tree {
    /// The node a screen reader is on.
    pub fn focused(&self) -> &Node {
        &self.nodes[&self.focus]
    }

    /// Every node a screen reader can get to, parents first.
    pub fn reached(&self) -> Vec<&Node> {
        self.under(&self.root)
    }

    /// What there is to get to in the open modal dialog, or else in the window.
    pub fn in_front(&self) -> Vec<&Node> {
        let dialog =
            |(_, node): &(&String, &Node)| node.role().ends_with("Dialog") && !node.is("hidden");
        let dialog = self.nodes.iter().find(dialog);
        self.under(dialog.map_or(&self.root, |(id, _)| id))
    }

    fn under(&self, id: &str) -> Vec<&Node> {
        let mut found = Vec::new();
        let mut next = vec![id];
        while let Some(id) = next.pop() {
            let node = &self.nodes[id];
            if !node.is("hidden") {
                found.push(node);
                next.extend(node.children.iter().rev().map(String::as_str));
            }
        }
        found
    }

    /// All there is to read under the first node with `role` and `label`.
    #[track_caller]
    pub fn text_of(&self, role: &str, label: &str) -> Vec<&str> {
        let found = self
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role && node.label() == label);
        let Some((id, _)) = found else {
            let all: HashSet<_> = self
                .reached()
                .iter()
                .map(|node| (node.role(), node.label()))
                .collect();
            panic!("no {role} is called {label:?}: {all:?}");
        };
        self.under(id)
            .into_iter()
            .filter(|node| node.role() == "Label")
            .map(Node::value)
            .collect()
    }
}

/// Presses the control the way a screen reader does, without the pointer or
/// the keyboard.
#[track_caller]
pub fn press(role: &str, label: &str, cx: &mut VisualTestContext) {
    let tree = tree(cx);
    let nodes = tree.reached().into_iter();
    let found = nodes.filter(|node| node.role() == role && node.label() == label);
    let [node] = found.collect::<Vec<_>>()[..] else {
        panic!("not exactly one {role} is called {label:?}");
    };
    assert!(node.does("Click"), "{} can be pressed", node.text());
    cx.simulate_accessibility_action(node.id, AccessibleAction::Click);
    cx.settle();
}

/// The tree of the window as it is now. A window makes one only once a screen
/// reader asked for it, as the first call here does.
pub fn tree(cx: &mut VisualTestContext) -> Tree {
    cx.simulate_accessibility_activation();
    cx.redraw();
    let json = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree: Value = serde_json::from_str(&json.unwrap()).unwrap();
    let id = |key: &str| tree[key].as_str().map(str::to_owned);
    let nodes = tree["nodes"].as_object().unwrap().iter();
    Tree {
        root: id("root").unwrap(),
        focus: id("focus").unwrap(),
        nodes: nodes
            .map(|(id, node)| {
                let children = node["children"].as_array().into_iter().flatten();
                let node = Node {
                    id: node["accesskit_id"].as_str().unwrap().parse().unwrap(),
                    aria: node["aria"].clone(),
                    children: children
                        .filter_map(|child| child.as_str().map(str::to_owned))
                        .collect(),
                };
                (id.clone(), node)
            })
            .collect(),
    }
}
