use std::collections::{HashMap, HashSet};

use crate::model::{Diagram, NodeId, Shape};

/// A structural problem that would produce a broken or misleading output.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ValidationError {
    /// Two elements share an identifier.
    #[error("duplicate id `{0}`")]
    DuplicateId(String),
    /// An identifier is empty.
    #[error("empty id")]
    EmptyId,
    /// A node names a parent that does not exist.
    #[error("node `{node}` has unknown parent `{parent}`")]
    UnknownParent {
        /// The child.
        node: String,
        /// The missing parent.
        parent: String,
    },
    /// A node's parent is not a container.
    #[error("node `{node}` has parent `{parent}`, which is not a container")]
    ParentNotContainer {
        /// The child.
        node: String,
        /// The parent.
        parent: String,
    },
    /// Following parents leads back to the node.
    #[error("node `{0}` is part of a parent cycle")]
    ParentCycle(String),
    /// A node's bounds are not finite or have a negative size.
    #[error("node `{0}` has invalid bounds")]
    InvalidBounds(String),
    /// An edge end names a node that does not exist.
    #[error("edge `{edge}` references unknown node `{node}`")]
    UnknownEndpoint {
        /// The edge.
        edge: String,
        /// The missing node.
        node: String,
    },
    /// An edge has a non-finite bend point.
    #[error("edge `{0}` has a non-finite waypoint")]
    InvalidWaypoint(String),
}

impl Diagram {
    /// Checks the structural invariants back ends rely on. Returns every problem found.
    ///
    /// # Errors
    ///
    /// The list of problems, when there is at least one.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();
        let mut seen = HashSet::new();
        let ids = self
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .chain(self.edges.iter().map(|e| e.id.as_str()));
        for id in ids {
            if id.is_empty() {
                errors.push(ValidationError::EmptyId);
            } else if !seen.insert(id) {
                errors.push(ValidationError::DuplicateId(id.to_owned()));
            }
        }

        let nodes: HashMap<&NodeId, _> = self.nodes.iter().map(|n| (&n.id, n)).collect();
        for node in &self.nodes {
            if !node.bounds.is_valid() {
                errors.push(ValidationError::InvalidBounds(node.id.to_string()));
            }
            let Some(parent_id) = &node.parent else {
                continue;
            };
            match nodes.get(parent_id) {
                None => errors.push(ValidationError::UnknownParent {
                    node: node.id.to_string(),
                    parent: parent_id.to_string(),
                }),
                Some(parent) if parent.shape != Shape::Container => {
                    errors.push(ValidationError::ParentNotContainer {
                        node: node.id.to_string(),
                        parent: parent_id.to_string(),
                    });
                }
                Some(_) => {
                    // Walk up at most `nodes.len()` steps: more means a cycle.
                    let mut current = node.parent.as_ref();
                    for _ in 0..=nodes.len() {
                        match current {
                            Some(id) if id == &node.id => {
                                errors.push(ValidationError::ParentCycle(node.id.to_string()));
                                break;
                            }
                            Some(id) => current = nodes.get(id).and_then(|n| n.parent.as_ref()),
                            None => break,
                        }
                    }
                }
            }
        }

        for edge in &self.edges {
            for end in [&edge.source, &edge.target] {
                if !nodes.contains_key(end) {
                    errors.push(ValidationError::UnknownEndpoint {
                        edge: edge.id.to_string(),
                        node: end.to_string(),
                    });
                }
            }
            if !edge.waypoints.iter().all(|p| p.is_finite()) {
                errors.push(ValidationError::InvalidWaypoint(edge.id.to_string()));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Diagram, DiagramKind, Edge, Node, Point, Rect, Shape, ValidationError};

    fn rect() -> Rect {
        Rect::new(0.0, 0.0, 10.0, 10.0)
    }

    #[test]
    fn valid_diagram_passes() {
        let mut d = Diagram::new(DiagramKind::Flowchart);
        d.nodes.push(Node::new(
            "g",
            Shape::Container,
            "G",
            Rect::new(0.0, 0.0, 100.0, 100.0),
        ));
        d.nodes
            .push(Node::new("a", Shape::Rectangle, "A", rect()).in_container("g"));
        d.nodes.push(Node::new("b", Shape::Rectangle, "B", rect()));
        d.edges.push(Edge::new("e", "a", "b"));
        assert_eq!(d.validate(), Ok(()));
    }

    #[test]
    fn reports_every_problem() {
        let mut d = Diagram::new(DiagramKind::Flowchart);
        d.nodes
            .push(Node::new("a", Shape::Rectangle, "A", rect()).in_container("missing"));
        d.nodes
            .push(Node::new("b", Shape::Rectangle, "B", rect()).in_container("a"));
        d.nodes.push(Node::new(
            "a",
            Shape::Rectangle,
            "dup",
            Rect::new(0.0, 0.0, -1.0, 1.0),
        ));
        d.edges
            .push(Edge::new("e", "a", "nope").with_waypoints(vec![Point::new(f64::INFINITY, 0.0)]));
        d.edges.push(Edge::new("", "a", "b"));
        let errors = d.validate().unwrap_err();
        for expected in [
            ValidationError::DuplicateId("a".into()),
            ValidationError::EmptyId,
            ValidationError::UnknownParent {
                node: "a".into(),
                parent: "missing".into(),
            },
            ValidationError::ParentNotContainer {
                node: "b".into(),
                parent: "a".into(),
            },
            ValidationError::InvalidBounds("a".into()),
            ValidationError::UnknownEndpoint {
                edge: "e".into(),
                node: "nope".into(),
            },
            ValidationError::InvalidWaypoint("e".into()),
        ] {
            assert!(
                errors.contains(&expected),
                "missing {expected:?} in {errors:?}"
            );
        }
    }

    #[test]
    fn detects_parent_cycles() {
        let mut d = Diagram::new(DiagramKind::Flowchart);
        d.nodes
            .push(Node::new("x", Shape::Container, "X", rect()).in_container("y"));
        d.nodes
            .push(Node::new("y", Shape::Container, "Y", rect()).in_container("x"));
        let errors = d.validate().unwrap_err();
        assert!(errors.contains(&ValidationError::ParentCycle("x".into())));
        assert!(errors.contains(&ValidationError::ParentCycle("y".into())));
    }
}
