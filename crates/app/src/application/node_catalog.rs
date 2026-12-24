//! Stable in-session identity catalog for parsed model nodes.
//!
//! `NodeCatalog` maps every node in a parsed `qmodel`/`umodel` document to a
//! stable `NodeId`. Reconciliation matches nodes between two parsed trees by
//! element identity first (tag + attributes), then by safe structural
//! similarity, so canonical rewrites, field renames, CDATA edits, sibling
//! moves and file reparenting preserve identity while removed nodes lose it and
//! new nodes receive fresh identities.

use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::application::contracts::NodeId;
use crate::application::model_core::ParsedModel;

#[derive(Clone, Debug)]
pub struct NodeCatalog {
    next_id: u64,
    node_ids: Vec<NodeId>,
    index_by_id: HashMap<NodeId, usize>,
}

impl Default for NodeCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeCatalog {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            node_ids: Vec::new(),
            index_by_id: HashMap::new(),
        }
    }

    pub fn fresh(parsed: &ParsedModel, seed: Option<&NodeCatalog>) -> Self {
        let mut catalog = Self {
            next_id: seed.map_or(1, |catalog| catalog.next_id),
            node_ids: Vec::with_capacity(doc_len(parsed)),
            index_by_id: HashMap::new(),
        };
        for index in 0..doc_len(parsed) {
            let id = catalog.alloc_id();
            catalog.node_ids.push(id);
            catalog.index_by_id.insert(id, index);
        }
        catalog
    }

    pub fn empty_preserving_seed(seed: &NodeCatalog) -> Self {
        Self {
            next_id: seed.next_id,
            node_ids: Vec::new(),
            index_by_id: HashMap::new(),
        }
    }

    /// Reconcile `old_catalog` (built for `old_parsed`) with `new_parsed`.
    ///
    /// Existing nodes keep their `NodeId` when matched; nodes that disappeared
    /// are dropped; newly introduced nodes get fresh ids while `next_id` stays
    /// monotonic.
    pub fn reconcile(
        old_parsed: Option<&ParsedModel>,
        old_catalog: Option<&NodeCatalog>,
        new_parsed: &ParsedModel,
    ) -> Self {
        let Some(old_parsed) = old_parsed else {
            return Self::fresh(new_parsed, old_catalog);
        };
        let Some(old_catalog) = old_catalog else {
            return Self::fresh(new_parsed, None);
        };

        let old_len = doc_len(old_parsed);
        let new_len = doc_len(new_parsed);
        if old_catalog.node_ids.len() != old_len
            || node_tag(old_parsed, doc_root(old_parsed)) != node_tag(new_parsed, doc_root(new_parsed))
        {
            return Self::fresh(new_parsed, Some(old_catalog));
        }

        let mut old_to_new: Vec<Option<usize>> = vec![None; old_len];
        let mut new_to_old: Vec<Option<usize>> = vec![None; new_len];
        let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

        let old_root = doc_root(old_parsed);
        let new_root = doc_root(new_parsed);
        old_to_new[old_root] = Some(new_root);
        new_to_old[new_root] = Some(old_root);
        queue.push_back((old_root, new_root));

        while let Some((old_parent, new_parent)) = queue.pop_front() {
            align_children(
                old_parsed,
                new_parsed,
                old_parent,
                new_parent,
                &mut old_to_new,
                &mut new_to_old,
                &mut queue,
            );
        }

        loop {
            let mut matched_any = false;
            let old_remaining: Vec<usize> = (0..old_len)
                .filter(|&index| old_to_new[index].is_none())
                .collect();
            let new_remaining: Vec<usize> = (0..new_len)
                .filter(|&index| new_to_old[index].is_none())
                .collect();
            if old_remaining.is_empty() || new_remaining.is_empty() {
                break;
            }

            // Moved nodes often keep their exact element identity.
            let mut old_by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for &old_node in &old_remaining {
                old_by_key
                    .entry(exact_key(old_parsed, old_node))
                    .or_default()
                    .push(old_node);
            }
            let mut new_by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for &new_node in &new_remaining {
                new_by_key
                    .entry(exact_key(new_parsed, new_node))
                    .or_default()
                    .push(new_node);
            }
            for (key, olds) in &old_by_key {
                let Some(news) = new_by_key.get(key) else {
                    continue;
                };
                for (&old_node, &new_node) in olds.iter().zip(news.iter()) {
                    if old_to_new[old_node].is_none() && new_to_old[new_node].is_none() {
                        old_to_new[old_node] = Some(new_node);
                        new_to_old[new_node] = Some(old_node);
                        queue.push_back((old_node, new_node));
                        matched_any = true;
                    }
                }
            }

            // Move+rename fallback: match by tag and basename identity when the
            // node itself changed parent or path prefix.
            let mut candidates: Vec<(i32, usize, usize)> = Vec::new();
            for &old_node in &old_remaining {
                if old_to_new[old_node].is_some() {
                    continue;
                }
                let old_tag = node_tag(old_parsed, old_node);
                let old_base = basename(old_parsed, old_node);
                for &new_node in &new_remaining {
                    if new_to_old[new_node].is_some() {
                        continue;
                    }
                    if node_tag(new_parsed, new_node) != old_tag {
                        continue;
                    }
                    let new_base = basename(new_parsed, new_node);
                    let base_matches = !old_base.is_empty() && old_base == new_base;
                    if !base_matches {
                        continue;
                    }
                    let score = similarity_score(
                        old_parsed,
                        new_parsed,
                        old_node,
                        new_node,
                        node_children(old_parsed, old_parent_of(old_parsed, old_node)),
                        node_children(new_parsed, old_parent_of(new_parsed, new_node)),
                    ) + 3;
                    if score >= 4 {
                        candidates.push((score, old_node, new_node));
                    }
                }
            }
            candidates.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            for (_, old_node, new_node) in candidates {
                if old_to_new[old_node].is_none() && new_to_old[new_node].is_none() {
                    old_to_new[old_node] = Some(new_node);
                    new_to_old[new_node] = Some(old_node);
                    queue.push_back((old_node, new_node));
                    matched_any = true;
                }
            }

            while let Some((old_parent, new_parent)) = queue.pop_front() {
                align_children(
                    old_parsed,
                    new_parsed,
                    old_parent,
                    new_parent,
                    &mut old_to_new,
                    &mut new_to_old,
                    &mut queue,
                );
            }

            if !matched_any {
                break;
            }
        }

        let mut catalog = Self {
            next_id: old_catalog.next_id,
            node_ids: Vec::with_capacity(new_len),
            index_by_id: HashMap::with_capacity(new_len),
        };
        for new_node in 0..new_len {
            let inherited = new_to_old[new_node]
                .and_then(|old_node| old_catalog.id_at(old_node))
                .filter(|id| !catalog.index_by_id.contains_key(id));
            let id = inherited.unwrap_or_else(|| catalog.alloc_id());
            catalog.node_ids.push(id);
            catalog.index_by_id.insert(id, new_node);
        }
        catalog
    }

    pub fn node_ids(&self) -> &[NodeId] {
        &self.node_ids
    }

    pub fn id_at(&self, index: usize) -> Option<NodeId> {
        self.node_ids.get(index).copied()
    }

    pub fn index_of(&self, id: NodeId) -> Option<usize> {
        self.index_by_id.get(&id).copied()
    }

    pub fn matches_parsed(&self, parsed: &ParsedModel) -> bool {
        self.node_ids.len() == doc_len(parsed)
    }

    fn alloc_id(&mut self) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }
}

