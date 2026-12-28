use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::parse::{Import, ParseOut};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Declares,
    Exports,
    Import,
    Call,
    Package,
    Route,
    Schema,
    Generated,
    Data,
    Config,
    Test,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub external: bool,
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub evidence: String,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Graph {
    pub schema: u32,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    #[serde(skip)]
    pub(crate) known: BTreeMap<String, u32>,
    #[serde(skip)]
    pub(crate) aliases: Vec<(String, String)>,
    #[serde(skip)]
    pub(crate) by_file: BTreeMap<String, Option<u32>>,
    #[serde(skip)]
    pub(crate) forward: BTreeMap<u32, Vec<usize>>,
    #[serde(skip)]
    pub(crate) reverse: BTreeMap<u32, Vec<usize>>,
    #[serde(skip)]
    pub(crate) indexed: usize,
}

impl Graph {
    pub fn node(&mut self, id: &str, kind: &str, language: &str, external: bool) {
        if self.known.len() != self.nodes.len() {
            self.known = self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.id.clone(), i as u32))
                .collect();
        }
        if !self.known.contains_key(id) {
            let Ok(index) = u32::try_from(self.nodes.len()) else {
                return;
            };
            self.known.insert(id.into(), index);
            if kind == "file" {
                self.by_file
                    .entry(id.rsplit('/').next().unwrap_or(id).into())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(index));
            }
            self.nodes.push(Node {
                id: id.to_string(),
                kind: kind.into(),
                external,
                language: language.into(),
            });
        }
    }

    pub fn edge(&mut self, from: &str, to: &str, kind: EdgeKind, evidence: &str, confidence: &str) {
        self.node(from, "symbol", "", false);
        let known = self.known.contains_key(to);
        let external = !known && !to.contains('/') && !to.contains("::");
        self.node(
            to,
            if external { "external" } else { "symbol" },
            "",
            external,
        );
        if self.indexed != self.edges.len() {
            self.forward.clear();
            self.reverse.clear();
            for (i, e) in self.edges.iter().enumerate() {
                if let Some(k) = self.known.get(&e.from) {
                    self.forward.entry(*k).or_default().push(i);
                }
                if let Some(k) = self.known.get(&e.to) {
                    self.reverse.entry(*k).or_default().push(i);
                }
            }
            self.indexed = self.edges.len();
        }
        let (Some(&from_id), Some(&to_id)) = (self.known.get(from), self.known.get(to)) else {
            return;
        };
        if !self
            .forward
            .get(&from_id)
            .into_iter()
            .flatten()
            .any(|&i| self.edges[i].to == to && self.edges[i].kind == kind)
        {
            self.forward.entry(from_id).or_default().push(self.indexed);
            self.reverse.entry(to_id).or_default().push(self.indexed);
            self.indexed += 1;
            self.edges.push(Edge {
                from: from.into(),
                to: to.into(),
                kind,
                evidence: evidence.into(),
                confidence: confidence.into(),
            });
        }
    }

    pub fn outgoing(&self, id: &str) -> Vec<&Edge> {
        if self.indexed == self.edges.len() {
            return self
                .known
                .get(id)
                .and_then(|k| self.forward.get(k))
                .into_iter()
                .flatten()
                .map(|&i| &self.edges[i])
                .collect();
        }
        self.edges.iter().filter(|edge| edge.from == id).collect()
    }

    pub fn incoming(&self, id: &str) -> Vec<&Edge> {
        if self.indexed == self.edges.len() {
            return self
                .known
                .get(id)
                .and_then(|k| self.reverse.get(k))
                .into_iter()
                .flatten()
                .map(|&i| &self.edges[i])
                .collect();
        }
        self.edges.iter().filter(|edge| edge.to == id).collect()
    }
}

pub fn add_file(graph: &mut Graph, path: &str, parsed: &ParseOut) {
    graph.node(path, "file", &parsed.language, false);
    for symbol in &parsed.symbols {
        let id = format!("{path}::{}", symbol.name);
        graph.node(&id, &symbol.kind, &parsed.language, false);
        graph.edge(
            path,
            &id,
            EdgeKind::Declares,
            "declares",
            &symbol.confidence,
        );
        if symbol.exported {
            graph.edge(&id, path, EdgeKind::Exports, "export", &symbol.confidence);
        }
    }
    dependencies(graph, path, parsed);
}

