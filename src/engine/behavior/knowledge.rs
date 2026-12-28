use super::*;

fn redundancy(
    path: &str,
    text: &str,
    language: &str,
    seen: &mut BTreeMap<String, Value>,
    rows: &mut Vec<Value>,
) {
    let Some(tree) = crate::grammar::parse_bounded(language, text, std::time::Instant::now())
        .filter(|t| !t.root_node().has_error())
    else {
        return;
    };
    let mut cur = tree.walk();
    loop {
        let n = cur.node();
        if matches!(
            n.kind(),
            "function_definition" | "function_declaration" | "function_item" | "method_declaration"
        ) {
            if let (Some(name), Some(body)) =
                (n.child_by_field_name("name"), n.child_by_field_name("body"))
            {
                let location = json!({"path":util::redact(path),"line":n.start_position().row+1,"function":util::redact(&text[name.byte_range()])});
                let raw = text[body.byte_range()].trim();
                if raw.len() >= 10 {
                    let key = format!("{language}:{}", sha256_hex(raw.as_bytes()));
                    if let Some(other) = seen.get(&key) {
                        rows.push(
                            json!({"kind":"duplicate_body","source":location,"matches":other}),
                        )
                    } else {
                        seen.insert(key, location.clone());
                    }
                }
                if let Some(ret) = body
                    .named_child(0)
                    .filter(|r| body.named_child_count() == 1 && r.kind() == "return_statement")
                {
                    if let Some(call) = ret
                        .named_child(0)
                        .filter(|c| matches!(c.kind(), "call" | "call_expression"))
                    {
                        if let (Some(params), Some(args), Some(f)) = (
                            n.child_by_field_name("parameters"),
                            call.child_by_field_name("arguments"),
                            call.child_by_field_name("function"),
                        ) {
                            if text[params.byte_range()] == text[args.byte_range()]
                                && f.kind() == "identifier"
                                && text[f.byte_range()] != text[name.byte_range()]
                            {
                                rows.push(json!({"kind":"forwarding_wrapper","source":location,"target":util::redact(&text[f.byte_range()])}));
                            }
                        }
                    }
                }
            }
        }
        if cur.goto_first_child() {
            continue;
        }
        while !cur.goto_next_sibling() {
            if !cur.goto_parent() {
                return;
            }
        }
    }
}

fn plan(e: &Engine, files: &Files, tree: &str, selected: Option<&str>) -> Result<Value> {
    let t = load_task(&e.root)?;
    let file = state(e, "behavior-check")?;
    let mut prior = Value::Null;
    if file.is_file() {
        let v: Value = util::read_json(&file)?;
        if v["task"] == task_fingerprint(&t)? && v["tree"] == tree {
            prior = v
        }
    }
    let changed: BTreeSet<_> = files
        .keys()
        .chain(t.protected.keys())
        .filter(|p| files.get(*p) != t.protected.get(*p))
        .collect();
    let mut impacted = BTreeSet::new();
    let mut failed = vec![];
    for c in &e.policy.capabilities {
        if prior["items"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|v| v["capability"] == c.name && v["status"] != "PASS")
        }) {
            failed.push(c.name.clone());
            impacted.insert(c.name.clone());
        }
        if changed.contains(&c.path) || selected == Some(c.name.as_str()) {
            impacted.insert(c.name.clone());
        }
    }
    for _ in 0..e.policy.capabilities.len() {
        for c in &e.policy.capabilities {
            if c.requires.iter().any(|r| impacted.contains(r)) {
                impacted.insert(c.name.clone());
            }
        }
    }
    failed.sort_by_key(|n| {
        e.policy
            .capabilities
            .iter()
            .find(|c| &c.name == n)
            .map(|c| c.requires.len())
    });
    let mut targets = failed.clone();
    targets.extend(impacted.into_iter().filter(|n| !failed.contains(n)));
    let stalled = prior["attempt"].as_u64().unwrap_or(0) >= 3
        && prior["status"] != "PASS"
        && prior["status"] != "PARTIAL";
    let mut suites = t.required_suites.clone();
    for (path, cmds) in &e.policy.component_suites {
        if changed.iter().any(|p| {
            path == "." || *p == path || p.starts_with(&format!("{}/", path.trim_end_matches('/')))
        }) {
            suites.extend(cmds.clone())
        }
    }
    suites.sort();
    suites.dedup();
    let mut steps = vec![];
    if !e.policy.capabilities.is_empty() {
        steps.push("verify_behavior (no capability)");
    }
    steps.push("run_smart");
    if !e.policy.acceptance_tests.is_empty() {
        steps.push("check_acceptance");
    }
    steps.extend(["verify_slop", "finish_task"]);
    let retry = if stalled || targets.len() == e.policy.capabilities.len() && failed.is_empty() {
        None
    } else {
        targets
            .first()
            .map(|name| json!({"name":"verify_behavior","arguments":{"capability":name}}))
    };
    Ok(
        json!({"status":if stalled{"STOP"}else{"PLAN"},"failed":failed,"targeted":targets,"after_edit":retry,"suites":suites,"independent_suites":e.policy.acceptance_tests.len(),"final":steps,"next":if stalled{"Stop unchanged retries. Inspect the first failing feature or report the blocker."}else{"Repair the first failing behavior, retest affected features and run every required final check."}}),
    )
}

