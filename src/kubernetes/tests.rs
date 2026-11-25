use super::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt as _;
use serde_json::json;
use std::{fs, path::PathBuf};
use tower::ServiceExt as _;

struct Fixture {
    root: PathBuf,
    config: KubernetesConfig,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "atmux-kubernetes-{}-{}-{}",
            std::process::id(),
            crate::machine::now_ms(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("client.py"), r"
import json,pathlib,sys,time
root=pathlib.Path(sys.argv[1])
args=sys.argv[2:]
path=next(a[6:] for a in args if a.startswith('--raw='))
with (root/'calls').open('a') as out: out.write(json.dumps(args)+'\n')
time.sleep(.03)
if (root/'fail').exists():
 print('secret-token-never-return-this',file=sys.stderr);sys.exit(1)
if '/log?' in path:
 if (root/'replace-on-log').exists():
  pod=json.loads((root/'pod.json').read_text());pod['metadata']['uid']='replacement';(root/'pod.json').write_text(json.dumps(pod))
 print('<script>log text</script>');sys.exit(0)
if '/metrics.k8s.io/' in path:
 if (root/'no-metrics').exists(): sys.exit(1)
 print((root/'metrics.json').read_text());sys.exit(0)
pod=json.loads((root/'pod.json').read_text())
if '/namespaces/' in path: print(json.dumps(pod))
else: print(json.dumps({'metadata':{'continue':''},'items':[pod,dict(pod,spec=dict(pod['spec'],nodeName='other-node'))]}))
").unwrap();
        let pod = json!({
            "metadata": {"namespace":"apps", "name":"api-123", "uid":"pod-123", "creationTimestamp":"2026-11-15T10:00:00Z", "annotations":{"private":"secret-annotation"}, "ownerReferences":[{"controller":true,"kind":"ReplicaSet","name":"api-12"}]},
            "spec": {"nodeName":"worker-1", "containers":[{"name":"api", "image":"example/api:v1", "env":[{"name":"TOKEN","value":"private-env-token"}], "resources":{"requests":{"cpu":"250m","memory":"128Mi"},"limits":{"cpu":"2","memory":"1Gi"}}}]},
            "status": {"phase":"Running", "containerStatuses":[{"name":"api","ready":false,"restartCount":3,"state":{"waiting":{"reason":"CrashLoopBackOff","message":"Back-off restarting container"}}}]}
        });
        fs::write(root.join("pod.json"), serde_json::to_vec(&pod).unwrap()).unwrap();
        fs::write(root.join("metrics.json"), serde_json::to_vec(&json!({"items":[{"metadata":{"namespace":"apps","name":"api-123"},"containers":[{"name":"api","usage":{"cpu":"125000000n","memory":"256Mi"}}]}]})).unwrap()).unwrap();
        let config = KubernetesConfig {
            enabled: true,
            command: vec![
                "python3".into(),
                root.join("client.py").to_string_lossy().into_owned(),
                root.to_string_lossy().into_owned(),
            ],
            context: Some("test-context".into()),
            node_name: Some("worker-1".into()),
        };
        Self { root, config }
    }
    fn query() -> LogQuery {
        LogQuery {
            namespace: "apps".into(),
            pod: "api-123".into(),
            container: "api".into(),
            uid: "pod-123".into(),
        }
    }
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn validates_targets_and_parses_kubernetes_units() {
    for (input, expected) in [
        ("250m", 250.0),
        ("125000000n", 125.0),
        ("1000u", 1.0),
        ("1.5", 1500.0),
        ("2e-3", 2.0),
    ] {
        assert!((quantity(Some(&json!(input)), true).unwrap() - expected).abs() < 0.0001);
    }
    assert_eq!(quantity(Some(&json!("128Mi")), false), Some(134_217_728.0));
    for value in ["-1", "NaN", "inf", "", "unavailable"] {
        assert!(quantity(Some(&json!(value)), true).is_none());
    }
    for bad in [
        "../secrets",
        "--token=x",
        "a?follow=true",
        "a/b",
        "a%2fb",
        "a b",
    ] {
        let mut query = Fixture::query();
        query.pod = bad.into();
        assert!(query.validate().is_err());
    }
    let bad = KubernetesConfig {
        node_name: Some("x&fieldSelector=all".into()),
        ..KubernetesConfig::default()
    };
    assert!(bad.validate().is_err());
}

#[tokio::test]
async fn snapshot_single_flight_filters_node_and_projects_only_display_fields() {
    let fixture = Fixture::new();
    let reader = KubernetesReader::default();
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let reader = reader.clone();
        let config = fixture.config.clone();
        tasks.push(tokio::spawn(async move {
            reader.snapshot(config, "worker".into()).await.unwrap()
        }));
    }
    for task in tasks {
        let data = task.await.unwrap();
        assert_eq!(data.pods.len(), 1);
        let pod = &data.pods[0];
        assert_eq!(pod.status, "CrashLoopBackOff");
        assert!(!pod.healthy);
        assert_eq!(pod.cpu_millicores, Some(125.0));
        assert_eq!(pod.memory_bytes, Some(268_435_456.0));
        let projected = serde_json::to_string(&data).unwrap();
        assert!(
            !projected.contains("private-env-token") && !projected.contains("secret-annotation")
        );
    }
    let calls = fixture.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contains("spec.nodeName%3Dworker-1"));
    assert!(calls[0].contains("--context=test-context"));
    fs::write(fixture.root.join("fail"), "").unwrap();
    reader.cache.lock().await.checked_at = None;
    let stale = reader
        .snapshot(fixture.config.clone(), "worker".into())
        .await
        .unwrap();
    assert!(stale.stale);
    assert_eq!(stale.pods.len(), 1);
    assert!(!stale.note.unwrap().contains("secret-token"));
    reader
        .snapshot(fixture.config.clone(), "worker".into())
        .await
        .unwrap();
    assert_eq!(fixture.calls().len(), 3, "failed reads are cached too");
}