fn align_children(
    old_parsed: &ParsedModel,
    new_parsed: &ParsedModel,
    old_parent: usize,
    new_parent: usize,
    old_to_new: &mut [Option<usize>],
    new_to_old: &mut [Option<usize>],
    queue: &mut VecDeque<(usize, usize)>,
) {
    let old_children = node_children(old_parsed, old_parent);
    let new_children = node_children(new_parsed, new_parent);

    let old_available: Vec<usize> = old_children
        .iter()
        .copied()
        .filter(|&child| old_to_new[child].is_none())
        .collect();
    let new_available: Vec<usize> = new_children
        .iter()
        .copied()
        .filter(|&child| new_to_old[child].is_none())
        .collect();
    if old_available.is_empty() || new_available.is_empty() {
        return;
    }

    // Pass A: exact element identity (tag + all attributes, ignoring block
    // contents so CDATA/text edits keep the node identity).
    let mut old_by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &child in &old_available {
        old_by_key
            .entry(exact_key(old_parsed, child))
            .or_default()
            .push(child);
    }
    let mut new_by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &child in &new_available {
        new_by_key
            .entry(exact_key(new_parsed, child))
            .or_default()
            .push(child);
    }
    for (key, olds) in &old_by_key {
        let Some(news) = new_by_key.get(key) else {
            continue;
        };
        for (&old_child, &new_child) in olds.iter().zip(news.iter()) {
            if old_to_new[old_child].is_none() && new_to_old[new_child].is_none() {
                old_to_new[old_child] = Some(new_child);
                new_to_old[new_child] = Some(old_child);
                queue.push_back((old_child, new_child));
            }
        }
    }

    // Pass A2 (UModel only): package/subsystem/component kind conversion keeps
    // identity when the sibling name is unchanged.
    if matches!(old_parsed, ParsedModel::UModel(_))
        && matches!(new_parsed, ParsedModel::UModel(_))
    {
        let old_remaining: Vec<usize> = old_children
            .iter()
            .copied()
            .filter(|&child| old_to_new[child].is_none())
            .collect();
        let new_remaining: Vec<usize> = new_children
            .iter()
            .copied()
            .filter(|&child| new_to_old[child].is_none())
            .collect();
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        for &old_child in &old_remaining {
            for &new_child in &new_remaining {
                if umodel_kind_conversion_match(old_parsed, new_parsed, old_child, new_child) {
                    candidates.push((old_child, new_child));
                }
            }
        }
        candidates.sort_unstable();
        for (old_child, new_child) in candidates {
            if old_to_new[old_child].is_none() && new_to_old[new_child].is_none() {
                old_to_new[old_child] = Some(new_child);
                new_to_old[new_child] = Some(old_child);
                queue.push_back((old_child, new_child));
            }
        }
    }

    // Pass B: rename/attribute-edit fallback among still-unmatched siblings.
    let old_remaining: Vec<usize> = old_children
        .iter()
        .copied()
        .filter(|&child| old_to_new[child].is_none())
        .collect();
    let new_remaining: Vec<usize> = new_children
        .iter()
        .copied()
        .filter(|&child| new_to_old[child].is_none())
        .collect();
    if old_remaining.is_empty() || new_remaining.is_empty() {
        return;
    }

    let mut candidates: Vec<(i32, usize, usize)> = Vec::new();
    for &old_child in &old_remaining {
        for &new_child in &new_remaining {
            if node_tag(old_parsed, old_child) != node_tag(new_parsed, new_child) {
                continue;
            }
            let score = similarity_score(
                old_parsed,
                new_parsed,
                old_child,
                new_child,
                old_children,
                new_children,
            );
            if score >= 3 {
                candidates.push((score, old_child, new_child));
            }
        }
    }
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    for (_, old_child, new_child) in candidates {
        if old_to_new[old_child].is_none() && new_to_old[new_child].is_none() {
            old_to_new[old_child] = Some(new_child);
            new_to_old[new_child] = Some(old_child);
            queue.push_back((old_child, new_child));
        }
    }
}

