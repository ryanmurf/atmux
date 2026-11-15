//! Demand-driven, read-only Kubernetes inspection on a machine's owning node.
//! No credentials, raw pod specs, shell commands or API URLs cross federation.
use std::{
    collections::BTreeMap,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const CACHE_TTL: Duration = Duration::from_secs(15);
const MAX_PODS: usize = 500;
const MAX_CONTAINERS: usize = 32;
const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_LOG_BYTES: usize = 32 * 1024;

/// Operator-owned configuration. Never populated from an HTTP request.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct KubernetesConfig {
    pub enabled: bool,
    /// Executable and fixed arguments, e.g. `["/snap/bin/microk8s", "kubectl"]`.
    pub command: Vec<String>,
    pub context: Option<String>,
    /// Kubernetes node name, which need not equal the atmux machine id.
    pub node_name: Option<String>,
}

impl Default for KubernetesConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            command: vec!["kubectl".to_owned()],
            context: None,
            node_name: None,
        }
    }
}

impl KubernetesConfig {
    /// # Errors
    /// Rejects empty/oversized commands and invalid node or context settings.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.command.is_empty()
                && self.command.len() <= 16
                && self
                    .command
                    .iter()
                    .all(|v| !v.is_empty() && v.len() <= 1024 && !v.contains('\0')),
            "kubernetes.command must contain an executable and at most 15 fixed arguments"
        );
        if let Some(node) = &self.node_name {
            ensure!(valid_name(node, 253), "invalid kubernetes.node_name");
        }
        if let Some(context) = &self.context {
            ensure!(
                !context.is_empty()
                    && context.len() <= 253
                    && !context.chars().any(char::is_control),
                "invalid kubernetes.context"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[allow(clippy::struct_excessive_bools)] // Independent availability, freshness, metrics and pagination flags.
pub struct KubernetesSnapshot {
    pub enabled: bool,
    pub node: String,
    pub observed_at_ms: Option<u64>,
    pub stale: bool,
    pub note: Option<String>,
    pub metrics_available: bool,
    pub truncated: bool,
    pub pods: Vec<Pod>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pod {
    pub uid: String,
    pub namespace: String,
    pub name: String,
    pub phase: String,
    pub status: String,
    pub healthy: bool,
    pub ready: usize,
    pub total: usize,
    pub restarts: u64,
    pub created_at: String,
    pub owner: Option<String>,
    pub message: Option<String>,
    pub cpu_millicores: Option<f64>,
    pub memory_bytes: Option<f64>,
    pub containers: Vec<Container>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Container {
    pub name: String,
    pub image: String,
    pub init: bool,
    pub ready: bool,
    pub status: String,
    pub restarts: u64,
    pub message: Option<String>,
    pub cpu_millicores: Option<f64>,
    pub memory_bytes: Option<f64>,
    pub request_cpu_millicores: Option<f64>,
    pub request_memory_bytes: Option<f64>,
    pub limit_cpu_millicores: Option<f64>,
    pub limit_memory_bytes: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LogQuery {
    pub namespace: String,
    pub pod: String,
    pub container: String,
    /// Bind the request to the pod the user actually inspected.
    pub uid: String,
}

impl LogQuery {
    /// # Errors
    /// Rejects identifiers that cannot safely name Kubernetes resources.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            valid_name(&self.namespace, 63)
                && valid_name(&self.pod, 253)
                && valid_name(&self.container, 63)
                && !self.uid.is_empty()
                && self.uid.len() <= 128
                && self
                    .uid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "invalid Kubernetes log target"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PodLog {
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Default)]
struct Cache {
    checked_at: Option<Instant>,
    snapshot: KubernetesSnapshot,
}

/// A single bounded cache per owner, shared across all browsers. The lock lives
/// inside the blocking task so cancelling an HTTP read cannot start a second scan.
#[derive(Clone, Debug)]
pub(crate) struct KubernetesReader {
    cache: Arc<tokio::sync::Mutex<Cache>>,
    logs: Arc<tokio::sync::Semaphore>,
}

impl Default for KubernetesReader {
    fn default() -> Self {
        Self {
            cache: Arc::default(),
            logs: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }
}

impl KubernetesReader {
    pub(crate) async fn snapshot(
        &self,
        config: KubernetesConfig,
        local_id: String,
    ) -> Result<KubernetesSnapshot> {
        let mut cache = Arc::clone(&self.cache).lock_owned().await;
        if cache.checked_at.is_some_and(|at| at.elapsed() < CACHE_TTL) {
            return Ok(cache.snapshot.clone());
        }
        tokio::task::spawn_blocking(move || {
            let node = config.node_name.as_deref().unwrap_or(&local_id);
            if !config.enabled {
                return Ok(KubernetesSnapshot {
                    node: node.to_owned(),
                    ..KubernetesSnapshot::default()
                });
            }
            match collect(&config, node) {
                Ok(snapshot) => cache.snapshot = snapshot,
                Err(error) => {
                    cache.snapshot.enabled = true;
                    node.clone_into(&mut cache.snapshot.node);
                    cache.snapshot.stale = true;
                    cache.snapshot.note = Some(error.to_string());
                }
            }
            cache.checked_at = Some(Instant::now());
            Ok(cache.snapshot.clone())
        })
        .await?
    }

    pub(crate) async fn logs(
        &self,
        config: KubernetesConfig,
        local_id: String,
        query: LogQuery,
    ) -> Result<PodLog> {
        query
            .validate()
            .map_err(|error| crate::control::bad_request(error.to_string()))?;
        ensure!(
            config.enabled,
            "Kubernetes inspection is disabled on this machine"
        );
        // Never queue unbounded log helper work behind a flood of readers.
        let permit = Arc::clone(&self.logs).try_acquire_owned().map_err(|_| {
            crate::control::conflict("A log read is already in progress. Try again.")
        })?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let node = config.node_name.as_deref().unwrap_or(&local_id);
            let path = format!("/api/v1/namespaces/{}/pods/{}", query.namespace, query.pod);
            let pod: Value = serde_json::from_slice(&raw(&config, &path, MAX_JSON_BYTES, 4)?.0)
                .map_err(|_| anyhow::anyhow!("Kubernetes returned an invalid pod document"))?;
            if text(&pod, "/spec/nodeName") != node || text(&pod, "/metadata/uid") != query.uid {
                return Err(crate::control::conflict("This pod changed or belongs to another node. Refresh the workload list."));
            }
            let found = ["containers", "initContainers"].iter().any(|key| {
                pod["spec"][key].as_array().is_some_and(|items| items.iter().any(|c| c["name"].as_str() == Some(&query.container)))
            });
            ensure!(found, "The selected container is no longer present");
            let path = format!("{path}/log?container={}&tailLines=100&limitBytes={MAX_LOG_BYTES}&timestamps=true&follow=false", query.container);
            let (bytes, truncated) = raw(&config, &path, MAX_LOG_BYTES, 4)?;
            // Log reads have no UID precondition. Discard bytes if a same-name
            // replacement happened during the read, including a move to another node.
            let verify_path = format!("/api/v1/namespaces/{}/pods/{}", query.namespace, query.pod);
            let current: Value = serde_json::from_slice(&raw(&config, &verify_path, MAX_JSON_BYTES, 4)?.0)
                .map_err(|_| anyhow::anyhow!("Kubernetes returned an invalid pod document"))?;
            if text(&current,"/metadata/uid") != query.uid || text(&current,"/spec/nodeName") != node {
                return Err(crate::control::conflict("This pod changed during the log read. Refresh the workload list."));
            }
            Ok(PodLog { truncated: truncated || bytes.len() >= MAX_LOG_BYTES, text: String::from_utf8_lossy(&bytes).into_owned() })
        }).await?
    }
}

fn raw(
    config: &KubernetesConfig,
    path: &str,
    limit: usize,
    seconds: u64,
) -> Result<(Vec<u8>, bool)> {
    let mut command = Command::new(&config.command[0]);
    command.args(&config.command[1..]);
    if let Some(context) = &config.context {
        command.arg(format!("--context={context}"));
    }
    command
        .args([
            format!("--request-timeout={seconds}s"),
            "get".to_owned(),
            format!("--raw={path}"),
        ])
        .stdin(Stdio::null());
    let output = crate::child::output_within(&mut command, Duration::from_secs(seconds + 1), limit)
        .map_err(|_| anyhow::anyhow!("Kubernetes could not be reached. Check this machine's configured command and credentials."))?;
    // Never reflect stderr: auth plugins can include tokens, kubeconfig paths or URLs.
    ensure!(
        output.status.success(),
        "Kubernetes read failed. Check access and read permissions on this machine."
    );
    Ok((output.stdout, output.truncated))
}

fn collect(config: &KubernetesConfig, node: &str) -> Result<KubernetesSnapshot> {
    ensure!(
        valid_name(node, 253),
        "Set kubernetes.node_name to this machine's Kubernetes node name"
    );
    let path = format!("/api/v1/pods?fieldSelector=spec.nodeName%3D{node}&limit={MAX_PODS}");
    let (bytes, truncated) = raw(config, &path, MAX_JSON_BYTES, 4)?;
    ensure!(
        !truncated,
        "Kubernetes pod response exceeded the size limit"
    );
    let data: Value = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("Kubernetes returned an invalid pod list"))?;
    let items = data["items"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Kubernetes returned an invalid pod list"))?;
    let mut snapshot = KubernetesSnapshot {
        enabled: true,
        node: node.to_owned(),
        observed_at_ms: Some(crate::machine::now_ms()),
        truncated: !text(&data, "/metadata/continue").is_empty() || items.len() > MAX_PODS,
        ..KubernetesSnapshot::default()
    };
    for value in items
        .iter()
        .take(MAX_PODS)
        .filter(|p| text(p, "/spec/nodeName") == node)
    {
        snapshot.pods.push(parse_pod(value));
    }
    if let Ok((bytes, false)) = raw(
        config,
        "/apis/metrics.k8s.io/v1beta1/pods",
        MAX_JSON_BYTES,
        4,
    ) && let Ok(metrics) = serde_json::from_slice::<Value>(&bytes)
        && let Some(items) = metrics["items"].as_array()
    {
        apply_metrics(&mut snapshot.pods, items);
        snapshot.metrics_available = true;
    }
    if !snapshot.metrics_available {
        snapshot.note = Some(
            "Pod CPU and memory are unavailable. Workload status is still current.".to_owned(),
        );
    }
    // Keep the projected document within the existing 1 MiB federation bound.
    while serde_json::to_vec(&snapshot)?.len() > 768 * 1024 {
        snapshot.pods.pop();
        snapshot.truncated = true;
    }
    Ok(snapshot)
}

#[allow(clippy::too_many_lines)] // One bounded projection ties pod/container health to the displayed fields.
fn parse_pod(value: &Value) -> Pod {
    let mut containers = Vec::new();
    for (spec_key, status_key, init) in [
        ("containers", "containerStatuses", false),
        ("initContainers", "initContainerStatuses", true),
    ] {
        if let Some(specs) = value["spec"][spec_key].as_array() {
            for spec in specs
                .iter()
                .take(MAX_CONTAINERS.saturating_sub(containers.len()))
            {
                let name = text(spec, "/name");
                let status = value["status"][status_key]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|s| text(s, "/name") == name))
                    .unwrap_or(&Value::Null);
                let state = &status["state"];
                let (state_name, message) = container_state(state);
                containers.push(Container {
                    name,
                    image: text(spec, "/image"),
                    init,
                    ready: status["ready"].as_bool().unwrap_or(false),
                    status: state_name,
                    restarts: status["restartCount"].as_u64().unwrap_or(0),
                    message,
                    cpu_millicores: None,
                    memory_bytes: None,
                    request_cpu_millicores: quantity(spec.pointer("/resources/requests/cpu"), true),
                    request_memory_bytes: quantity(
                        spec.pointer("/resources/requests/memory"),
                        false,
                    ),
                    limit_cpu_millicores: quantity(spec.pointer("/resources/limits/cpu"), true),
                    limit_memory_bytes: quantity(spec.pointer("/resources/limits/memory"), false),
                });
            }
        }
    }
    let phase = text(value, "/status/phase");
    let ready = containers.iter().filter(|c| !c.init && c.ready).count();
    let total = containers.iter().filter(|c| !c.init).count();
    let ready_condition = value["status"]["conditions"]
        .as_array()
        .and_then(|items| items.iter().find(|c| c["type"] == "Ready"))
        .is_none_or(|condition| condition["status"] == "True");
    let failing = containers
        .iter()
        .filter(|c| c.status != "Running" && !(c.init && c.status == "Completed"))
        .min_by_key(|c| {
            if c.status == "Completed" {
                3
            } else if c.status == "Pending" {
                2
            } else {
                i32::from(!c.init)
            }
        });
    let status = if !text(value, "/metadata/deletionTimestamp").is_empty() {
        "Terminating".to_owned()
    } else if phase == "Succeeded" {
        "Completed".to_owned()
    } else if phase == "Failed" && !text(value, "/status/reason").is_empty() {
        text(value, "/status/reason")
    } else if let Some(container) = failing {
        if container.status == "Completed" && phase != "Succeeded" {
            phase.clone()
        } else {
            container.status.clone()
        }
    } else if phase == "Running" && (ready < total || !ready_condition) {
        "Not ready".to_owned()
    } else {
        phase.clone()
    };
    let message = failing
        .and_then(|c| c.message.clone())
        .or_else(|| {
            let message = text(value, "/status/message");
            (!message.is_empty()).then_some(message)
        })
        .or_else(|| {
            value["status"]["conditions"]
                .as_array()?
                .iter()
                .find(|c| c["status"] == "False")
                .map(|c| text(c, "/message"))
                .filter(|s| !s.is_empty())
        });
    let owner = value["metadata"]["ownerReferences"]
        .as_array()
        .and_then(|owners| owners.iter().find(|o| o["controller"] == true))
        .map(|o| format!("{} / {}", text(o, "/kind"), text(o, "/name")));
    Pod {
        uid: text(value, "/metadata/uid"),
        namespace: text(value, "/metadata/namespace"),
        name: text(value, "/metadata/name"),
        healthy: (phase == "Succeeded" && status == "Completed")
            || (phase == "Running"
                && status == "Running"
                && ready == total
                && total > 0
                && ready_condition),
        phase,
        status,
        ready,
        total,
        restarts: containers.iter().map(|c| c.restarts).sum(),
        created_at: text(value, "/metadata/creationTimestamp"),
        owner,
        message,
        cpu_millicores: None,
        memory_bytes: None,
        containers,
    }
}

fn container_state(state: &Value) -> (String, Option<String>) {
    for key in ["waiting", "terminated"] {
        if state[key].is_object() {
            let reason = text(&state[key], "/reason");
            let message = text(&state[key], "/message");
            return (
                if reason.is_empty() {
                    key.to_owned()
                } else {
                    reason
                },
                (!message.is_empty()).then_some(message),
            );
        }
    }
    (
        if state["running"].is_object() {
            "Running"
        } else {
            "Pending"
        }
        .to_owned(),
        None,
    )
}

fn apply_metrics(pods: &mut [Pod], metrics: &[Value]) {
    let lookup = metrics
        .iter()
        .map(|m| {
            (
                (text(m, "/metadata/namespace"), text(m, "/metadata/name")),
                m,
            )
        })
        .collect::<BTreeMap<_, _>>();
    for pod in pods {
        let Some(metric) = lookup.get(&(pod.namespace.clone(), pod.name.clone())) else {
            continue;
        };
        for container in &mut pod.containers {
            let Some(usage) = metric["containers"].as_array().and_then(|items| {
                items
                    .iter()
                    .find(|c| c["name"].as_str() == Some(&container.name))
            }) else {
                continue;
            };
            container.cpu_millicores = quantity(usage.pointer("/usage/cpu"), true);
            container.memory_bytes = quantity(usage.pointer("/usage/memory"), false);
        }
        // Metrics may also include running native init sidecars. Include all
        // measured containers rather than losing their usage from pod totals.
        if let Some(containers) = metric["containers"]
            .as_array()
            .filter(|items| !items.is_empty())
        {
            pod.cpu_millicores = containers
                .iter()
                .map(|c| quantity(c.pointer("/usage/cpu"), true))
                .sum();
            pod.memory_bytes = containers
                .iter()
                .map(|c| quantity(c.pointer("/usage/memory"), false))
                .sum();
        }
    }
}

fn quantity(value: Option<&Value>, cpu: bool) -> Option<f64> {
    let value = value?.as_str()?;
    let suffixes = [
        ("Ki", 1024_f64),
        ("Mi", 1024_f64.powi(2)),
        ("Gi", 1024_f64.powi(3)),
        ("Ti", 1024_f64.powi(4)),
        ("Pi", 1024_f64.powi(5)),
        ("Ei", 1024_f64.powi(6)),
        ("n", 1e-9),
        ("u", 1e-6),
        ("m", 1e-3),
        ("k", 1e3),
        ("M", 1e6),
        ("G", 1e9),
        ("T", 1e12),
        ("P", 1e15),
        ("E", 1e18),
    ];
    let (number, scale) = suffixes
        .iter()
        .find_map(|(suffix, scale)| value.strip_suffix(suffix).map(|number| (number, *scale)))
        .unwrap_or((value, 1.0));
    let result = number.parse::<f64>().ok()? * scale * if cpu { 1000.0 } else { 1.0 };
    (result.is_finite() && result >= 0.0).then_some(result)
}

fn text(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(1024)
        .collect()
}

fn valid_name(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.len() <= max
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && part
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
}

#[cfg(test)]
mod tests;