#[tokio::test]
async fn optional_metrics_do_not_hide_pods_or_invent_zeroes() {
    let fixture = Fixture::new();
    fs::write(fixture.root.join("no-metrics"), "").unwrap();
    let data = KubernetesReader::default()
        .snapshot(fixture.config.clone(), "worker".into())
        .await
        .unwrap();
    assert_eq!(data.pods.len(), 1);
    assert!(!data.metrics_available);
    assert!(!data.stale);
    assert!(data.pods[0].cpu_millicores.is_none());
    assert!(data.pods[0].memory_bytes.is_none());
}

#[tokio::test]
async fn cancelled_read_keeps_single_flight_worker_and_cache() {
    let fixture = Fixture::new();
    let reader = KubernetesReader::default();
    let task_reader = reader.clone();
    let config = fixture.config.clone();
    let task = tokio::spawn(async move { task_reader.snapshot(config, "worker".into()).await });
    for _ in 0..100 {
        if !fixture.calls().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!fixture.calls().is_empty());
    task.abort();
    let data = reader
        .snapshot(fixture.config.clone(), "worker".into())
        .await
        .unwrap();
    assert_eq!(data.pods.len(), 1);
    assert_eq!(fixture.calls().len(), 2);
}

#[tokio::test]
async fn logs_verify_fresh_node_uid_and_container_before_bounded_read() {
    let fixture = Fixture::new();
    let reader = KubernetesReader::default();
    let log = reader
        .logs(fixture.config.clone(), "worker".into(), Fixture::query())
        .await
        .unwrap();
    assert!(log.text.contains("<script>log text</script>"));
    assert!(fixture.calls()[1].contains("tailLines=100&limitBytes=32768"));
    let mut query = Fixture::query();
    query.uid = "replaced".into();
    let error = reader
        .logs(fixture.config.clone(), "worker".into(), query)
        .await
        .unwrap_err();
    assert_eq!(
        crate::control::error_kind(&error),
        crate::control::ErrorKind::Conflict
    );
    let mut pod: Value =
        serde_json::from_slice(&fs::read(fixture.root.join("pod.json")).unwrap()).unwrap();
    pod["spec"]["nodeName"] = json!("another-node");
    fs::write(
        fixture.root.join("pod.json"),
        serde_json::to_vec(&pod).unwrap(),
    )
    .unwrap();
    assert!(
        reader
            .logs(fixture.config.clone(), "worker".into(), Fixture::query())
            .await
            .is_err()
    );
    assert_eq!(
        fixture
            .calls()
            .iter()
            .filter(|s| s.contains("/log?"))
            .count(),
        1
    );
    pod["spec"]["nodeName"] = json!("worker-1");
    fs::write(
        fixture.root.join("pod.json"),
        serde_json::to_vec(&pod).unwrap(),
    )
    .unwrap();
    fs::write(fixture.root.join("replace-on-log"), "").unwrap();
    let error = reader
        .logs(fixture.config.clone(), "worker".into(), Fixture::query())
        .await
        .unwrap_err();
    assert_eq!(
        crate::control::error_kind(&error),
        crate::control::ErrorKind::Conflict
    );
}