const UMODEL_KIND_TAGS: [&str; 3] = ["package", "subsystem", "component"];

fn umodel_kind_name<'a>(parsed: &'a ParsedModel, node: usize) -> Option<&'a str> {
    node_attrs(parsed, node)
        .iter()
        .find(|(key, _)| key == "name")
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty())
}

fn umodel_kind_conversion_match(
    old_parsed: &ParsedModel,
    new_parsed: &ParsedModel,
    old_child: usize,
    new_child: usize,
) -> bool {
    let old_tag = node_tag(old_parsed, old_child);
    let new_tag = node_tag(new_parsed, new_child);
    if old_tag == new_tag {
        return false;
    }
    if matches!(
        (old_tag, new_tag),
        ("dependency", "realize") | ("realize", "dependency")
    ) {
        return same_node_attrs(old_parsed, old_child, new_parsed, new_child)
            && children_tags_equal(old_parsed, old_child, new_parsed, new_child);
    }
    if !UMODEL_KIND_TAGS.contains(&old_tag) || !UMODEL_KIND_TAGS.contains(&new_tag) {
        return false;
    }
    matches!(
        (
            umodel_kind_name(old_parsed, old_child),
            umodel_kind_name(new_parsed, new_child)
        ),
        (Some(old_name), Some(new_name)) if old_name == new_name
    )
}

