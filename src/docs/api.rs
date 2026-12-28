//! Local OpenAPI summaries and deterministic troubleshooting hints.
use serde_json::Value;

pub(crate) fn troubleshooting(query: &str) -> Option<&'static str> {
    let lower = query.trim().to_ascii_lowercase();
    let mut words = lower.split_whitespace();
    match words.next()? {
        "attributeerror"|"attributeerror:" => Some("Inspect the receiver type at the failing call. Check mapping keys versus object attributes and confirm the installed version exposes that method."),
        "typeerror"|"typeerror:" => Some("Compare positional and keyword arguments with the installed signature. Check decoded values, bytes versus text and missing fields."),
        "keyerror"|"keyerror:" => Some("Compare the documented response shape with the actual top-level keys. Distinguish a missing key, null and an error response."),
        "http"|"http/1.0"|"http/1.1"|"http/2"|"http/3" => match words.next()?.trim_end_matches(':') {
            "400"|"422" => Some("Check required fields, parameter location, types and nullability against the request schema. Read structured validation errors."),
            "401" => Some("Check the authentication scheme, token expiry and target environment. Inspect WWW-Authenticate. Keep credentials out of logs."),
            "403" => Some("Confirm the caller has permission for this resource and environment. Repeating the same request usually cannot change access."),
            "404"|"405" => Some("Check the base URL, API version, path parameters and HTTP method. For 405 inspect Allow."),
            "409"|"412" => Some("Read current resource state and version. Check transition rules and preconditions before attempting another write."),
            "415" => Some("Compare Content-Type and the actual body encoding with the documented request media types."),
            "500" => Some("Record the request ID and time, then check server logs and service status. Verify the outcome before repeating a write."),
            "429"|"502"|"503"|"504" => Some("Check Retry-After when present. Use bounded backoff only for safe retries. For uncertain writes, verify the outcome or documented idempotency first."),
            _ => None,
        },
        _=>None,
    }
}

fn keys(v: &Value) -> String {
    v.as_object()
        .map(|m| m.keys().take(16).cloned().collect::<Vec<_>>().join(","))
        .unwrap_or_default()
}

fn resolve_ref<'a>(doc: &'a Value, mut v: &'a Value) -> Option<&'a Value> {
    let mut visited = std::collections::BTreeSet::new();
    while let Some(reference) = v.get("$ref") {
        let p = reference.as_str()?.strip_prefix('#')?;
        if !p.starts_with('/') || p.len() > 1024 || visited.len() >= 16 || !visited.insert(p) {
            return None;
        }
        v = doc.pointer(p)?;
    }
    Some(v)
}
pub(super) fn operation(text: &str, query: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(text)
        .or_else(|_| serde_yaml_ng::from_str(text))
        .ok()?;

    if !doc["openapi"].as_str()?.starts_with("3.") {
        return None;
    }
    let mut found = None;
    for (path, item) in doc["paths"].as_object()? {
        let Some(item) = resolve_ref(&doc, item) else {
            continue;
        };
        for method in [
            "get", "put", "post", "delete", "options", "head", "patch", "trace",
        ] {
            let Some(op) = resolve_ref(&doc, &item[method]) else {
                continue;
            };
            if !op.is_object() {
                continue;
            }
            let id = op["operationId"].as_str().unwrap_or_default();
            if query != id
                && !query
                    .split_once(' ')
                    .is_some_and(|(verb, p)| verb.eq_ignore_ascii_case(method) && p.trim() == path)
            {
                continue;
            }
            if found.is_some() {
                return None;
            }
            let mut params = std::collections::BTreeMap::new();
            let mut indirect = item.get("$ref").is_some();
            for entry in [&item["parameters"], &op["parameters"]]
                .into_iter()
                .filter_map(Value::as_array)
                .flatten()
            {
                let Some(entry) = resolve_ref(&doc, entry) else {
                    indirect = true;
                    continue;
                };
                if let (Some(name), Some(place)) = (entry["name"].as_str(), entry["in"].as_str()) {
                    params.insert((place, name), entry["required"] == true || place == "path");
                } else {
                    indirect = true;
                }
            }
            let mut summary = format!("{} {} {}", method.to_ascii_uppercase(), path, id);
            if !params.is_empty() {
                summary.push_str(" params ");
                summary.push_str(
                    &params
                        .iter()
                        .take(16)
                        .map(|((place, name), required)| {
                            format!("{place}.{name}{}", if *required { "!" } else { "" })
                        })
                        .collect::<Vec<_>>()
                        .join(","),
                );
                if params.len() > 16 {
                    summary.push_str(",...")
                }
            }
            if let Some(body) = op.get("requestBody") {
                let body = resolve_ref(&doc, body).unwrap_or_else(|| {
                    indirect = true;
                    body
                });
                summary.push_str(if body["required"] == true {
                    " body! "
                } else {
                    " body "
                });
                summary.push_str(&keys(&body["content"]));
                if let Some(schema) = body.pointer("/content/application~1json/schema") {
                    if let Some(shape) = resolve_ref(&doc, schema) {
                        summary.push_str(&format!(" fields {}", keys(&shape["properties"])))
                    } else {
                        indirect = true;
                    }
                }
            }
            summary.push_str(" responses ");
            summary.push_str(&keys(&op["responses"]));
            for (code, v) in op["responses"].as_object().into_iter().flatten().take(16) {
                let Some(response) = resolve_ref(&doc, v) else {
                    indirect = true;
                    continue;
                };
                if let Some(schema) = response.pointer("/content/application~1json/schema") {
                    if let Some(shape) = resolve_ref(&doc, schema) {
                        summary.push_str(&format!(" {code} fields {}", keys(&shape["properties"])))
                    } else {
                        indirect = true;
                    }
                }
            }
            if indirect {
                summary.push_str(" (unresolved references)");
            }
            found = Some(super::util::truncate_budget(&super::util::redact(&summary), 240).0);
        }
    }
    found
}
