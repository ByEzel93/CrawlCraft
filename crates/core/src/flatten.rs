//! Flattening a rendered page: the content of its shadow roots and iframes, written as part of the
//! page's own HTML.
//!
//! Works on the browser's own picture of the page (`DOMSnapshot.captureSnapshot`), so no script runs
//! in the page for it. There the nodes of a shadow root, closed ones too, stand in their host, and
//! what its slots show stands in them.

use std::collections::HashMap;

use serde_json::Value;
use url::Url;

/// Elements whose text HTML keeps as it is.
const RAW_TEXT: &[&str] = &["script", "style", "xmp", "iframe", "noembed", "noframes", "noscript", "plaintext"];

/// Elements that speak for a whole document, so a part of the page that has one isn't read for it:
/// an iframe's `noindex` or `<base>` isn't the page's.
const DOCUMENT_WIDE: &[&str] = &["base", "meta", "title"];

/// One node of a document.
#[derive(Default)]
struct Node {
    /// 1 an element, 3 text (as in the DOM).
    kind: u64,
    /// The tag, in lower case for HTML.
    name: String,
    text: String,
    attrs: Vec<(String, String)>,
    children: Vec<usize>,
    /// It belongs to a shadow root, rather than to the document itself.
    shadow: bool,
    /// The document an iframe shows.
    content: Option<usize>,
}

struct Document {
    url: String,
    base: Option<Url>,
    nodes: Vec<Node>,
}

/// What's left to write.
enum Step {
    /// A node, by its document and place in it.
    Node(usize, usize),
    Text(String),
}

/// The page's HTML with its shadow roots (`shadow`) and the iframes of its own origin (`iframes`)
/// written out in place. `None` when it has none of those, or the snapshot can't be read.
///
/// - A shadow root stands in its host, with what its slots show. A host's child no slot shows is left
///   out: the page doesn't show it either.
/// - An iframe's body follows the `<iframe>` as a `<div>`, its links made absolute. Its head is left
///   out, so its title and directives aren't the page's.
pub fn flatten(snapshot: &Value, shadow: bool, iframes: bool) -> Option<String> {
    let docs = documents(snapshot)?;
    let origin = Url::parse(&docs.first()?.url).ok()?.origin();
    // An iframe without an address of its own (`srcdoc`) has its page's origin.
    let own = |d: &Document| d.url.starts_with("about:") || Url::parse(&d.url).is_ok_and(|u| u.origin() == origin);
    let mut flattened = false;
    let mut out = String::new();
    let root = docs.first()?.nodes.first()?;
    let mut steps: Vec<Step> = root.children.iter().filter(|&&c| node_of(&docs, 0, c).is_some_and(|n| n.kind == 1)).map(|&c| Step::Node(0, c)).collect();
    while let Some(step) = steps.pop() {
        let (d, n) = match step {
            Step::Text(t) => {
                out.push_str(&t);
                continue;
            }
            Step::Node(d, n) => (d, n),
        };
        let Some(node) = node_of(&docs, d, n) else { continue };
        let children =
            |d: usize, n: usize| node_of(&docs, d, n).map(|n| n.children.as_slice()).unwrap_or_default().iter().rev().map(move |&c| Step::Node(d, c));
        // A shadow root's nodes left out, or its slots: only what they hold from outside is written.
        if node.shadow && (!shadow || node.name == "slot") {
            steps.extend(children(d, n));
            continue;
        }
        flattened |= node.shadow;
        if node.kind == 3 {
            escape(&node.text, false, &mut out);
            continue;
        }
        if node.kind != 1 || ((node.shadow || d != 0) && DOCUMENT_WIDE.contains(&node.name.as_str())) || (d != 0 && node.name == "link") {
            continue;
        }
        let base = docs.get(d).and_then(|doc| doc.base.as_ref()).filter(|_| d != 0);
        out.push('<');
        out.push_str(&node.name);
        for (name, value) in &node.attrs {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            escape(&base.map_or_else(|| value.clone(), |b| absolute(name, value, b)), true, &mut out);
            out.push('"');
        }
        out.push('>');
        if crate::dom::VOID.contains(&node.name.as_str()) {
            continue;
        }
        let end = format!("</{}>", node.name);
        if RAW_TEXT.contains(&node.name.as_str()) {
            node.children.iter().for_each(|&c| out.push_str(node_of(&docs, d, c).map_or("", |n| n.text.as_str())));
            out.push_str(&end);
            let body = node.content.filter(|&c| iframes && docs.get(c).is_some_and(&own)).and_then(|c| Some((c, body(docs.get(c)?)?)));
            if let Some((c, body)) = body {
                flattened = true;
                out.push_str("<div>");
                steps.push(Step::Text("</div>".into()));
                steps.extend(children(c, body));
            }
            continue;
        }
        steps.push(Step::Text(end));
        steps.extend(children(d, n));
    }
    flattened.then_some(out)
}

