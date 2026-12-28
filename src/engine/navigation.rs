//! Advisory, read-only navigation over the existing repository snapshot.
use super::*;

fn normalized(path: &str) -> String {
    path.split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .collect::<Vec<_>>()
        .join("/")
}

impl Engine {
    pub(crate) fn search_symbols(
        &self,
        query: &str,
        subdir: Option<&str>,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<Value> {
        let query = query.trim();
        if query.is_empty() || query.chars().any(char::is_control) {
            return Err(SgError::fail(
                "args",
                "Supply a nonempty declaration name or fragment.",
            ));
        }
        // Search has never issued unbound legacy cursors.
        if cursor.is_some_and(|c| !c.starts_with("v2:")) {
            return Err(SgError::fail(
                "stale_cursor",
                "Restart the search without a cursor.",
            ));
        }
        let directory = subdir.unwrap_or("");
        if directory.starts_with(['/', '\\']) || directory.split(['/', '\\']).any(|s| s == "..") {
            return Err(SgError::fail(
                "args",
                "Use a project-relative subdirectory.",
            ));
        }
        let mut directory = normalized(directory);
        if !directory.is_empty() {
            directory.push('/');
        }
        let nav = self.navigation()?;
        let (prefix, start) = page_cursor(
            &nav.index,
            &format!("symbols:{query:?}:{directory:?}"),
            cursor,
        )?;
        let folded = query.to_ascii_lowercase();
        let mut groups = [vec![], vec![], vec![], vec![]];
        let mut total = 0usize;
        // Count every match but retain only as far as this page could reach in each rank.
        let through = start.saturating_add(limit as usize);
        for file in &nav.index.files {
            if !file.path.starts_with(&directory) {
                continue;
            }
            let Some(parsed) = &file.parsed else { continue };
            for symbol in &parsed.symbols {
                let rank = if symbol.name == query {
                    0
                } else if symbol.name.eq_ignore_ascii_case(query) {
                    1
                } else {
                    match symbol.name.to_ascii_lowercase().find(&folded) {
                        Some(0) => 2,
                        Some(_) => 3,
                        None => continue,
                    }
                };
                total += 1;
                if groups[rank].len() < through {
                    groups[rank].push((file, symbol));
                }
            }
        }
        let start = start.min(total);
        let mut lines = Vec::new();
        let mut remaining = 3800usize;
        for (file, symbol) in groups
            .into_iter()
            .flatten()
            .skip(start)
            .take(limit as usize)
        {
            let row = json!({
                "path":file.path, "language":file.language, "symbol":clip(&util::redact(&symbol.name),128),
                "kind":symbol.kind, "start":symbol.start_line, "end":symbol.end_line,
                "confidence":symbol.confidence
            });
            let size = row.to_string().len() + 1;
            if size > remaining && !lines.is_empty() {
                break;
            }
            remaining = remaining.saturating_sub(size);
            lines.push(row);
        }
        let end = start + lines.len();
        Ok(
            json!({"lines":lines, "total_matches":total, "remaining_matches":total-end,
            "next_cursor":(end<total).then(||format!("{prefix}{end}")),
            "omitted":nav.index.omitted, "gate_evidence":false,
            "next":"Static declarations only. Use inspect with path, start and end for source and edit hash."}),
        )
    }

    /// Prefer direct imports, then filename-based test links. Only return indexed sources.
    pub(crate) fn caller_candidates(
        &self,
        path: &str,
        also: &[String],
    ) -> Result<Vec<(String, &'static str)>> {
        let nav = self.navigation()?;
        let graph = nav
            .graph
            .get_or_init(|| graph_from_index(&self.root, &nav.index));
        let target = normalized(path);
        if nav
            .index
            .files
            .binary_search_by(|file| file.path.cmp(&target))
            .is_err()
        {
            return Err(SgError::fail("args", "Discovery needs an indexed target. Check path spelling and case or supply also without discover."));
        }
        let mut excluded = BTreeSet::from([target.clone()]);
        excluded.extend(also.iter().map(|p| normalized(p)));
        let mut sources = BTreeMap::new();
        for edge in graph.incoming(&target) {
            let rank = match edge.kind {
                graph::EdgeKind::Import if edge.confidence == "high" => 0,
                graph::EdgeKind::Import => 1,
                graph::EdgeKind::Test => 2,
                _ => continue,
            };
            if excluded.contains(&edge.from)
                || crate::repair::language(&edge.from).is_none()
                || cfg!(windows) && excluded.iter().any(|p| p.eq_ignore_ascii_case(&edge.from))
            {
                continue;
            }
            let best = sources.entry(&edge.from).or_insert(rank);
            *best = rank.min(*best);
        }
        let mut candidates: Vec<_> = sources.into_iter().collect();
        candidates.sort_unstable_by_key(|&(path, rank)| (rank, !is_test_path(path), path));
        Ok(candidates
            .into_iter()
            .map(|(path, rank)| {
                (
                    path.clone(),
                    ["import", "possible_import", "test_filename"][rank],
                )
            })
            .collect())
    }
}