pub fn dependencies(graph: &mut Graph, path: &str, parsed: &ParseOut) {
    for import in &parsed.imports {
        link_import(graph, path, &parsed.language, import);
    }
    let link = |graph: &mut Graph, target: String| {
        let name = target.rsplit('/').next().unwrap_or(&target);
        let candidate = if graph.known.contains_key(&target) {
            Some(target)
        } else {
            graph
                .by_file
                .get(name)
                .copied()
                .flatten()
                .and_then(|i| graph.nodes.get(i as usize))
                .map(|n| n.id.clone())
        };
        if let Some(target) = candidate.filter(|t| t != path) {
            graph.edge(path, &target, EdgeKind::Test, "test-file", "medium");
        }
    };
    if let Some(name) = path
        .rsplit('/')
        .next()
        .and_then(|s| s.strip_prefix("test_"))
        .filter(|s| s.ends_with(".py"))
    {
        link(graph, name.into());
    }
    for (pattern, ext) in [
        ("_test.py", ".py"),
        ("Test.java", ".java"),
        ("Tests.cs", ".cs"),
        ("_spec.rb", ".rb"),
        ("Test.php", ".php"),
        ("_test.exs", ".ex"),
        (".test.tsx", ".tsx"),
        (".spec.tsx", ".tsx"),
        (".test.jsx", ".jsx"),
        (".spec.jsx", ".jsx"),
        ("_test.go", ".go"),
        ("_test.rs", ".rs"),
        (".test.ts", ".ts"),
        (".spec.ts", ".ts"),
        (".test.js", ".js"),
        (".spec.js", ".js"),
    ] {
        if let Some(base) = path.strip_suffix(pattern) {
            let target = format!("{base}{ext}");
            link(graph, target);
        }
    }
    if path.ends_with(".sql") || path.contains("migration") {
        graph.edge(path, "schema", EdgeKind::Schema, "sql", "medium");
    }
    if path.ends_with("openapi.json") || path.ends_with(".proto") || path.ends_with(".graphql") {
        graph.edge(path, "contract", EdgeKind::Schema, "contract", "high");
    }
    if path.contains("generated/") {
        graph.edge(path, "generated", EdgeKind::Generated, "marker", "medium");
    }
    if path.ends_with(".toml") || path.ends_with(".yaml") || path.ends_with(".yml") {
        graph.edge(path, "config", EdgeKind::Config, "config-file", "medium");
    }
}

