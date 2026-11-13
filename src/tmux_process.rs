//! Inspect only live pane process trees, including children forked by worker
//! threads. No host-wide `ps`, cached identities, or command execution.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read as _,
    path::Path,
    time::Duration,
};

type Entry = (u32, Option<Duration>, String);
const MAX_PROCESSES: usize = 4096;
const MAX_TASKS: usize = 4096;

fn bounded(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= 64 * 1024).then_some(bytes)
}

pub(super) fn load(proc: &Path, roots: &[u32]) -> HashMap<u32, Entry> {
    let ticks = rustix::param::clock_ticks_per_second();
    let uptime = fs::read_to_string(proc.join("uptime"))
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
    let mut pending = roots
        .iter()
        .copied()
        .map(|pid| (pid, None))
        .collect::<Vec<_>>();
    let mut seen = HashSet::new();
    let mut entries = HashMap::new();
    while let Some((pid, expected_parent)) = pending.pop() {
        if pid <= 1 || seen.len() >= MAX_PROCESSES || !seen.insert(pid) {
            continue;
        }
        let directory = proc.join(pid.to_string());
        let Some(stat) = bounded(&directory.join("stat")) else {
            continue;
        };
        let Some((parent, started, threads)) = parse_stat(&stat) else {
            continue;
        };
        if expected_parent.is_some_and(|p| p != parent) {
            continue;
        }
        let elapsed = uptime.and_then(|now| {
            let seconds = started.checked_div(ticks)?;
            let nanos = started
                .checked_rem(ticks)?
                .checked_mul(1_000_000_000)?
                .checked_div(ticks)?;
            now.checked_sub(Duration::from_secs(seconds) + Duration::from_nanos(nanos))
        });
        let command = bounded(&directory.join("cmdline")).map_or_else(String::new, |bytes| {
            let arguments = bytes
                .split(|b| *b == 0)
                .filter(|arg| !arg.is_empty())
                .map(|arg| String::from_utf8_lossy(arg).into_owned())
                .collect::<Vec<_>>();
            shell_words::join(arguments)
        });
        entries.insert(pid, (parent, elapsed, command));
        let tasks = directory.join("task");
        // A process can fork from any thread. Reading only the main thread's
        // children silently misses tools and agents started by Tokio workers.
        let mut task_ids = vec![pid.to_string()];
        if threads > 1
            && let Ok(tasks) = fs::read_dir(&tasks)
        {
            task_ids.extend(
                tasks
                    .take(MAX_TASKS)
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|id| id != &pid.to_string() && id.bytes().all(|b| b.is_ascii_digit())),
            );
        }
        for task in task_ids {
            if let Some(children) = bounded(&tasks.join(task).join("children")) {
                for child in String::from_utf8_lossy(&children)
                    .split_whitespace()
                    .take(MAX_PROCESSES)
                {
                    if pending.len() >= MAX_PROCESSES {
                        break;
                    }
                    if let Ok(child) = child.parse::<u32>() {
                        pending.push((child, Some(pid)));
                    }
                }
            }
        }
    }
    entries
}

fn parse_stat(bytes: &[u8]) -> Option<(u32, u64, u32)> {
    let stat = std::str::from_utf8(bytes).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    let fields = rest.split_whitespace().collect::<Vec<_>>();
    Some((
        fields.get(1)?.parse().ok()?,
        fields.get(19)?.parse().ok()?,
        fields.get(17)?.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(root: &Path, pid: u32, parent: u32, threads: u32, command: &[u8]) {
        let directory = root.join(pid.to_string());
        fs::create_dir_all(directory.join(format!("task/{pid}"))).unwrap();
        let mut fields = vec!["0".to_owned(); 20];
        fields[0] = "S".into();
        fields[1] = parent.to_string();
        fields[17] = threads.to_string();
        fields[19] = "100".into();
        fs::write(
            directory.join("stat"),
            format!("{pid} (name with ) parentheses) {}", fields.join(" ")),
        )
        .unwrap();
        fs::write(directory.join("cmdline"), command).unwrap();
        fs::write(directory.join(format!("task/{pid}/children")), "").unwrap();
    }

    #[test]
    fn includes_worker_thread_children_and_excludes_unrelated_or_reparented_processes() {
        let root =
            std::env::temp_dir().join(format!("atmux-process-tree-{}", crate::machine::now_ms()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("uptime"), "100.0 50.0").unwrap();
        process(&root, 10, 2, 2, b"/bin/sh\0");
        process(&root, 20, 10, 1, b"/path with spaces/codex\0--flag\0");
        process(&root, 30, 2, 1, b"unrelated\0");
        process(&root, 40, 2, 1, b"reparented\0");
        fs::create_dir_all(root.join("10/task/11")).unwrap();
        fs::write(root.join("10/task/11/children"), "20 40 999999").unwrap();
        let entries = load(&root, &[10]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[&20].0, 10);
        assert_eq!(
            shell_words::split(&entries[&20].2).unwrap(),
            ["/path with spaces/codex", "--flag"]
        );
        assert!(entries[&20].1.unwrap().as_secs() >= 90);
        assert!(load(&root, &[]).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn live_tree_contains_current_process_without_scanning_unrelated_pids() {
        let pid = std::process::id();
        let entries = load(Path::new("/proc"), &[pid]);
        assert!(entries.contains_key(&pid));
        assert!(entries[&pid].1.is_some());
        assert!(!entries.contains_key(&1));
    }

    #[test]
    fn live_tree_finds_a_child_forked_by_a_worker_thread() {
        let (ready, pid) = std::sync::mpsc::channel();
        let (done, finish) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut child = std::process::Command::new("sleep")
                .arg("10")
                .spawn()
                .unwrap();
            ready.send(child.id()).unwrap();
            let _ = finish.recv_timeout(Duration::from_secs(5));
            let _ = child.kill();
            let _ = child.wait();
        });
        let child = pid.recv_timeout(Duration::from_secs(5)).unwrap();
        let entries = load(Path::new("/proc"), &[std::process::id()]);
        done.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(
            entries.get(&child).map(|entry| entry.0),
            Some(std::process::id())
        );
    }
}
