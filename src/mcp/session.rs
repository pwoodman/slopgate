use super::*;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{mpsc, MutexGuard},
    time::Instant,
};
pub(super) type SendMsg = Arc<dyn Fn(Value) + Send + Sync>;
pub(super) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
struct Context {
    cancel: Arc<AtomicBool>,
    send: SendMsg,
    token: Value,
    step: u64,
    logging: bool,
}
thread_local! {static CURRENT:std::cell::RefCell<Option<Context>>=const{std::cell::RefCell::new(None)};}
pub(crate) fn cancellation() -> Option<Arc<AtomicBool>> {
    CURRENT.with_borrow(|c| c.as_ref().map(|c| c.cancel.clone()))
}
pub(crate) fn progress(message: &str) {
    CURRENT.with_borrow_mut(|slot| {
        let Some(c) = slot else { return };
        if c.cancel.load(Ordering::Acquire) {
            return;
        }
        c.step += 1;
        if c.token.is_number() || c.token.is_string() {
            (c.send)(json!({
                "jsonrpc":"2.0", "method":"notifications/progress",
                "params":{"progressToken":c.token, "progress":c.step, "message":message}
            }));
        }
        if c.logging {
            (c.send)(json!({
                "jsonrpc":"2.0", "method":"notifications/message",
                "params":{"level":"info", "logger":"slopgate", "data":{"step":c.step, "message":message}}
            }));
        }
    });
}
struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        CURRENT.set(None);
    }
}
type Job = Box<dyn FnOnce() + Send>;
pub(super) struct Pools {
    fast: mpsc::SyncSender<Job>,
    read: mpsc::SyncSender<Job>,
    write: mpsc::SyncSender<Job>,
    workers: Vec<std::thread::JoinHandle<()>>,
}
impl Pools {
    pub fn new() -> Self {
        let mut workers = vec![];
        let mut pool = |n| {
            let (tx, rx) = mpsc::sync_channel::<Job>(16);
            let rx = Arc::new(Mutex::new(rx));
            for _ in 0..n {
                let r = rx.clone();
                workers.push(std::thread::spawn(move || loop {
                    let job = lock_or_recover(&r).recv();
                    match job {
                        Ok(work) => work(),
                        Err(_) => break,
                    }
                }));
            }
            tx
        };
        Self {
            fast: pool(2),
            read: pool(3),
            write: pool(1),
            workers,
        }
    }
    fn finish(self) {
        drop((self.fast, self.read, self.write));
        for worker in self.workers {
            let _ = worker.join();
        }
    }
}
#[derive(Default)]
struct State {
    view: Presentation,
    ready: bool,
    retries: RetryFeedback,
    subscriptions: BTreeSet<String>,
    logging: bool,
    pending: HashMap<String, Arc<AtomicBool>>,
}
pub(super) struct Session {
    engine: Engine,
    state: Mutex<State>,
    metrics: Mutex<Option<metrics::Recorder>>,
}
struct Pending(Arc<Session>, String);
impl Drop for Pending {
    fn drop(&mut self) {
        lock_or_recover(&self.0.state).pending.remove(&self.1);
    }
}
pub(super) fn capabilities() -> Value {
    json!({"tools":{"listChanged":!repair_profile()},"resources":{"subscribe":true},"prompts":{},"logging":{}})
}
impl Session {
    pub fn new(engine: Engine) -> Arc<Self> {
        Arc::new(Self {
            metrics: Mutex::new(metrics::Recorder::open(&engine.root)),
            engine,
            state: Default::default(),
        })
    }
    pub fn accept(self: &Arc<Self>, msg: Value, pools: &Pools, send: SendMsg) {
        let method = msg["method"].as_str().unwrap_or_default();
        let id = msg["id"].clone();
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        if msg["jsonrpc"] != "2.0" || method.is_empty() || !params.is_object() {
            send(rpc_error(id, -32600, "invalid request", json!({})));
            return;
        }
        let mut state = lock_or_recover(&self.state);
        if method.starts_with("notifications/") {
            match method {
                "notifications/cancelled" => {
                    if let Some(flag) = state.pending.get(&params["requestId"].to_string()) {
                        flag.store(true, Ordering::Release);
                    }
                }
                "notifications/initialized" => state.ready = state.view.protocol.is_some(),
                _ => {}
            }
            return;
        }
        if msg.get("id").is_none() {
            return;
        }
        if !(id.is_string() || id.is_u64() || id.is_i64()) {
            send(rpc_error(
                Value::Null,
                -32600,
                "invalid request id",
                json!({}),
            ));
            return;
        }
        if state.pending.contains_key(&id.to_string()) {
            send(rpc_error(
                id,
                -32600,
                "duplicate active request id",
                json!({}),
            ));
            return;
        }
        let modern = protocol_version(&params);
        if method == "initialize" {
            if !state.pending.is_empty() {
                send(rpc_error(id, -32600, "requests still active", json!({})));
                return;
            }
            *state = State::default();
            *lock_or_recover(&self.engine.edit_keys) = EditKeys::default();
            let requested = params["protocolVersion"].as_str().unwrap_or(VERSIONS[0]);
            let version = VERSIONS
                .iter()
                .copied()
                .find(|v| *v == requested)
                .unwrap_or(VERSIONS[0]);
            let mut view = Presentation::detect(&params["clientInfo"]).resolve();
            view.protocol = Some(version);
            view.fallback = version != requested;
            if let Some(model) = params["model"].as_str() {
                view.model_hint = model.to_owned();
            }
            let detection = json!({
                "harness":view.harness_type,
                "model":crate::engine::clip(&crate::util::redact(&view.model_hint),128),
                "capabilities":{"text_only":view.text_only,"compact_mode":view.compact,"structured_output":!view.text_only}
            });
            state.view = view;
            drop(state);
            send(
                json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":version,"serverInfo":{"name":"slopgate","version":env!("CARGO_PKG_VERSION"),"title":"SlopGate"},"capabilities":capabilities(),"instructions":instructions(&self.engine),"client_detection":detection}}),
            );
            return;
        }
        if modern.as_deref().is_some_and(|v| !VERSIONS.contains(&v))
            || (state.view.protocol.is_none()
                && modern.is_none()
                && !matches!(method, "ping" | "server/discover"))
        {
            send(rpc_error(
                id,
                -32022,
                "Unsupported protocol version",
                json!({"supported":VERSIONS,"requested":modern}),
            ));
            return;
        }
        if modern.is_none() && !state.ready && !matches!(method, "ping" | "server/discover") {
            send(rpc_error(
                id,
                -32600,
                "initialize is not complete",
                json!({}),
            ));
            return;
        }
        if matches!(
            method,
            "logging/setLevel" | "resources/subscribe" | "resources/unsubscribe"
        ) {
            if method == "logging/setLevel" {
                state.logging = match params["level"].as_str() {
                    Some("info" | "debug") => true,
                    Some("notice" | "warning" | "error" | "critical" | "alert" | "emergency") => {
                        false
                    }
                    _ => {
                        send(rpc_error(id, -32602, "invalid level", json!({})));
                        return;
                    }
                };
            } else {
                let uri = params["uri"].as_str().unwrap_or_default();
                if !super::resources::known(uri)
                    || state.subscriptions.len() >= 128 && method == "resources/subscribe"
                {
                    send(rpc_error(
                        id,
                        -32602,
                        "invalid resource or subscription limit",
                        json!({}),
                    ));
                    return;
                }
                if method == "resources/subscribe" {
                    state.subscriptions.insert(uri.into());
                } else {
                    state.subscriptions.remove(uri);
                }
            }
            drop(state);
            send(json!({"jsonrpc":"2.0","id":id,"result":{}}));
            return;
        }
        let mut view = state.view.clone();
        if view.protocol.is_none() {
            let mut request =
                Presentation::detect(&params["_meta"]["io.modelcontextprotocol/clientInfo"])
                    .resolve();
            request.extra = view.extra;
            request.protocol = VERSIONS
                .iter()
                .copied()
                .find(|v| Some(*v) == modern.as_deref());
            view = request;
        }
        let flag = Arc::new(AtomicBool::new(false));
        state.pending.insert(id.to_string(), flag.clone());
        let guard = Pending(self.clone(), id.to_string());
        let context = Context {
            cancel: flag.clone(),
            send: send.clone(),
            token: params["_meta"]["progressToken"].clone(),
            step: 0,
            logging: state.logging,
        };
        drop(state);
        let name = canonical(params["name"].as_str().unwrap_or(""));
        let queue = match method {
            "tools/call" if name == "read_log" => &pools.fast,
            "tools/call" if readonly(name) => &pools.read,
            "tools/call" => &pools.write,
            "resources/read" if params["uri"] == "slopgate://repo/map" => &pools.read,
            _ => &pools.fast,
        };
        let method = method.to_owned();
        let session = self.clone();
        let reply = send.clone();
        let rpc = id.clone();
        let work = move || {
            let pending = guard;
            if flag.load(Ordering::Acquire) {
                return;
            }
            CURRENT.set(Some(context));
            let _reset = Reset;
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let start = Instant::now();
                let mut facts = Value::Null;
                let tracked = lock_or_recover(&session.metrics).is_some();
                let name = canonical(params["name"].as_str().unwrap_or(""));
                if method == "tools/call" {
                    progress(&format!("Starting {name}"));
                }
                let outcome = dispatch_tracked(
                    &session.engine, &method, &params, view.clone(), tracked.then_some(&mut facts)
                );
                let mut result = match outcome {
                    Ok(v) => v,
                    Err(e) => {
                        let code = match e.code {
                            "args" => -32602,
                            "method" => -32601,
                            "resource" => -32002,
                            _ => -32603,
                        };
                        return rpc_error(rpc.clone(), code, &e.message, json!({"slopgate":e.code}));
                    }
                };
                if modern.is_some() || method == "server/discover" {
                    if let Some(o) = result.as_object_mut() {
                        o.entry("resultType").or_insert(json!("complete"));
                        o.entry("_meta").or_insert(json!({
                            "io.modelcontextprotocol/serverInfo":{"name":"slopgate","version":env!("CARGO_PKG_VERSION")}
                        }));
                    }
                }
                if method == "tools/call" {
                    let target = params["arguments"]["target"].as_str().unwrap_or_default();
                    let expose = name == "probe" && params["arguments"]["kind"] == "specialist"
                        && result["isError"] == false
                        && (view.compact || crate::engine::behavior::is_tool(target) || minimal())
                        && definitions().iter().any(|d| d["name"] == target);
                    let (changed, subs) = {
                        let mut state = lock_or_recover(&session.state);
                        state.retries.observe(&params, &mut result);
                        (expose && state.view.extra.insert(target.into()), state.subscriptions.clone())
                    };
                    if let Some(log) = lock_or_recover(&session.metrics).as_mut() {
                        log.record(&view, &params, &result, facts, start.elapsed());
                    }
                    if changed {
                        reply(json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"}));
                    }
                    if !readonly(name) && result["isError"] == false {
                        for uri in subs {
                            if resources::affected(&uri, name, &params["arguments"]) {
                                reply(json!({
                                    "jsonrpc":"2.0","method":"notifications/resources/updated",
                                    "params":{"uri":uri}
                                }));
                            }
                        }
                    }
                    progress(if result["isError"] == true { "Tool failed" } else { "Tool completed" });
                }
                json!({"jsonrpc":"2.0","id":rpc,"result":result})
            })).unwrap_or_else(|_| rpc_error(rpc, -32603, "request failed internally", json!({})));
            drop(pending);
            if !flag.load(Ordering::Acquire) {
                reply(response);
            }
        };
        if queue.try_send(Box::new(work)).is_err() {
            send(rpc_error(id, -32000, "server busy, retry later", json!({})));
        }
    }
}
pub fn serve(root: PathBuf) -> i32 {
    let engine = match Engine::open(root) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("slopgate: {e}");
            return 3;
        }
    };
    let session = Session::new(engine);
    let pools = Pools::new();
    let send: SendMsg = Arc::new(|v| {
        let _ = write_msg(&mut io::stdout().lock(), &v);
    });
    let mut reader = io::stdin().lock();
    const LIMIT: u64 = 2_500_000;
    loop {
        let mut bytes = Vec::new();
        let Ok(n) = reader
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut bytes)
        else {
            break;
        };
        if n == 0 {
            break;
        }
        if n as u64 > LIMIT {
            if bytes.last() != Some(&b'\n') && reader.skip_until(b'\n').is_err() {
                break;
            }
            send(rpc_error(
                Value::Null,
                -32600,
                "request too large",
                json!({}),
            ));
            continue;
        }
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice(&bytes) {
            Ok(msg) => session.accept(msg, &pools, send.clone()),
            Err(_) => send(rpc_error(Value::Null, -32700, "parse error", json!({}))),
        }
    }
    pools.finish();
    0
}