pub(crate) fn configure(graph: &mut Graph, root: &std::path::Path) {
    let Ok(path) = crate::util::resolve_inside(root, "tsconfig.json") else {
        return;
    };
    let Ok(data) = crate::util::read_bytes_limited(&path, 262144) else {
        return;
    };
    let Ok(Some(cfg)) =
        jsonc_parser::parse_to_serde_value(&String::from_utf8_lossy(&data), &Default::default())
    else {
        return;
    };
    let opts = &cfg["compilerOptions"];
    let base = opts["baseUrl"].as_str().unwrap_or(".");
    for (pattern, targets) in opts["paths"].as_object().into_iter().flatten().take(128) {
        for t in targets
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str())
            .take(8)
        {
            graph.aliases.push((pattern.clone(), format!("{base}/{t}")));
        }
    }
    graph
        .aliases
        .sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    if opts["baseUrl"].is_string() {
        graph.aliases.push(("*".into(), format!("{base}/*")));
    }
}
pub(crate) fn resolve_target(
    graph: &Graph,
    path: &str,
    language: &str,
    raw: &str,
) -> (String, bool) {
    let fallback = normalize_import(path, raw);
    if graph.known.contains_key(&fallback) {
        return (fallback, true);
    }
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut candidates = Vec::new();
    let mut relative = false;
    if matches!(language, "typescript" | "javascript" | "tsx") && !raw.starts_with('.') {
        for (p, t) in &graph.aliases {
            let value = if let Some((left, right)) = p.split_once('*') {
                let Some(mid) = raw.strip_prefix(left).and_then(|v| v.strip_suffix(right)) else {
                    continue;
                };
                t.replace('*', mid)
            } else if p == raw {
                t.clone()
            } else {
                continue;
            };
            let (resolved, ok) =
                resolve_target(graph, "root.ts", "typescript", &format!("./{value}"));
            if ok && graph.known.contains_key(&resolved) {
                return (resolved, true);
            }
        }
    }
    if matches!(language, "typescript" | "javascript" | "tsx") && raw.starts_with('.') {
        relative = true;
        let mut parts: Vec<_> = dir.split('/').filter(|s| !s.is_empty()).collect();
        for segment in raw.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return (fallback, false);
                    }
                }
                value => parts.push(value),
            }
        }
        let target = parts.join("/");
        candidates.push(target.clone());
        let base = target.strip_suffix(".js").unwrap_or(&target);
        for ext in ["ts", "tsx", "js", "jsx", "mts", "mjs", "json"] {
            candidates.push(format!("{base}.{ext}"));
            candidates.push(format!("{base}/index.{ext}"));
        }
    } else if language == "python" {
        let name = raw
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches(',');
        let dots = name.chars().take_while(|c| *c == '.').count();
        relative = dots > 0;
        let module = name[dots..].replace('.', "/");
        let mut base: Vec<_> = dir.split('/').filter(|s| !s.is_empty()).collect();
        for _ in 1..dots {
            if base.pop().is_none() {
                return (fallback, false);
            }
        }
        let local = format!("{}/{}", base.join("/"), module)
            .trim_start_matches('/')
            .to_string();
        let roots = if relative {
            vec![local]
        } else {
            vec![module.clone(), format!("src/{module}"), local]
        };
        for key in roots {
            candidates.push(format!("{key}.py"));
            candidates.push(format!("{key}/__init__.py"));
        }
    } else if language == "rust" && raw.starts_with("crate::") {
        relative = true;
        let prefix = path.split_once("src/").map_or("", |(p, _)| p);
        let mut parts: Vec<_> = raw
            .trim_start_matches("crate::")
            .split("::")
            .take(24)
            .collect();
        while !parts.is_empty() {
            let base = format!("{prefix}src/{}", parts.join("/"));
            candidates.push(format!("{base}.rs"));
            candidates.push(format!("{base}/mod.rs"));
            parts.pop();
        }
    }
    if let Some(hit) = candidates.into_iter().find(|c| graph.known.contains_key(c)) {
        return (hit, true);
    }
    (fallback, !relative)
}

fn link_import(graph: &mut Graph, path: &str, language: &str, import: &Import) {
    let (target, resolved) = resolve_target(graph, path, language, &import.path);
    let confidence = if import.dynamic || !resolved {
        "low"
    } else {
        "high"
    };
    graph.edge(path, &target, EdgeKind::Import, &import.path, confidence);
    if resolved && (import.kind == "reexport" || path.ends_with("__init__.py")) {
        graph.edge(path, &target, EdgeKind::Exports, "re-export", confidence);
    }
    let from_pkg = package_of(path);
    let to_pkg = package_of(&target);
    if from_pkg != to_pkg
        && (path.starts_with("services/")
            || path.starts_with("pkg/")
            || path.starts_with("packages/")
            || path.contains("/pkg/")
            || path.contains("/services/"))
    {
        graph.edge(
            &from_pkg,
            &to_pkg,
            EdgeKind::Package,
            "cross-package",
            confidence,
        );
    }
}

pub fn package_of(path: &str) -> String {
    for marker in ["pkg/", "packages/", "crates/", "services/"] {
        if let Some(idx) = path.find(marker) {
            let rest = &path[idx + marker.len()..];
            let name = rest.split('/').next().unwrap_or(rest);
            return format!("{marker}{name}");
        }
    }
    path.split('/').next().unwrap_or(path).to_string()
}

fn normalize_import(from: &str, raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == ';');
    if let Some(rel) = cleaned.strip_prefix("./") {
        let dir = from.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        if dir.is_empty() {
            rel.to_string()
        } else {
            format!("{dir}/{rel}")
        }
    } else {
        cleaned.to_string()
    }
}

