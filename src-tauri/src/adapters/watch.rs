use super::{directory, env, PathBuf};
use std::collections::{BTreeMap, BTreeSet};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
        Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
            FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
            FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
        },
        System::Threading::WaitForSingleObject,
    },
};

// Store each owned kernel handle as an integer so the async scanner can move
// between Tokio threads. Only this owner rearms and closes the notification.
struct Notification(isize);

impl Notification {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut _)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{discover_selected, RolloutCache};
    use crate::models::TaskStatus;

    #[test]
    fn file_change_reaches_discovery_before_the_fallback_scan() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".workbuddy/projects/demo");
        std::fs::create_dir_all(&dir).unwrap();
        let mut watch = Watcher::default();
        watch.register(Some(home.path().to_owned()), None);
        let started = std::time::Instant::now();
        std::fs::write(dir.join("one.jsonl"), b"").unwrap();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(450));
            let changed = watch.changes(true, false);
            if !changed.is_empty() {
                assert_eq!(changed, ["workbuddy"]);
                let found = discover_selected(
                    Some(home.path()),
                    None,
                    &changed,
                    &mut RolloutCache::default(),
                );
                assert_eq!(
                    found.tasks["local-workbuddy-one"].status,
                    TaskStatus::Running
                );
                println!("notification + discovery: {:?}", started.elapsed());
                break;
            }
            assert!(started.elapsed().as_secs() < 3);
        }
        assert!(watch.changes(false, false).is_empty());
        assert!(watch.handles.is_empty());
    }
}

impl Drop for Notification {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.handle());
        }
    }
}

#[derive(Default)]
pub(super) struct Watcher {
    handles: BTreeMap<PathBuf, (&'static str, Notification)>,
}

impl Watcher {
    fn register(&mut self, home: Option<PathBuf>, appdata: Option<PathBuf>) {
        let roots: &[(&str, _, &[&str], bool)] = &[
            ("claude", &home, &[".claude"], false),
            ("claude", &home, &[".claude", "projects"], true),
            ("cursor", &home, &[".cursor", "projects"], true),
            (
                "cursor",
                &appdata,
                &[
                    "Cursor",
                    "User",
                    "globalStorage",
                    "anysphere.cursor-agent-worker",
                ],
                true,
            ),
            ("codex", &home, &[".codex", "sessions"], true),
            ("antigravity", &home, &[".lookit"], false),
            ("workbuddy", &home, &[".workbuddy"], false),
            ("workbuddy", &home, &[".workbuddy", "projects"], true),
        ];
        let mut add = |provider, path: Option<PathBuf>, recursive| {
            let Some(path) = path else { return };
            if self.handles.contains_key(&path) {
                return;
            }
            let flags = FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_DIR_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE
                | FILE_NOTIFY_CHANGE_SIZE;
            if let Ok(handle) = unsafe {
                FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), recursive, flags)
            } {
                self.handles
                    .insert(path, (provider, Notification(handle.0 as isize)));
            }
        };
        for &(provider, root, names, recursive) in roots {
            add(
                provider,
                root.as_deref().and_then(|p| directory(p, names)),
                recursive,
            );
        }
        for folder in ["antigravity", "antigravity-ide", "antigravity-cli"] {
            let root = home
                .as_deref()
                .and_then(|p| directory(p, &[".gemini", folder]));
            for name in ["brain", "conversations"] {
                add(
                    "antigravity",
                    root.as_deref().and_then(|p| directory(p, &[name])),
                    true,
                );
            }
            add("antigravity", root, false);
        }
    }

    pub(super) fn changes(&mut self, enabled: bool, full: bool) -> Vec<&'static str> {
        if !enabled {
            self.handles.clear();
            return Vec::new();
        }
        if full {
            self.register(
                env::var_os("USERPROFILE").map(PathBuf::from),
                env::var_os("APPDATA").map(PathBuf::from),
            );
        }
        let mut changed = BTreeSet::new();
        self.handles.retain(|_, (provider, notification)| unsafe {
            let handle = notification.handle();
            match WaitForSingleObject(handle, 0) {
                WAIT_OBJECT_0 => {
                    changed.insert(*provider);
                    FindNextChangeNotification(handle).is_ok()
                }
                WAIT_FAILED => false,
                _ => true,
            }
        });
        changed.into_iter().collect()
    }
}
