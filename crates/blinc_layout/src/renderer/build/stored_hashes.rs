//! Keeping the stored hashes of a node and its ancestors current when the children of the node
//! change outside an update.

use crate::diff::DivHash;
use crate::tree::LayoutNodeId;

use super::super::RenderTree;

impl RenderTree {
    /// Recompute the stored tree and topology hashes of `node` and each of its ancestors from the
    /// stored hashes of their children. If the walk reaches the root, it updates the hashes of
    /// the whole tree too.
    ///
    /// A list that updates its rows in place stores hashes for the rows it builds and for nothing
    /// above them. The next update then compares the page it builds, with the list as it is now,
    /// against hashes of the list as it was, and walks down to the list to find that nothing
    /// differs. The walk stops at a node or a child with no stored hash, and the nodes above keep
    /// their hashes.
    pub(crate) fn refresh_stored_hashes_from(&mut self, node: LayoutNodeId) {
        let mut chain = vec![node];
        chain.extend(self.layout_tree.ancestors(node));
        let mut top = None;
        for id in chain {
            let (Some(&(own, _, _)), Some(&own_topology)) =
                (self.node_hashes.get(&id), self.node_own_topology.get(&id))
            else {
                return;
            };
            let mut children = Vec::new();
            for child in self.layout_tree.children(id) {
                let Some(&(_, tree, topology)) = self.node_hashes.get(&child) else {
                    return;
                };
                children.push((tree.0, topology.0));
            }
            let tree = DivHash::tree_of(own, children.iter().map(|c| c.0));
            let topology = DivHash::topology_with_own(own_topology, children.iter().map(|c| c.1));
            self.node_hashes.insert(id, (own, tree, topology));
            top = Some((id, tree, topology));
        }
        if let Some((id, tree, topology)) = top
            && self.root == Some(id)
        {
            self.tree_hash = Some(tree);
            self.tree_topology_hash = Some(topology);
        }
    }
}