#[tokio::test]
async fn http_owner_routes_reject_unknown_and_invalid_targets() {
    let fixture = Fixture::new();
    let config = crate::config::Config {
        kubernetes: fixture.config.clone(),
        ..crate::config::Config::default()
    };
    let control = crate::control::test_control_with_config(&[], config);
    let (_, shutdown) = tokio::sync::watch::channel(false);
    let app = crate::web::api_router(control, vec!["http://fixture".into()], shutdown);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/machines/local/kubernetes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let data: KubernetesSnapshot =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(data.pods.len(), 1);
    for (path, status) in [
        (
            "/api/v1/machines/unknown/kubernetes",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/v1/machines/local/kubernetes/logs?namespace=apps&pod=..%2Fsecrets&container=api&uid=pod-123",
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
}

#[test]
fn completed_and_init_failures_have_correct_health() {
    let fixture = Fixture::new();
    let mut pod: Value =
        serde_json::from_slice(&fs::read(fixture.root.join("pod.json")).unwrap()).unwrap();
    pod["status"]["phase"] = json!("Succeeded");
    assert!(parse_pod(&pod).healthy);
    pod["status"]["phase"] = json!("Pending");
    pod["spec"]["initContainers"] = json!([{"name":"init","image":"init:v1"}]);
    pod["status"]["initContainerStatuses"] =
        json!([{"name":"init","state":{"waiting":{"reason":"ImagePullBackOff"}}}]);
    pod["status"]["containerStatuses"] = json!([]);
    let parsed = parse_pod(&pod);
    assert!(!parsed.healthy);
    assert!(
        parsed
            .containers
            .iter()
            .any(|c| c.init && c.status == "ImagePullBackOff")
    );
    assert_eq!(parsed.status, "ImagePullBackOff");
    pod["spec"]["initContainers"] = json!([]);
    pod["status"]["phase"] = json!("Failed");
    pod["status"]["containerStatuses"] =
        json!([{"name":"api","ready":false,"state":{"terminated":{"reason":"Completed"}}}]);
    assert!(!parse_pod(&pod).healthy);
    pod["status"]["reason"] = json!("Evicted");
    assert_eq!(parse_pod(&pod).status, "Evicted");
    pod["status"]["reason"] = Value::Null;
    pod["status"]["phase"] = json!("Running");
    pod["status"]["containerStatuses"] =
        json!([{"name":"api","ready":true,"state":{"running":{}}}]);
    pod["status"]["conditions"] =
        json!([{"type":"Ready","status":"False","message":"Waiting for external readiness gate"}]);
    let parsed = parse_pod(&pod);
    assert!(!parsed.healthy);
    assert_eq!(parsed.status, "Not ready");
}

#[test]
fn pod_metrics_include_running_native_init_sidecars() {
    let mut pods = vec![parse_pod(
        &json!({"metadata":{"namespace":"apps","name":"api"},"spec":{"containers":[{"name":"api"}],"initContainers":[{"name":"proxy","restartPolicy":"Always"}]}}),
    )];
    apply_metrics(
        &mut pods,
        &[
            json!({"metadata":{"namespace":"apps","name":"api"},"containers":[{"name":"api","usage":{"cpu":"100m","memory":"64Mi"}},{"name":"proxy","usage":{"cpu":"25m","memory":"32Mi"}}]}),
        ],
    );
    assert_eq!(pods[0].cpu_millicores, Some(125.0));
    assert_eq!(pods[0].memory_bytes, Some(100_663_296.0));
}

#[tokio::test]
async fn federated_reads_use_owner_auth_and_preserve_pod_conflicts() {
    use axum::{middleware, response::IntoResponse as _};
    let fixture = Fixture::new();
    let mut owner_config = crate::config::Config {
        kubernetes: fixture.config.clone(),
        ..crate::config::Config::default()
    };
    owner_config.node.id = "peer".into();
    let owner = crate::control::test_control_with_config(&[], owner_config);
    let (_, shutdown) = tokio::sync::watch::channel(false);
    let owner_router = crate::web::api_router(owner, vec![], shutdown).layer(middleware::from_fn(
        async |request: Request<Body>, next: middleware::Next| {
            if request
                .headers()
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                != Some("Bearer fixture-owner-token")
            {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            next.run(request).await
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, owner_router).await.unwrap();
    });
    let token_path = fixture.root.join("token");
    fs::write(&token_path, "fixture-owner-token").unwrap();
    // resolve_token now refuses a group/world-accessible credential file.
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&token_path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let config = crate::config::Config {
        machines: vec![crate::config::MachineConfig {
            id: "peer".into(),
            label: None,
            url: format!("http://{address}"),
            fallback_urls: vec![],
            token_env: None,
            token_file: Some(fixture.root.join("token")),
        }],
        ..crate::config::Config::default()
    };
    let coordinator = crate::control::test_control_with_config(&["peer"], config);
    coordinator.apply_machine_sessions("peer", vec![], None);
    coordinator.set_machine_kubernetes("peer", true);
    assert!(
        coordinator
            .machines()
            .iter()
            .find(|m| m.id == "peer")
            .unwrap()
            .kubernetes
    );
    let data = coordinator.kubernetes("peer").await.unwrap();
    assert_eq!(data.pods.len(), 1);
    assert_eq!(data.node, "worker-1");
    let logs = coordinator
        .kubernetes_logs("peer", Fixture::query())
        .await
        .unwrap();
    assert!(logs.text.contains("log text"));
    let mut replaced = Fixture::query();
    replaced.uid = "replacement".into();
    let error = coordinator
        .kubernetes_logs("peer", replaced)
        .await
        .unwrap_err();
    assert_eq!(
        crate::control::error_kind(&error),
        crate::control::ErrorKind::Conflict
    );
    coordinator.mark_machine_offline("peer", "fixture offline");
    let count = fixture.calls().len();
    assert!(coordinator.kubernetes("peer").await.is_err());
    assert_eq!(fixture.calls().len(), count);
    server.abort();
}

#[tokio::test]
#[ignore = "requires an explicitly named live Kubernetes node and existing read credentials"]
async fn live_kubernetes_read() {
    let node = std::env::var("ATMUX_TEST_KUBERNETES_NODE").expect("set ATMUX_TEST_KUBERNETES_NODE");
    let executable =
        std::env::var("ATMUX_TEST_KUBERNETES_COMMAND").unwrap_or_else(|_| "kubectl".into());
    let config = KubernetesConfig {
        enabled: true,
        node_name: Some(node.clone()),
        command: vec![executable],
        context: None,
    };
    config.validate().unwrap();
    let reader = KubernetesReader::default();
    let started = Instant::now();
    let data = reader.snapshot(config.clone(), node.clone()).await.unwrap();
    assert!(!data.stale, "{:?}", data.note);
    assert!(!data.pods.is_empty());
    let bytes = serde_json::to_vec(&data).unwrap();
    assert!(bytes.len() < 1024 * 1024);
    println!(
        "node={} pods={} metrics={} bytes={} elapsed_ms={}",
        node,
        data.pods.len(),
        data.metrics_available,
        bytes.len(),
        started.elapsed().as_millis()
    );
    let cached = reader.snapshot(config, node).await.unwrap();
    assert_eq!(data.observed_at_ms, cached.observed_at_ms);
}