pub fn cycles(graph: &Graph) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    let mut active = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    let mut todo = Vec::new();
    // A heap-backed stack keeps deep generated import chains off the server thread stack.
    for node in &graph.nodes {
        if graph.indexed == graph.edges.len()
            && !graph
                .known
                .get(&node.id)
                .is_some_and(|k| graph.forward.contains_key(k))
        {
            continue;
        }
        todo.push((node.id.as_str(), false));
        while let Some((id, leaving)) = todo.pop() {
            if leaving {
                active.remove(id);
                visited.insert(id);
                stack.pop();
            } else if let Some(&pos) = active.get(id) {
                let mut cycle: Vec<String> = stack[pos..]
                    .iter()
                    .map(|s: &&str| (*s).to_string())
                    .collect();
                cycle.push(id.to_owned());
                found.push(cycle);
            } else if !visited.contains(id) {
                active.insert(id, stack.len());
                stack.push(id);
                todo.push((id, true));
                for edge in graph
                    .outgoing(id)
                    .into_iter()
                    .rev()
                    .filter(|e| !is_containment(e))
                {
                    todo.push((edge.to.as_str(), false));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[derive(Debug, Clone, Serialize)]
pub struct ImpactHit {
    pub node: String,
    pub direction: String,
    pub depth: u32,
    pub via: Vec<String>,
    pub confidence: String,
}

pub fn traverse(
    graph: &Graph,
    seeds: &[String],
    direction: &str,
    max_depth: u32,
) -> Vec<ImpactHit> {
    let mut hits = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    for seed in seeds {
        queue.push_back((seed.clone(), 0u32, Vec::<String>::new(), "high".to_string()));
    }
    while let Some((node, depth, via, confidence)) = queue.pop_front() {
        if !seen.insert(format!("{direction}:{node}")) {
            continue;
        }
        if depth > 0 {
            hits.push(ImpactHit {
                node: node.clone(),
                direction: direction.into(),
                depth,
                via: via.clone(),
                confidence: confidence.clone(),
            });
        }
        if depth == max_depth {
            continue;
        }
        let edges: Vec<&Edge> = if direction == "forward" {
            graph.outgoing(&node)
        } else {
            graph.incoming(&node)
        };
        for edge in edges {
            let next = if direction == "forward" {
                edge.to.clone()
            } else {
                edge.from.clone()
            };
            let mut path = via.clone();
            path.push(format!("{}->{}", edge.from, edge.to));
            let next_conf = if edge.confidence == "low" || confidence == "low" {
                "low".into()
            } else {
                edge.confidence.clone()
            };
            queue.push_back((next, depth + 1, path, next_conf));
        }
    }
    hits
}

pub fn diff(before: &Graph, after: &Graph) -> BTreeMap<String, Vec<String>> {
    let old_nodes: BTreeSet<_> = before.nodes.iter().map(|node| node.id.clone()).collect();
    let new_nodes: BTreeSet<_> = after.nodes.iter().map(|node| node.id.clone()).collect();
    let old_edges: BTreeSet<_> = before.edges.iter().map(edge_key).collect();
    let new_edges: BTreeSet<_> = after.edges.iter().map(edge_key).collect();
    let mut out = BTreeMap::new();
    out.insert(
        "removed_nodes".into(),
        old_nodes.difference(&new_nodes).cloned().collect(),
    );
    out.insert(
        "added_nodes".into(),
        new_nodes.difference(&old_nodes).cloned().collect(),
    );
    out.insert(
        "removed_edges".into(),
        old_edges.difference(&new_edges).cloned().collect(),
    );
    out.insert(
        "added_edges".into(),
        new_edges.difference(&old_edges).cloned().collect(),
    );
    out
}

fn is_containment(edge: &Edge) -> bool {
    matches!(edge.kind, EdgeKind::Declares | EdgeKind::Exports)
}

fn edge_key(edge: &Edge) -> String {
    format!("{}|{}|{}", edge.from, edge_kind_name(edge.kind), edge.to)
}

pub fn edge_kind_name(kind: EdgeKind) -> &'static str {
    match kind {
        EdgeKind::Declares => "declares",
        EdgeKind::Exports => "exports",
        EdgeKind::Import => "import",
        EdgeKind::Call => "call",
        EdgeKind::Package => "package",
        EdgeKind::Route => "route",
        EdgeKind::Schema => "schema",
        EdgeKind::Generated => "generated",
        EdgeKind::Data => "data",
        EdgeKind::Config => "config",
        EdgeKind::Test => "test",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain() -> Graph {
        let mut graph = Graph {
            schema: 1,
            ..Graph::default()
        };
        graph.edge("a", "b", EdgeKind::Import, "a->b", "high");
        graph.edge("b", "c", EdgeKind::Call, "b->c", "high");
        graph
    }

    #[test]
    fn chain_diamond_cycle_and_unrelated() {
        let graph = chain();
        let reverse = traverse(&graph, &["c".into()], "reverse", 5);
        assert!(reverse.iter().any(|hit| hit.node == "b"));
        assert!(reverse.iter().any(|hit| hit.node == "a"));
        let forward = traverse(&graph, &["a".into()], "forward", 5);
        assert!(forward.iter().any(|hit| hit.node == "c" && hit.depth == 2));

        let mut diamond = Graph {
            schema: 1,
            ..Graph::default()
        };
        diamond.edge("a", "b", EdgeKind::Import, "", "high");
        diamond.edge("a", "c", EdgeKind::Import, "", "high");
        diamond.edge("b", "d", EdgeKind::Call, "", "high");
        diamond.edge("c", "d", EdgeKind::Call, "", "high");
        let hits = traverse(&diamond, &["d".into()], "reverse", 5);
        assert!(hits.iter().any(|hit| hit.node == "b"));
        assert!(hits.iter().any(|hit| hit.node == "c"));
        assert!(hits.iter().any(|hit| hit.node == "a"));

        let mut cyclic = Graph {
            schema: 1,
            ..Graph::default()
        };
        cyclic.edge("a", "b", EdgeKind::Import, "", "high");
        cyclic.edge("b", "a", EdgeKind::Import, "", "high");
        assert!(!cycles(&cyclic).is_empty());

        let parsed = crate::parse::extract(
            std::path::Path::new("src/lib.rs"),
            "pub fn ready() -> i32 { 2 }\n",
        );
        let mut declared = Graph {
            schema: 1,
            ..Graph::default()
        };
        add_file(&mut declared, "src/lib.rs", &parsed);
        assert!(cycles(&declared).is_empty());
        assert!(reverse.iter().all(|hit| hit.node != "zzz"));
    }

    #[test]
    fn resolves_local_files_without_test_self_cycles() {
        let mut graph = Graph::default();
        for file in [
            "src/ui/index.ts",
            "src/util.ts",
            "tests/test_core.py",
            "src/pkg/core.py",
            "src/ui/index.test.ts",
        ] {
            graph.node(file, "file", "", false);
        }
        assert_eq!(
            resolve_target(&graph, "src/ui/index.ts", "typescript", "../util.js"),
            ("src/util.ts".into(), true)
        );
        assert_eq!(
            resolve_target(&graph, "tests/test_core.py", "python", "pkg.core"),
            ("src/pkg/core.py".into(), true)
        );
        assert!(!resolve_target(&graph, "src/ui/index.ts", "typescript", "./missing").1);
        add_file(
            &mut graph,
            "src/ui/index.test.ts",
            &crate::parse::extract(std::path::Path::new("index.test.ts"), ""),
        );
        assert!(cycles(&graph).is_empty());
        assert_eq!(graph.incoming("src/ui/index.ts")[0].kind, EdgeKind::Test);
    }

    #[test]
    fn deep_dependency_chain_reports_only_the_actual_loop() {
        let mut graph = Graph::default();
        for i in 0..15000 {
            graph.edge(
                &i.to_string(),
                &(i + 1).to_string(),
                EdgeKind::Import,
                "import",
                "high",
            );
        }
        graph.edge("15000", "14999", EdgeKind::Import, "import", "high");
        assert_eq!(cycles(&graph), vec![vec!["14999", "15000", "14999"]]);
    }

    #[test]
    fn removed_export_and_dynamic_import_confidence() {
        let mut before = Graph {
            schema: 1,
            ..Graph::default()
        };
        before.edge("pkg/api", "OldName", EdgeKind::Exports, "export", "high");
        let mut after = Graph {
            schema: 1,
            ..Graph::default()
        };
        after.edge("pkg/api", "NewName", EdgeKind::Exports, "export", "high");
        let delta = diff(&before, &after);
        assert!(delta["removed_nodes"].iter().any(|node| node == "OldName"));
        assert!(delta["added_nodes"].iter().any(|node| node == "NewName"));

        let mut dynamic = Graph {
            schema: 1,
            ..Graph::default()
        };
        dynamic.edge("app.ts", "./plugin.js", EdgeKind::Import, "import()", "low");
        let hits = traverse(&dynamic, &["app.ts".into()], "forward", 2);
        assert!(hits.iter().any(|hit| hit.confidence == "low"));
    }
}