pub(super) fn query(e: &Engine, tool: &str, a: &Value) -> Result<Value> {
    let idx = index::build(&e.root, e.policy.max_file_bytes)?;
    let tree = index::tree_hash(&idx);
    let files = index::file_map(&idx);
    let selected = a["capability"].as_str();
    if tool == "plan_repair" {
        return plan(e, &files, &tree, selected);
    }
    let path = a["path"].as_str();
    if selected.is_some() && path.is_some() {
        return Err(args("Select either path or capability."));
    }
    let path = path.or_else(|| {
        e.policy
            .capabilities
            .iter()
            .find(|c| Some(c.name.as_str()) == selected)
            .map(|c| c.path.as_str())
    });
    let graph = graph_from_index(&e.root, &idx);
    let mut rows = vec![];
    let mut seen = BTreeMap::new();
    let mut limited = false;
    let mut bytes = 0;
    let selected_path = |p: &str| {
        path.is_none_or(|target| {
            p == target || p.starts_with(&format!("{}/", target.trim_end_matches('/')))
        })
    };
    if path.is_some() && !files.keys().any(|p| selected_path(p)) {
        rows.push(json!({"kind":"missing_path","path":util::redact(path.unwrap_or_default())}))
    }
    let mut incoming = dependents(&e.root, &idx);
    for c in &e.policy.capabilities {
        if !selected_path(&c.path) || selected.is_some_and(|v| v != c.name) {
            continue;
        }
        if tool == "audit_scope" {
            if !files.contains_key(&c.path) {
                rows.push(json!({"kind":"missing_implementation","capability":c.name}))
            } else if !idx
                .files
                .iter()
                .find(|f| f.path == c.path)
                .and_then(|f| f.parsed.as_ref())
                .is_some_and(|p| p.symbols.iter().any(|s| s.name == c.function))
            {
                rows.push(
                    json!({"kind":"unresolved_function","capability":c.name,"function":c.function}),
                )
            }
            for dep in &c.requires {
                if e.policy
                    .capabilities
                    .iter()
                    .find(|x| x.name == *dep)
                    .is_none_or(|d| !files.contains_key(&d.path))
                {
                    rows.push(
                        json!({"kind":"missing_dependency","capability":c.name,"dependency":dep}),
                    )
                }
            }
        } else if !matches!(tool, "check_redundancy" | "find_coverage_gaps") {
            rows.push(json!({"capability":c.name,"path":c.path,"function":c.function,"requires":c.requires,"private_cases":c.cases.len(),"present":files.contains_key(&c.path)}));
        }
    }
    for f in idx.files.iter().filter(|f| selected_path(&f.path)) {
        if rows.len() >= 2048 {
            limited = true;
            break;
        }
        let Some(parsed) = &f.parsed else { continue };
        if tool == "check_redundancy" {
            bytes += f.bytes;
            if bytes > 8 * 1024 * 1024 {
                limited = true;
                break;
            }
            let raw = util::read_bytes_limited(
                &util::resolve_inside(&e.root, &f.path)?,
                e.policy.max_file_bytes,
            )?;
            if sha256_hex(&raw) != f.hash {
                return Err(gap("Source changed."));
            }
            if let Ok(text) = std::str::from_utf8(&raw) {
                redundancy(&f.path, text, &f.language, &mut seen, &mut rows)
            }
            continue;
        }
        let callers = incoming.remove(&f.path).unwrap_or_default();
        let deps: Vec<_> = graph
            .outgoing(&f.path)
            .into_iter()
            .filter(|d| matches!(d.kind, graph::EdgeKind::Import | graph::EdgeKind::Test))
            .collect();
        if tool == "audit_scope" {
            for d in &deps {
                if !files.contains_key(&d.to)
                    && (d.evidence.starts_with('.')
                        || parsed.imports.iter().any(|i| {
                            i.path.starts_with('.')
                                && (i.path == d.evidence
                                    || d.to.ends_with(i.path.trim_start_matches(['.', '/'])))
                        }))
                {
                    rows.push(json!({"kind":"unresolved_relative_import","path":util::redact(&f.path),"target":util::redact(&d.to)}))
                }
            }
            for p in callers.iter().filter(|p| !selected_path(p)) {
                rows.push(json!({"kind":"outside_consumer","path":util::redact(p),"uses":util::redact(&f.path)}))
            }
            continue;
        }
        if selected.is_some() || is_test_path(&f.path) {
            continue;
        }
        let tests: Vec<_> = callers
            .iter()
            .filter(|p| is_test_path(p))
            .take(6)
            .map(|p| util::redact(p))
            .collect();
        let refs: Vec<_> = deps.iter().take(8).map(|d| util::redact(&d.to)).collect();
        for symbol in parsed.symbols.iter().filter(|s| {
            s.exported || matches!(s.kind.as_str(), "function" | "fn" | "class" | "method")
        }) {
            if rows.len() >= 2048 {
                limited = true;
                break;
            }
            if e.policy
                .capabilities
                .iter()
                .any(|c| c.path == f.path && c.function == symbol.name)
            {
                continue;
            }
            rows.push(json!({"candidate":util::redact(&symbol.name),"path":util::redact(&f.path),"line":symbol.start_line,"dependencies":refs,"related_tests":tests,"coverage":"UNVERIFIED"}))
        }
    }
    let start = a["start"].as_u64().unwrap_or(1) as usize - 1;
    let total = rows.len();
    let items: Vec<_> = rows.into_iter().skip(start).take(12).collect();
    let mut page = json!({"total":total,"items":items,"limited":limited,"status":if tool=="find_coverage_gaps"{"UNVERIFIED"}else if matches!(tool,"audit_scope"|"check_redundancy")&&total>0{"REVIEW"}else{"ADVISORY"}});
    if start + 12 < total {
        page["next_start"] = json!(start + 13)
    }
    if tool == "export_knowledge" {
        page["tree"] = json!(tree);
        if path.is_none() {
            page["layout"] = crate::project::knowledge(&e.root, &files)
        }
        page["saved"] = json!(".slopgate/knowledge.json");
        util::write_json(&state(e, "knowledge")?, &page)?;
    }
    Ok(page)
}