fn same_node_attrs(
    old_parsed: &ParsedModel,
    old_node: usize,
    new_parsed: &ParsedModel,
    new_node: usize,
) -> bool {
    let mut old_attrs: Vec<(String, String)> = node_attrs(old_parsed, old_node).to_vec();
    let mut new_attrs: Vec<(String, String)> = node_attrs(new_parsed, new_node).to_vec();
    old_attrs.sort();
    new_attrs.sort();
    old_attrs == new_attrs
}

const MUTABLE_IDENTITY_ATTRS: &[&str] = &[
    "name", "path", "evt", "trig", "target", "from", "to", "label", "super",
];

fn similarity_score(
    old_parsed: &ParsedModel,
    new_parsed: &ParsedModel,
    old_node: usize,
    new_node: usize,
    old_siblings: &[usize],
    new_siblings: &[usize],
) -> i32 {
    let mut score = 0;

    if constant_attrs_equal(old_parsed, old_node, new_parsed, new_node) {
        score += 4;
    } else {
        score -= 2;
    }
    if children_tags_equal(old_parsed, old_node, new_parsed, new_node) {
        score += 3;
    }
    if block_text(old_parsed, old_node) == block_text(new_parsed, new_node)
        && !block_text(old_parsed, old_node).is_empty()
    {
        score += 1;
    }
    let old_pos = old_siblings.iter().position(|&child| child == old_node);
    let new_pos = new_siblings.iter().position(|&child| child == new_node);
    if old_pos.is_some() && old_pos == new_pos {
        score += 2;
    }
    let old_tag = node_tag(old_parsed, old_node);
    let new_tag = node_tag(new_parsed, new_node);
    let old_ordinal = old_siblings
        .iter()
        .take_while(|&&child| Some(child) != Some(old_node))
        .filter(|&&child| node_tag(old_parsed, child) == old_tag)
        .count();
    let new_ordinal = new_siblings
        .iter()
        .take_while(|&&child| Some(child) != Some(new_node))
        .filter(|&&child| node_tag(new_parsed, child) == new_tag)
        .count();
    if old_ordinal == new_ordinal {
        score += 1;
    }
    score
}

fn constant_attrs_equal(
    old_parsed: &ParsedModel,
    old_node: usize,
    new_parsed: &ParsedModel,
    new_node: usize,
) -> bool {
    fn filtered(parsed: &ParsedModel, node: usize) -> Vec<(String, String)> {
        let mut attrs: Vec<(String, String)> = node_attrs(parsed, node)
            .iter()
            .filter(|(key, _)| !MUTABLE_IDENTITY_ATTRS.contains(&key.as_str()))
            .cloned()
            .collect();
        attrs.sort();
        attrs
    }
    filtered(old_parsed, old_node) == filtered(new_parsed, new_node)
}

