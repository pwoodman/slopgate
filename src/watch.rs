//! Read-only acceleration. A missed barrier or lost event disables reuse.
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
#[derive(Default)]
struct Events {
    dirty: bool,
    paths: std::collections::BTreeSet<PathBuf>,
    lost: bool,
    marker: Option<PathBuf>,
}
pub struct Monitor {
    _watch: RecommendedWatcher,
    state: Arc<(Mutex<Events>, Condvar)>,
    pub changed: std::collections::BTreeSet<PathBuf>,
}
impl Monitor {
    pub fn start(root: &Path) -> Option<Self> {
        let state = Arc::new((
            Mutex::new(Events {
                dirty: true,
                ..Default::default()
            }),
            Condvar::new(),
        ));
        let events = state.clone();
        let internal = root.join(".slopgate");
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                let (lock, wake) = &*events;
                let mut s = lock.lock().unwrap_or_else(|p| p.into_inner());
                match result {
                    Ok(e) if e.need_rescan() || e.paths.is_empty() => s.lost = true,
                    Ok(e) if !matches!(e.kind, EventKind::Access(_)) => {
                        for path in e.paths {
                            if s.marker.as_ref() == Some(&path) {
                                s.marker = None;
                            } else if !path.starts_with(&internal) {
                                s.dirty = true;
                                if s.paths.len() >= 4096 {
                                    s.lost = true;
                                } else {
                                    s.paths.insert(path);
                                }
                            }
                        }
                    }
                    Err(_) => s.lost = true,
                    _ => return,
                }
                wake.notify_one();
            })
            .ok()?;
        watcher.watch(root, RecursiveMode::Recursive).ok()?;
        Some(Self {
            _watch: watcher,
            state,
            changed: Default::default(),
        })
    }
    pub fn clean(&mut self, root: &Path) -> Option<bool> {
        let (lock, wake) = &*self.state;
        let mut s = lock.lock().ok()?;
        if s.lost {
            return None;
        }
        // An empty queue does not mean that a preceding write or rename
        // has been delivered yet. Establish ordering before every reuse.
        {
            // Register under the same lock as the callback so a fast create cannot race us.
            let marker = tempfile::Builder::new()
                .prefix("navigation-")
                .tempfile_in(crate::util::resolve_inside(root, ".slopgate").ok()?)
                .ok()?;
            s.marker = Some(marker.path().to_owned());
            let (guard, _) = wake
                .wait_timeout_while(s, Duration::from_millis(100), |e| {
                    e.marker.is_some() && !e.lost
                })
                .ok()?;
            s = guard;
            if s.marker.is_some() || s.lost {
                return None;
            }
            if !s.dirty {
                return Some(true);
            }
        }
        s.dirty = false;
        self.changed = std::mem::take(&mut s.paths);
        Some(false)
    }
}