/// The `<body>` of a document.
fn body(doc: &Document) -> Option<usize> {
    let is = |c: usize, name: &str| doc.nodes.get(c).is_some_and(|n| n.name == name);
    let html = doc.nodes.first()?.children.iter().copied().find(|&c| is(c, "html"))?;
    doc.nodes.get(html)?.children.iter().copied().find(|&c| is(c, "body"))
}

/// The node `n` of document `d`, if both are there.
fn node_of(docs: &[Document], d: usize, n: usize) -> Option<&Node> {
    docs.get(d)?.nodes.get(n)
}

/// An iframe's attribute as its page would have to write it: addresses in full.
fn absolute(name: &str, value: &str, base: &Url) -> String {
    let full = |v: &str| base.join(v.trim()).map_or_else(|_| v.to_string(), String::from);
    match name {
        // An empty address stays one, as the reports count them.
        "href" | "src" | "action" | "formaction" | "poster" | "data" if !value.trim().is_empty() => full(value),
        "srcset" => crate::html::srcset_urls(value).iter().map(|u| full(u)).collect::<Vec<_>>().join(", "),
        _ => value.to_string(),
    }
}

/// Writes text as HTML, or as an attribute's value.
fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// Reads the snapshot's documents. Their nodes are parallel lists, and their texts places in one
/// list of strings.
fn documents(snapshot: &Value) -> Option<Vec<Document>> {
    let strings = snapshot["strings"].as_array()?;
    let string = |v: &Value| v.as_u64().and_then(|i| strings.get(i as usize)).and_then(Value::as_str).unwrap_or_default();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut docs = Vec::new();
    for doc in snapshot["documents"].as_array()? {
        let tree = &doc["nodes"];
        let (kinds, values, attrs) = (list(&tree["nodeType"]), list(&tree["nodeValue"]), list(&tree["attributes"]));
        let mut nodes: Vec<Node> = Vec::with_capacity(kinds.len());
        for (i, name) in tree["nodeName"].as_array()?.iter().enumerate() {
            let name = string(name);
            let pairs = attrs.get(i).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            nodes.push(Node {
                kind: kinds.get(i).and_then(Value::as_u64).unwrap_or(0),
                // HTML tags come in capitals, SVG ones as written.
                name: if name.chars().any(|c| c.is_ascii_lowercase()) { name.to_string() } else { name.to_ascii_lowercase() },
                text: values.get(i).map(string).unwrap_or_default().to_string(),
                attrs: pairs.as_chunks::<2>().0.iter().map(|[name, value]| (string(name).to_string(), string(value).to_string())).collect(),
                ..Node::default()
            });
        }
        // Values only some nodes have: the nodes in one list, what they have in the other.
        let some = |v: &Value| list(&v["index"]).iter().filter_map(Value::as_u64).map(|i| i as usize).zip(list(&v["value"])).collect::<HashMap<_, _>>();
        let roots = some(&tree["shadowRootType"]);
        for (i, parent) in tree["parentIndex"].as_array()?.iter().enumerate() {
            // Parents come before their children, so nothing can be inside itself.
            let Some(p) = parent.as_u64().map(|p| p as usize).filter(|&p| p < i && i < nodes.len()) else { continue };
            // `::marker` and the like are drawn by a style.
            let drawn = nodes.get(i).is_some_and(|n| !n.name.starts_with("::"));
            if drawn && let Some(holder) = nodes.get_mut(p) {
                holder.children.push(i);
            }
            if let Some(n) = nodes.get_mut(i) {
                n.shadow = roots.contains_key(&i);
            }
        }
        for (i, shown) in some(&tree["contentDocumentIndex"]) {
            if let (Some(n), Some(shown)) = (nodes.get_mut(i), shown.as_u64()) {
                // As above: an iframe's document comes after the one it's in.
                n.content = Some(shown as usize).filter(|&s| s > docs.len());
            }
        }
        docs.push(Document { url: string(&doc["documentURL"]).to_string(), base: Url::parse(string(&doc["baseURL"])).ok(), nodes });
    }
    Some(docs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Builds a snapshot as Chrome does, from each document's address and nodes: (parent, node),
    /// where a node is `#text ...` or a tag with its attributes, after a `^` inside a shadow root.
    fn snapshot(docs: &[(&str, &[(i64, &str)])], frames: &[(usize, usize, usize)]) -> Value {
        let mut strings: Vec<String> = Vec::new();
        let mut id = |s: &str| {
            strings.push(s.to_string());
            strings.len() - 1
        };
        let mut out = Vec::new();
        for (d, (url, nodes)) in docs.iter().enumerate() {
            let (mut parents, mut kinds, mut names, mut values, mut attrs) = (vec![-1], vec![9], vec![id("#document")], vec![json!(-1)], vec![json!([])]);
            let mut shadow: Vec<(usize, usize)> = Vec::new();
            for (i, (parent, node)) in nodes.iter().enumerate() {
                if node.starts_with('^') {
                    shadow.push((i + 1, id("closed")));
                }
                let node = node.trim_start_matches('^');
                parents.push(*parent);
                if let Some(text) = node.strip_prefix("#text ") {
                    kinds.push(3);
                    names.push(id("#text"));
                    values.push(json!(id(text)));
                    attrs.push(json!([]));
                    continue;
                }
                let mut parts = node.split(' ');
                kinds.push(1);
                names.push(id(parts.next().unwrap_or_default()));
                values.push(json!(-1));
                attrs.push(parts.map(|p| p.split_once('=').unwrap_or((p, ""))).flat_map(|(n, v)| [id(n), id(v)]).collect());
            }
            let (root_at, root_kind): (Vec<_>, Vec<_>) = shadow.into_iter().unzip();
            let (at, shown): (Vec<_>, Vec<_>) = frames.iter().filter(|f| f.0 == d).map(|f| (f.1, f.2)).unzip();
            let url = id(url);
            out.push(json!({ "documentURL": url, "baseURL": url, "nodes": {
                "parentIndex": parents, "nodeType": kinds, "nodeName": names, "nodeValue": values, "attributes": attrs,
                "shadowRootType": { "index": root_at, "value": root_kind }, "contentDocumentIndex": { "index": at, "value": shown } } }));
        }
        json!({ "documents": out, "strings": strings })
    }

    const PAGE: &str = "https://a.test/dir/page";

    #[test]
    fn a_shadow_root_is_written_in_its_host_with_what_its_slots_show() {
        let card = [
            (0, "HTML"),
            (1, "BODY"),
            (2, "MY-CARD class=c"),
            (3, "^H2"),
            (4, "^SLOT name=title"),
            (5, "B slot=title"),
            (6, "#text Tom & <Co>"),
            (3, "^A href=/in?a=1&b=2"),
            (2, "LI"),
            (9, "::marker"),
            (2, "IMG"),
        ];
        let flat = flatten(&snapshot(&[(PAGE, &card)], &[]), true, true).expect("a shadow root");
        assert_eq!(
            flat,
            "<html><body><my-card class=\"c\"><h2><b slot=\"title\">Tom &amp; &lt;Co&gt;</b></h2><a href=\"/in?a=1&amp;b=2\"></a></my-card>\
             <li></li><img></body></html>"
        );
        assert!(flatten(&snapshot(&[(PAGE, &card)], &[]), false, true).is_none(), "nothing to flatten with the switch off");
        // With an iframe to write, the shadow root's own nodes stay out but not what its slots show.
        let mut framed = card.to_vec();
        framed.push((2, "IFRAME"));
        let frames = snapshot(&[(PAGE, &framed), ("about:srcdoc", &[(0, "HTML"), (1, "BODY"), (2, "P")])], &[(0, 12, 1)]);
        let flat = flatten(&frames, false, true).expect("an iframe");
        assert!(flat.contains("<my-card class=\"c\"><b slot=\"title\">") && !flat.contains("/in?") && flat.contains("<div><p></p></div>"), "{flat}");
    }

    #[test]
    fn an_iframe_of_the_same_origin_is_written_after_itself_with_full_addresses() {
        let body = |link: &'static str| vec![(0, "HTML"), (1, "HEAD"), (2, "TITLE"), (3, "#text Inner"), (1, "BODY"), (5, link)];
        let (own, other, srcdoc) = (body("A href=next"), body("A href=theirs"), body("IMG srcset=a.png,b.png"));
        let snap = snapshot(
            &[
                (PAGE, &[(0, "HTML"), (1, "BODY"), (2, "IFRAME src=/f/in"), (2, "IFRAME src=//b.test/"), (2, "IFRAME"), (2, "P")]),
                ("https://a.test/f/in", &own),
                ("https://b.test/", &other),
                ("about:srcdoc", &srcdoc),
            ],
            &[(0, 3, 1), (0, 4, 2), (0, 5, 3)],
        );
        let flat = flatten(&snap, true, true).expect("iframes");
        assert!(flat.contains("<iframe src=\"/f/in\"></iframe><div><a href=\"https://a.test/f/next\"></a></div>"), "{flat}");
        assert!(!flat.contains("theirs") && !flat.contains("Inner"), "another site's page and an iframe's title stay out: {flat}");
        assert!(flat.contains("<img") && flat.ends_with("<p></p></body></html>"), "{flat}");
        assert!(flatten(&snap, true, false).is_none());
    }

    #[test]
    fn directives_inside_a_flattened_part_are_not_the_pages() {
        let frame = [(0, "HTML"), (1, "BODY"), (2, "META name=robots content=noindex"), (2, "BASE href=/b/"), (2, "LINK rel=canonical href=/c"), (2, "P")];
        let page =
            [(0, "HTML"), (1, "HEAD"), (2, "META name=robots content=index"), (1, "BODY"), (4, "X-Y"), (5, "^META name=robots content=none"), (4, "IFRAME")];
        let flat = flatten(&snapshot(&[(PAGE, &page), ("about:srcdoc", &frame)], &[(0, 7, 1)]), true, true).expect("an iframe");
        assert_eq!(flat, "<html><head><meta name=\"robots\" content=\"index\"></head><body><x-y></x-y><iframe></iframe><div><p></p></div></body></html>");
    }

    #[test]
    fn a_very_deep_page_is_written_without_running_out_of_stack() {
        let mut nodes = vec![(0, "HTML"), (1, "BODY"), (2, "X-Y"), (3, "^DIV")];
        nodes.extend((4..100_000).map(|i| (i, "DIV")));
        let flat = flatten(&snapshot(&[(PAGE, &nodes)], &[]), true, true).expect("a shadow root");
        assert_eq!(flat.matches("<div>").count(), flat.matches("</div>").count());
        assert!(flatten(&json!({"documents": [{}], "strings": []}), true, true).is_none(), "not a snapshot");
    }
}