fn children_tags_equal(
    old_parsed: &ParsedModel,
    old_node: usize,
    new_parsed: &ParsedModel,
    new_node: usize,
) -> bool {
    let old_tags: Vec<&str> = node_children(old_parsed, old_node)
        .iter()
        .map(|&child| node_tag(old_parsed, child))
        .collect();
    let new_tags: Vec<&str> = node_children(new_parsed, new_node)
        .iter()
        .map(|&child| node_tag(new_parsed, child))
        .collect();
    old_tags == new_tags
}

fn exact_key(parsed: &ParsedModel, node: usize) -> String {
    let mut attrs: Vec<(&str, &str)> = node_attrs(parsed, node)
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    attrs.sort();
    let mut key = node_tag(parsed, node).to_string();
    for (name, value) in attrs {
        key.push('\u{1f}');
        key.push_str(name);
        key.push('=');
        key.push_str(value);
    }
    key
}

fn basename(parsed: &ParsedModel, node: usize) -> String {
    let Some(mut value) = node_attrs(parsed, node)
        .iter()
        .find(|(key, _)| key == "path")
        .map(|(_, value)| value.as_str())
        .or_else(|| {
            node_attrs(parsed, node)
                .iter()
                .find(|(key, _)| key == "name")
                .map(|(_, value)| value.as_str())
        })
    else {
        return String::new();
    };
    value = value.trim_end_matches('/');
    value.rsplit('/').next().unwrap_or("").to_string()
}

fn old_parent_of(parsed: &ParsedModel, node: usize) -> usize {
    node_parent(parsed, node).unwrap_or(doc_root(parsed))
}

fn doc_len(parsed: &ParsedModel) -> usize {
    match parsed {
        ParsedModel::QModel(doc) => doc.nodes.len(),
        ParsedModel::UModel(doc) => doc.nodes.len(),
    }
}

fn doc_root(parsed: &ParsedModel) -> usize {
    match parsed {
        ParsedModel::QModel(doc) => doc.root,
        ParsedModel::UModel(doc) => doc.root,
    }
}

fn node_tag<'a>(parsed: &'a ParsedModel, node: usize) -> &'a str {
    match parsed {
        ParsedModel::QModel(doc) => &doc.nodes[node].tag,
        ParsedModel::UModel(doc) => &doc.nodes[node].tag,
    }
}

fn node_parent(parsed: &ParsedModel, node: usize) -> Option<usize> {
    match parsed {
        ParsedModel::QModel(doc) => doc.nodes[node].parent,
        ParsedModel::UModel(doc) => doc.nodes[node].parent,
    }
}

fn node_children<'a>(parsed: &'a ParsedModel, node: usize) -> &'a [usize] {
    match parsed {
        ParsedModel::QModel(doc) => &doc.nodes[node].children,
        ParsedModel::UModel(doc) => &doc.nodes[node].children,
    }
}

fn node_attrs<'a>(parsed: &'a ParsedModel, node: usize) -> &'a [(String, String)] {
    match parsed {
        ParsedModel::QModel(doc) => &doc.nodes[node].attrs,
        ParsedModel::UModel(doc) => &doc.nodes[node].attrs,
    }
}

fn block_text(parsed: &ParsedModel, node: usize) -> String {
    match parsed {
        ParsedModel::QModel(doc) => doc.nodes[node]
            .lines
            .as_ref()
            .map(|lines| lines.join("\n"))
            .unwrap_or_default(),
        ParsedModel::UModel(doc) => doc.nodes[node]
            .lines
            .as_ref()
            .map(|lines| lines.join("\n"))
            .unwrap_or_default(),
    }
}
