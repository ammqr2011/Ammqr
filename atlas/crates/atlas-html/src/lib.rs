// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-html`** — Real WHATWG HTML5 State-Machine Parser (`html5ever`) + Arena DOM Tree.
//! - Zero regex parsing! Handles malformed/unclosed HTML5 markup with full tree-builder recovery.
//! - Clean Arena DOM (`NodeId = usize`) supporting live bidirectional mutations (`createElement`,
//!   `appendChild`, `prepend`, `insertBefore`, `removeChild`, `replaceChildren`, `cloneNode`,
//!   `setAttribute`/`removeAttribute`, `classList`, `textContent`, `innerHTML` via real `html5ever`
//!   fragment parser!), plus per-node `dirty` flags for incremental Restyle -> Relayout -> Repaint.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;

use html5ever::interface::{Attribute, ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{LocalName, Namespace, ParseOpts, QualName, namespace_url, ns, parse_document, parse_fragment};

pub type NodeId = usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Document,
    Doctype { name: String },
    Element {
        tag: String,
        attrs: BTreeMap<String, String>,
        /// Live form state (`<input value>`, `<textarea>`, `<input type=checkbox checked>`)
        input_value: Option<String>,
        checked: bool,
    },
    Text(String),
    Comment(String),
}

#[derive(Clone, Debug)]
pub struct DomNode {
    pub id: NodeId,
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub dirty: bool,
}

impl DomNode {
    pub fn tag_name(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { attrs, .. } => attrs.get(&name.to_ascii_lowercase()).map(String::as_str),
            _ => None,
        }
    }

    pub fn id_attr(&self) -> Option<&str> {
        self.attr("id")
    }

    pub fn classes(&self) -> Vec<&str> {
        self.attr("class")
            .map(|c| c.split_whitespace().collect())
            .unwrap_or_default()
    }

    pub fn has_class(&self, cls: &str) -> bool {
        self.attr("class")
            .is_some_and(|c| c.split_whitespace().any(|w| w == cls))
    }

    pub fn is_element(&self) -> bool {
        matches!(self.kind, NodeKind::Element { .. })
    }
}

/// Live Arena DOM Tree with per-node dirty invalidation (`Restyle -> Relayout -> Repaint`).
#[derive(Clone, Debug)]
pub struct Document {
    pub nodes: Vec<DomNode>,
    pub root: NodeId,
    pub quirks_mode: bool,
    pub style_dirty: bool,
    pub layout_dirty: bool,
    pub hovered_node: Option<NodeId>,
    pub focused_node: Option<NodeId>,
    pub active_node: Option<NodeId>,
    pub generation: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new_empty()
    }
}

impl Document {
    pub fn new_empty() -> Self {
        let doc = DomNode {
            id: 0,
            kind: NodeKind::Document,
            parent: None,
            children: Vec::new(),
            dirty: true,
        };
        Self {
            nodes: vec![doc],
            root: 0,
            quirks_mode: false,
            style_dirty: true,
            layout_dirty: true,
            hovered_node: None,
            focused_node: None,
            active_node: None,
            generation: 1,
        }
    }

    /// Parses a full HTML5 byte/UTF-8 document using the real `html5ever` WHATWG state machine!
    pub fn parse_html(html: &str) -> Self {
        let sink = ArenaSink::new();
        let parser = parse_document(sink, ParseOpts::default());
        parser.one(html)
    }

    /// Parses an HTML5 fragment for `element.innerHTML = ...` using `html5ever::parse_fragment`!
    pub fn parse_html_fragment(context_tag: &str, html: &str) -> Self {
        let sink = ArenaSink::new();
        let ctx = QualName::new(None, ns!(html), LocalName::from(context_tag.to_ascii_lowercase()));
        let parser = parse_fragment(sink, ParseOpts::default(), ctx, Vec::new());
        parser.one(html)
    }

