//! Pure JSON parser for `incus list --format json`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::error::IncusError;
use crate::schema::{
    ContainerGenInfo, ContainerKind, ContainerState, ContainerStatus, SnapshotInfo,
};

/// Parse the JSON array emitted by `incus list --format json`.
pub fn parse_incus_list_json(
    json: &str,
    self_node_ids: &BTreeMap<String, String>,
) -> Result<Vec<ContainerStatus>, IncusError> {
    let root: Value = serde_json::from_str(json).map_err(|e| IncusError::Parse {
        detail: e.to_string(),
    })?;

    let items = root.as_array().ok_or_else(|| IncusError::Parse {
        detail: "expected a top-level JSON array".to_string(),
    })?;

    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| IncusError::Parse {
            detail: format!("entry {idx} is not a JSON object"),
        })?;
        out.push(parse_container(obj, idx, self_node_ids)?);
    }

    Ok(out)
}

fn parse_container(
    obj: &Map<String, Value>,
    idx: usize,
    self_node_ids: &BTreeMap<String, String>,
) -> Result<ContainerStatus, IncusError> {
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| IncusError::Parse {
            detail: format!("entry {idx} is missing a non-empty string `name`"),
        })?
        .to_string();

    let raw_status = obj
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| {
            obj.get("state")
                .and_then(Value::as_object)
                .and_then(|s| s.get("status"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default();
    let state = parse_state(raw_status);

    let ips = extract_ips(obj);
    let config = obj.get("config").and_then(Value::as_object);
    let expanded_config = obj.get("expanded_config").and_then(Value::as_object);

    let kind = infer_kind(config, expanded_config);

    let self_node_id = self_node_ids
        .get(&name)
        .cloned()
        .or_else(|| config_str(config, expanded_config, "user.moco.self_node_id"));

    let nixos_gen = extract_nixos_gen(config, expanded_config);
    let snapshots = extract_snapshots(obj);

    Ok(ContainerStatus {
        name,
        state,
        ips,
        kind,
        self_node_id,
        nixos_gen,
        snapshots,
    })
}

fn parse_state(raw: &str) -> ContainerState {
    match raw.to_ascii_lowercase().as_str() {
        "running" => ContainerState::Running,
        "stopped" => ContainerState::Stopped,
        "frozen" => ContainerState::Frozen,
        _ => ContainerState::Other,
    }
}

fn extract_ips(obj: &Map<String, Value>) -> Vec<String> {
    let Some(network) = obj
        .get("state")
        .and_then(Value::as_object)
        .and_then(|s| s.get("network"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };

    let mut ips = Vec::new();
    for (iface_name, iface_val) in network {
        if iface_name == "lo" {
            continue;
        }
        let Some(iface) = iface_val.as_object() else {
            continue;
        };
        if iface
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case("loopback"))
        {
            continue;
        }
        let Some(addresses) = iface.get("addresses").and_then(Value::as_array) else {
            continue;
        };
        for addr_val in addresses {
            let Some(addr_obj) = addr_val.as_object() else {
                continue;
            };
            let scope = addr_obj
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if scope.eq_ignore_ascii_case("local") || scope.eq_ignore_ascii_case("link") {
                continue;
            }
            if let Some(addr) = addr_obj.get("address").and_then(Value::as_str)
                && !addr.is_empty()
                && !is_non_global_address(addr)
            {
                ips.push(addr.to_string());
            }
        }
    }

    ips
}

fn is_non_global_address(addr: &str) -> bool {
    addr == "::1" || addr.starts_with("127.") || addr.to_ascii_lowercase().starts_with("fe80:")
}

fn config_str(
    config: Option<&Map<String, Value>>,
    expanded: Option<&Map<String, Value>>,
    key: &str,
) -> Option<String> {
    config
        .and_then(|m| m.get(key))
        .or_else(|| expanded.and_then(|m| m.get(key)))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn infer_kind(
    config: Option<&Map<String, Value>>,
    expanded: Option<&Map<String, Value>>,
) -> ContainerKind {
    if let Some(explicit) = config_str(config, expanded, "user.moco.kind") {
        let lower = explicit.to_ascii_lowercase();
        if lower == "nixos" {
            return ContainerKind::NixOS;
        }
        if lower == "oci" {
            return ContainerKind::OCI;
        }
        if lower == "other" {
            return ContainerKind::Other;
        }
    }

    let is_nixos_hint = |key: &str| {
        config_str(config, expanded, key).is_some_and(|v| v.to_ascii_lowercase().contains("nixos"))
    };

    if is_nixos_hint("image.os")
        || is_nixos_hint("image.distribution")
        || is_nixos_hint("image.description")
    {
        return ContainerKind::NixOS;
    }

    let has_oci_key = |map: Option<&Map<String, Value>>| {
        map.is_some_and(|m| m.keys().any(|k| k.starts_with("oci.")))
    };

    if has_oci_key(config)
        || has_oci_key(expanded)
        || config_str(config, expanded, "image.type").is_some_and(|v| v.eq_ignore_ascii_case("oci"))
        || config_str(config, expanded, "volatile.container.oci")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    {
        return ContainerKind::OCI;
    }

    ContainerKind::Other
}

fn extract_nixos_gen(
    config: Option<&Map<String, Value>>,
    expanded: Option<&Map<String, Value>>,
) -> Option<ContainerGenInfo> {
    let generation = config_str(config, expanded, "user.moco.nixos_gen.generation")?
        .parse::<u64>()
        .ok()?;
    let label = config_str(config, expanded, "user.moco.nixos_gen.label").unwrap_or_default();
    let store_path =
        config_str(config, expanded, "user.moco.nixos_gen.store_path").unwrap_or_default();
    let activated_at = config_str(config, expanded, "user.moco.nixos_gen.activated_at")
        .and_then(|v| v.parse::<u64>().ok());
    let rev = config_str(config, expanded, "user.moco.nixos_gen.rev");

    Some(ContainerGenInfo {
        generation,
        label,
        store_path,
        activated_at,
        rev,
    })
}

fn extract_snapshots(obj: &Map<String, Value>) -> Vec<SnapshotInfo> {
    let Some(snaps) = obj.get("snapshots").and_then(Value::as_array) else {
        return Vec::new();
    };

    snaps
        .iter()
        .filter_map(|v| {
            let snap = v.as_object()?;
            let name = snap
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?
                .to_string();
            let created_at = snap
                .get("created_at")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(SnapshotInfo { name, created_at })
        })
        .collect()
}