    pub fn mark_dirty(&mut self, id: NodeId) {
        if let Some(n) = self.nodes.get_mut(id) {
            n.dirty = true;
        }
        self.style_dirty = true;
        self.layout_dirty = true;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn clear_dirty_flags(&mut self) {
        for n in &mut self.nodes {
            n.dirty = false;
        }
        self.style_dirty = false;
        self.layout_dirty = false;
    }

    pub fn node(&self, id: NodeId) -> Option<&DomNode> {
        self.nodes.get(id)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut DomNode> {
        self.nodes.get_mut(id)
    }

    pub fn create_element(&mut self, tag: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            kind: NodeKind::Element {
                tag: tag.to_ascii_lowercase(),
                attrs: BTreeMap::new(),
                input_value: None,
                checked: false,
            },
            parent: None,
            children: Vec::new(),
            dirty: true,
        });
        id
    }

    pub fn create_text(&mut self, text: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            kind: NodeKind::Text(text.to_string()),
            parent: None,
            children: Vec::new(),
            dirty: true,
        });
        id
    }

    pub fn create_comment(&mut self, text: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            kind: NodeKind::Comment(text.to_string()),
            parent: None,
            children: Vec::new(),
            dirty: true,
        });
        id
    }

    pub fn detach(&mut self, child: NodeId) {
        if let Some(old_parent) = self.nodes.get(child).and_then(|n| n.parent) {
            if let Some(p) = self.nodes.get_mut(old_parent) {
                p.children.retain(|&c| c != child);
            }
            if let Some(c) = self.nodes.get_mut(child) {
                c.parent = None;
            }
            self.mark_dirty(old_parent);
        }
    }

    /// Returns `true` if `ancestor` is equal to `node` or an ancestor of `node`.
    pub fn is_ancestor(&self, ancestor: NodeId, mut node: NodeId) -> bool {
        let mut steps = 0usize;
        let limit = self.nodes.len();
        while steps <= limit {
            if node == ancestor {
                return true;
            }
            let Some(p) = self.nodes.get(node).and_then(|n| n.parent) else {
                return false;
            };
            node = p;
            steps += 1;
        }
        false
    }

    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if parent >= self.nodes.len() || child >= self.nodes.len() || self.is_ancestor(child, parent) {
            return;
        }
        self.detach(child);
        self.nodes[parent].children.push(child);
        self.nodes[child].parent = Some(parent);
        self.mark_dirty(parent);
    }

    pub fn prepend_child(&mut self, parent: NodeId, child: NodeId) {
        if parent >= self.nodes.len() || child >= self.nodes.len() || self.is_ancestor(child, parent) {
            return;
        }
        self.detach(child);
        self.nodes[parent].children.insert(0, child);
        self.nodes[child].parent = Some(parent);
        self.mark_dirty(parent);
    }

    pub fn insert_before(&mut self, parent: NodeId, new_child: NodeId, ref_child: Option<NodeId>) {
        if parent >= self.nodes.len()
            || new_child >= self.nodes.len()
            || self.is_ancestor(new_child, parent)
        {
            return;
        }
        if let Some(rc) = ref_child {
            self.detach(new_child);
            if let Some(pos) = self.nodes[parent].children.iter().position(|&c| c == rc) {
                self.nodes[parent].children.insert(pos, new_child);
                self.nodes[new_child].parent = Some(parent);
                self.mark_dirty(parent);
                return;
            }
        }
        self.append_child(parent, new_child);
    }

    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        if self.nodes.get(child).and_then(|n| n.parent) == Some(parent) {
            self.detach(child);
            return true;
        }
        false
    }

    pub fn replace_children(&mut self, parent: NodeId, new_children: &[NodeId]) {
        let old = self.nodes[parent].children.clone();
        for c in old {
            self.detach(c);
        }
        for &c in new_children {
            self.append_child(parent, c);
        }
        self.mark_dirty(parent);
    }

    pub fn clone_subtree(&mut self, id: NodeId, deep: bool) -> NodeId {
        let Some(orig) = self.nodes.get(id).cloned() else {
            return self.create_text("");
        };
        let new_id = self.nodes.len();
        self.nodes.push(DomNode {
            id: new_id,
            kind: orig.kind,
            parent: None,
            children: Vec::new(),
            dirty: true,
        });
        if deep {
            for child in orig.children {
                let c_clone = self.clone_subtree(child, true);
                self.append_child(new_id, c_clone);
            }
        }
        new_id
    }

    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) {
        let key = name.to_ascii_lowercase();
        if let Some(DomNode {
            kind: NodeKind::Element {
                attrs,
                input_value,
                checked,
                ..
            },
            ..
        }) = self.nodes.get_mut(id)
        {
            if key == "value" {
                *input_value = Some(value.to_string());
            } else if key == "checked" {
                *checked = true;
            }
            attrs.insert(key, value.to_string());
            self.mark_dirty(id);
        }
    }

    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        let key = name.to_ascii_lowercase();
        if let Some(DomNode {
            kind: NodeKind::Element { attrs, checked, .. },
            ..
        }) = self.nodes.get_mut(id)
        {
            if key == "checked" {
                *checked = false;
            }
            attrs.remove(&key);
            self.mark_dirty(id);
        }
    }

    pub fn set_input_value(&mut self, id: NodeId, val: &str) {
        if let Some(DomNode {
            kind: NodeKind::Element { input_value, attrs, .. },
            ..
        }) = self.nodes.get_mut(id)
        {
            *input_value = Some(val.to_string());
            attrs.insert(String::from("value"), val.to_string());
            self.mark_dirty(id);
        }
    }

    pub fn input_value(&self, id: NodeId) -> String {
        match self.nodes.get(id).map(|n| &n.kind) {
            Some(NodeKind::Element {
                input_value, attrs, ..
            }) => input_value
                .clone()
                .or_else(|| attrs.get("value").cloned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn set_text_content(&mut self, id: NodeId, text: &str) {
        if matches!(self.nodes.get(id).map(|n| &n.kind), Some(NodeKind::Text(_))) {
            if let Some(DomNode {
                kind: NodeKind::Text(s),
                ..
            }) = self.nodes.get_mut(id)
            {
                *s = text.to_string();
            }
            self.mark_dirty(id);
            return;
        }
        let old = self.nodes.get(id).map(|n| n.children.clone()).unwrap_or_default();
        for c in old {
            self.detach(c);
        }
        if !text.is_empty() {
            let tid = self.create_text(text);
            self.append_child(id, tid);
        }
        self.mark_dirty(id);
    }

    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.collect_text_rec(id, &mut out);
        out
    }

    fn collect_text_rec(&self, id: NodeId, out: &mut String) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        match &node.kind {
            NodeKind::Text(t) => out.push_str(t),
            NodeKind::Element { .. } | NodeKind::Document => {
                for &c in &node.children {
                    self.collect_text_rec(c, out);
                }
            }
            _ => {}
        }
    }

    /// Sets `element.innerHTML = html` using the REAL `html5ever` fragment parser!
    pub fn set_inner_html(&mut self, id: NodeId, html: &str) {
        let ctx_tag = self
            .nodes
            .get(id)
            .and_then(|n| n.tag_name())
            .unwrap_or("div")
            .to_string();
        let frag = Self::parse_html_fragment(&ctx_tag, html);
        let old = self.nodes.get(id).map(|n| n.children.clone()).unwrap_or_default();
        for c in old {
            self.detach(c);
        }
        // html5ever wraps fragment children under the synthetic <html> root element
        let frag_roots: Vec<NodeId> = if let Some(&html_el) = frag.nodes[frag.root].children.first()
            && frag.nodes[html_el].tag_name() == Some("html")
        {
            frag.nodes[html_el].children.clone()
        } else {
            frag.nodes[frag.root].children.clone()
        };
        for fc in frag_roots {
            let imported = self.import_subtree(&frag, fc);
            self.append_child(id, imported);
        }
        self.mark_dirty(id);
    }

    fn import_subtree(&mut self, other: &Document, oid: NodeId) -> NodeId {
        let orig = &other.nodes[oid];
        let new_id = self.nodes.len();
        self.nodes.push(DomNode {
            id: new_id,
            kind: orig.kind.clone(),
            parent: None,
            children: Vec::new(),
            dirty: true,
        });
        for &ch in &orig.children {
            let cid = self.import_subtree(other, ch);
            self.append_child(new_id, cid);
        }
        new_id
    }

    /// Serializes an element's descendants to HTML (also used for `<svg>` outerHTML -> `resvg`!).
    pub fn serialize_outer_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.serialize_node(id, &mut out);
        out
    }

    pub fn serialize_inner_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        if let Some(n) = self.nodes.get(id) {
            for &c in &n.children {
                self.serialize_node(c, &mut out);
            }
        }
        out
    }

    fn serialize_node(&self, id: NodeId, out: &mut String) {
        let Some(n) = self.nodes.get(id) else {
            return;
        };
        match &n.kind {
            NodeKind::Text(t) => out.push_str(t),
            NodeKind::Element { tag, attrs, .. } => {
                out.push('<');
                out.push_str(tag);
                for (k, v) in attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    for ch in v.chars() {
                        match ch {
                            '"' => out.push_str("&quot;"),
                            '&' => out.push_str("&amp;"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
                let void_el = matches!(
                    tag.as_str(),
                    "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input"
                        | "link" | "meta" | "param" | "source" | "track" | "wbr"
                );
                if !void_el {
                    for &c in &n.children {
                        self.serialize_node(c, out);
                    }
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
            NodeKind::Document => {
                for &c in &n.children {
                    self.serialize_node(c, out);
                }
            }
            _ => {}
        }
    }

    pub fn document_element(&self) -> Option<NodeId> {
        self.find_first_tag(self.root, "html")
    }

    pub fn head(&self) -> Option<NodeId> {
        self.find_first_tag(self.root, "head")
    }

    pub fn body(&self) -> Option<NodeId> {
        self.find_first_tag(self.root, "body")
            .or_else(|| self.document_element())
    }

    pub fn title(&self) -> String {
        if let Some(tid) = self.find_first_tag(self.root, "title") {
            let t = self.text_content(tid).trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
        String::new()
    }

    pub fn find_first_tag(&self, start: NodeId, tag: &str) -> Option<NodeId> {
        let mut stack = vec![start];
        while let Some(id) = stack.pop() {
            if let Some(n) = self.nodes.get(id) {
                if n.tag_name() == Some(tag) {
                    return Some(id);
                }
                for &c in n.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        None
    }

    pub fn get_element_by_id(&self, target_id: &str) -> Option<NodeId> {
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            if let Some(n) = self.nodes.get(id) {
                if n.id_attr() == Some(target_id) {
                    return Some(id);
                }
                for &c in n.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        None
    }

    pub fn get_elements_by_tag_name(&self, start: NodeId, tag: &str) -> Vec<NodeId> {
        let low = tag.to_ascii_lowercase();
        let all = low == "*";
        let mut out = Vec::new();
        let mut stack = Vec::new();
        if let Some(n) = self.nodes.get(start) {
            for &c in n.children.iter().rev() {
                stack.push(c);
            }
        }
        while let Some(id) = stack.pop() {
            if let Some(n) = self.nodes.get(id) {
                if let Some(t) = n.tag_name()
                    && (all || t == low)
                {
                    out.push(id);
                }
                for &c in n.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        out
    }

    pub fn get_elements_by_class_name(&self, start: NodeId, cls_list: &str) -> Vec<NodeId> {
        let needed: Vec<&str> = cls_list.split_whitespace().collect();
        if needed.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut stack = Vec::new();
        if let Some(n) = self.nodes.get(start) {
            for &c in n.children.iter().rev() {
                stack.push(c);
            }
        }
        while let Some(id) = stack.pop() {
            if let Some(n) = self.nodes.get(id) {
                if n.is_element() && needed.iter().all(|c| n.has_class(c)) {
                    out.push(id);
                }
                for &c in n.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        out
    }

    pub fn collect_style_texts(&self) -> Vec<String> {
        self.get_elements_by_tag_name(self.root, "style")
            .into_iter()
            .map(|id| self.text_content(id))
            .collect()
    }

    pub fn collect_stylesheet_hrefs(&self) -> Vec<String> {
        let mut out = Vec::new();
        for id in self.get_elements_by_tag_name(self.root, "link") {
            if let Some(n) = self.nodes.get(id) {
                let rel = n.attr("rel").unwrap_or("").to_ascii_lowercase();
                if rel.split_whitespace().any(|r| r == "stylesheet")
                    && let Some(href) = n.attr("href")
                {
                    out.push(href.to_string());
                }
            }
        }
        out
    }

    pub fn collect_scripts(&self) -> Vec<ScriptTag> {
        let mut out = Vec::new();
        for id in self.get_elements_by_tag_name(self.root, "script") {
            if let Some(n) = self.nodes.get(id) {
                let ty = n.attr("type").unwrap_or("").trim().to_ascii_lowercase();
                if !ty.is_empty()
                    && ty != "text/javascript"
                    && ty != "application/javascript"
                    && ty != "module"
                {
                    continue;
                }
                out.push(ScriptTag {
                    node_id: id,
                    src: n.attr("src").map(String::from),
                    inline_code: self.text_content(id),
                    is_defer: n.attr("defer").is_some(),
                    is_async: n.attr("async").is_some(),
                });
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct ScriptTag {
    pub node_id: NodeId,
    pub src: Option<String>,
    pub inline_code: String,
    pub is_defer: bool,
    pub is_async: bool,
}

// =============================================================================
// REAL `html5ever::TreeSink` IMPLEMENTATION OVER ARENA DOM
// =============================================================================

struct ArenaSink {
    doc: RefCell<Document>,
    qual_names: RefCell<Vec<Option<QualName>>>,
}

impl ArenaSink {
    fn new() -> Self {
        Self {
            doc: RefCell::new(Document::new_empty()),
            qual_names: RefCell::new(vec![None]),
        }
    }
}

#[derive(Debug)]
struct OwnedElemName(QualName);

impl ElemName for OwnedElemName {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

impl TreeSink for ArenaSink {
    type Handle = NodeId;
    type Output = Document;
    type ElemName<'a> = OwnedElemName where Self: 'a;

    fn finish(self) -> Document {
        self.doc.into_inner()
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> NodeId {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> OwnedElemName {
        let qn = self
            .qual_names
            .borrow()
            .get(*target)
            .and_then(|o| o.clone())
            .unwrap_or_else(|| QualName::new(None, ns!(html), LocalName::from("div")));
        OwnedElemName(qn)
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _flags: ElementFlags) -> NodeId {
        let mut d = self.doc.borrow_mut();
        let id = d.create_element(name.local.as_ref());
        for a in attrs {
            d.set_attr(id, a.name.local.as_ref(), &a.value);
        }
        let mut qn = self.qual_names.borrow_mut();
        if qn.len() <= id {
            qn.resize(id + 1, None);
        }
        qn[id] = Some(name);
        id
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        let mut d = self.doc.borrow_mut();
        let id = d.create_comment(&text);
        self.qual_names.borrow_mut().resize(id + 1, None);
        id
    }

    fn create_pi(&self, _target: StrTendril, data: StrTendril) -> NodeId {
        self.create_comment(data)
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        let mut d = self.doc.borrow_mut();
        match child {
            NodeOrText::AppendNode(cid) => d.append_child(*parent, cid),
            NodeOrText::AppendText(txt) => {
                if let Some(&last) = d.nodes[*parent].children.last()
                    && let NodeKind::Text(existing) = &mut d.nodes[last].kind
                {
                    existing.push_str(&txt);
                    return;
                }
                let tid = d.create_text(&txt);
                d.append_child(*parent, tid);
                self.qual_names.borrow_mut().resize(tid + 1, None);
            }
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let has_parent = self.doc.borrow().nodes[*element].parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
        let mut d = self.doc.borrow_mut();
        let id = d.nodes.len();
        d.nodes.push(DomNode {
            id,
            kind: NodeKind::Doctype {
                name: name.to_string(),
            },
            parent: Some(0),
            children: Vec::new(),
            dirty: false,
        });
        d.nodes[0].children.push(id);
        self.qual_names.borrow_mut().resize(id + 1, None);
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        *target
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.doc.borrow_mut().quirks_mode = mode != QuirksMode::NoQuirks;
    }

    fn append_before_sibling(&self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        let mut d = self.doc.borrow_mut();
        let Some(parent) = d.nodes[*sibling].parent else {
            return;
        };
        let cid = match new_node {
            NodeOrText::AppendNode(id) => id,
            NodeOrText::AppendText(txt) => {
                let tid = d.create_text(&txt);
                self.qual_names.borrow_mut().resize(tid + 1, None);
                tid
            }
        };
        d.insert_before(parent, cid, Some(*sibling));
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        let mut d = self.doc.borrow_mut();
        for a in attrs {
            let k = a.name.local.as_ref().to_ascii_lowercase();
            let exists = d.nodes[*target].attr(&k).is_some();
            if !exists {
                d.set_attr(*target, &k, &a.value);
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.doc.borrow_mut().detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let mut d = self.doc.borrow_mut();
        let ch = d.nodes[*node].children.clone();
        for c in ch {
            d.append_child(*new_parent, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html5ever_recovers_malformed_markup_entities_and_inner_html() {
        let broken = "<html><head><title>Atlas &amp; HTML5 &#x2713;</title><style>.x{color:red}</style></head><body><p>Hello <b>world<p>Next <i>para<!-- secret comment --><div id=\"host\"></div><script>const x = 1 < 2;</script></body>";
        let mut doc = Document::parse_html(broken);
        assert_eq!(doc.title(), "Atlas & HTML5 ✓");
        let ps = doc.get_elements_by_tag_name(doc.root, "p");
        assert_eq!(ps.len(), 2, "html5ever auto-closes <p> before next <p>");
        assert_eq!(doc.text_content(ps[0]), "Hello world");
        assert!(!doc.text_content(doc.body().unwrap()).contains("secret comment"));
        assert_eq!(doc.collect_style_texts()[0], ".x{color:red}");
        assert_eq!(doc.collect_scripts()[0].inline_code, "const x = 1 < 2;");

        let host = doc.get_element_by_id("host").unwrap();
        doc.set_inner_html(host, "<span class=\"chip\">One</span><span class=\"chip\">Two</span>");
        let chips = doc.get_elements_by_class_name(host, "chip");
        assert_eq!(chips.len(), 2);
        assert_eq!(doc.text_content(chips[1]), "Two");

        // Regression: ancestor-cycle insertions must be rejected cleanly
        let parent = doc.create_element("div");
        let child = doc.create_element("section");
        let grand = doc.create_element("span");
        doc.append_child(host, parent);
        doc.append_child(parent, child);
        doc.append_child(child, grand);
        // Attempting to attach an ancestor beneath its descendant must be a no-op
        doc.append_child(grand, parent);
        doc.prepend_child(child, parent);
        doc.insert_before(grand, parent, None);
        assert_eq!(doc.nodes[parent].parent, Some(host));
        assert!(!doc.nodes[grand].children.contains(&parent));
        assert!(!doc.nodes[child].children.contains(&parent));
    }
}
