//! gRPC checks against a lightwalletd / Zaino endpoint.
//!
//! All calls are read-only. Nothing here signs, sends, or sees key material.

pub mod walletrpc {
    // Generated from the vendored lightwalletd protos; lints don't apply to
    // code we don't author.
    #![allow(clippy::all, clippy::pedantic, clippy::doc_overindented_list_items)]
    tonic::include_proto!("cash.z.wallet.sdk.rpc");
}

use std::time::Duration;

use tonic::transport::{Channel, ClientTlsConfig};
use walletrpc::compact_tx_streamer_client::CompactTxStreamerClient;
use walletrpc::{BlockId, ChainSpec, Empty};

use crate::CheckResult;

const RPC_TIMEOUT: Duration = Duration::from_secs(15);

/// Known-good version floors for Ironwood support, from the community
/// activation checklist (forum t/56557, updated 2026-07-27).
const VERSION_FLOORS: &[(&str, &str)] = &[
    ("zebra", "6.2"),
    ("zaino", "0.6"),
    ("lightwalletd", "0.5"),
];

pub struct GrpcProbe {
    client: CompactTxStreamerClient<Channel>,
}

impl GrpcProbe {
    /// Connect over TLS. `target` is host:port.
    pub async fn connect(host: &str, port: u16) -> Result<Self, String> {
        let uri = format!("https://{host}:{port}");
        let tls = ClientTlsConfig::new().with_webpki_roots();
        let channel = Channel::from_shared(uri)
            .map_err(|e| format!("bad uri: {e}"))?
            .tls_config(tls)
            .map_err(|e| format!("tls config: {e}"))?
            .connect_timeout(RPC_TIMEOUT)
            .timeout(RPC_TIMEOUT)
            .connect()
            .await
            .map_err(|e| format!("connect: {e}"))?;
        Ok(Self { client: CompactTxStreamerClient::new(channel) })
    }

    /// endpoint.lightd_info — the server identifies itself and its chain state.
    pub async fn check_lightd_info(&mut self) -> (CheckResult, Option<walletrpc::LightdInfo>) {
        const ID: &str = "endpoint.lightd_info";
        const TITLE: &str = "GetLightdInfo (vendor, version, chain)";

        match self.client.get_lightd_info(Empty {}).await {
            Ok(resp) => {
                let info = resp.into_inner();
                let upgrade = if info.upgrade_name.is_empty() {
                    String::new()
                } else {
                    format!(" | next upgrade: {} @ {}", info.upgrade_name, info.upgrade_height)
                };
                let detail = format!(
                    "{} {} | chain={} | branch={} | height={}{}",
                    info.vendor, info.version, info.chain_name, info.consensus_branch_id, info.block_height, upgrade
                );
                (CheckResult::pass(ID, TITLE, detail), Some(info))
            }
            Err(e) => (
                CheckResult::fail(ID, TITLE, format!("rpc error: {}", e.message())),
                None,
            ),
        }
    }

    /// The height at which NU6.3 (Ironwood) activates. Prefer the server's own
    /// self-reported pending-upgrade height; fall back to the announced mainnet
    /// activation height (block 3,428,143 — ZF/ZODL announcements, July 2026).
    pub fn activation_height(info: Option<&walletrpc::LightdInfo>) -> u64 {
        const MAINNET_IRONWOOD_ACTIVATION: u64 = 3_428_143;
        if let Some(i) = info {
            let name = i.upgrade_name.to_lowercase();
            if i.upgrade_height > 0 && (name.contains("6.3") || name.contains("ironwood")) {
                return i.upgrade_height;
            }
        }
        MAINNET_IRONWOOD_ACTIVATION
    }

    /// endpoint.sync — the server is at its own estimated chain tip.
    ///
    /// `estimatedHeight` is a time-derived estimate of where the tip *should* be,
    /// so on a perfectly healthy server it routinely sits one or two blocks ahead
    /// of the last block actually seen: a block is due but has not propagated yet.
    /// Treating any difference as a warning false-positives on every healthy
    /// endpoint (observed across seven independent servers), so allow a tolerance.
    pub fn check_sync(info: &walletrpc::LightdInfo) -> CheckResult {
        const ID: &str = "endpoint.sync";
        const TITLE: &str = "Synced to chain tip";
        /// Blocks of lag that are indistinguishable from normal propagation.
        const TOLERANCE: u64 = 3;
        /// Beyond this the server is genuinely behind (~10 blocks is ~12 minutes).
        const STALE: u64 = 10;

        if info.estimated_height > info.block_height {
            let lag = info.estimated_height - info.block_height;
            if lag > STALE {
                return CheckResult::fail(
                    ID,
                    TITLE,
                    format!("{} blocks behind estimated tip {}", lag, info.estimated_height),
                );
            }
            if lag > TOLERANCE {
                return CheckResult::warn(ID, TITLE, format!("{lag} blocks behind estimated tip"));
            }
            return CheckResult::pass(
                ID,
                TITLE,
                format!("at tip {} ({lag} within estimate tolerance)", info.block_height),
            );
        }
        CheckResult::pass(ID, TITLE, format!("at tip {}", info.block_height))
    }

    /// endpoint.version_floor — server software meets the Ironwood-ready floor.
    pub fn check_version_floor(info: &walletrpc::LightdInfo) -> CheckResult {
        const ID: &str = "endpoint.version_floor";
        const TITLE: &str = "Server version meets Ironwood floor";

        let vendor = info.vendor.to_lowercase();
        let version = info.version.trim_start_matches('v');
        for (name, floor) in VERSION_FLOORS {
            if vendor.contains(name) {
                return if version_at_least(version, floor) {
                    CheckResult::pass(ID, TITLE, format!("{} {} >= {}", name, info.version, floor))
                } else {
                    CheckResult::fail(
                        ID,
                        TITLE,
                        format!("{} {} below Ironwood-ready floor {}", name, info.version, floor),
                    )
                };
            }
        }
        CheckResult::warn(
            ID,
            TITLE,
            format!("unknown vendor '{}' — no version floor on record", info.vendor),
        )
    }

    /// endpoint.branch_nu63 — post-activation, the consensus branch id must be
    /// NU6.3's. Value observed on testnet.zec.rocks after testnet activation
    /// (July 19, 2026); mainnet is expected to report the same id once past
    /// the activation height.
    pub fn check_branch_nu63(info: &walletrpc::LightdInfo, activation: u64) -> CheckResult {
        const ID: &str = "endpoint.branch_nu63";
        const TITLE: &str = "Consensus branch is NU6.3";
        const NU63_BRANCH_ID: &str = "37a5165b";

        if info.block_height < activation {
            return CheckResult::skip(
                ID,
                TITLE,
                format!(
                    "pre-activation (current branch {}, NU6.3 expected after height {})",
                    info.consensus_branch_id, activation
                ),
            );
        }
        if info.consensus_branch_id.to_lowercase() == NU63_BRANCH_ID {
            CheckResult::pass(ID, TITLE, format!("branch {}", info.consensus_branch_id))
        } else {
            CheckResult::fail(
                ID,
                TITLE,
                format!(
                    "branch {} at height {} — expected NU6.3 ({})",
                    info.consensus_branch_id, info.block_height, NU63_BRANCH_ID
                ),
            )
        }
    }

    /// endpoint.ironwood_tree — the server serves Ironwood commitment-tree state.
    /// This is the most direct "actually serving Ironwood" probe available.
    /// Before activation the tree cannot exist, so the check is not applicable.
    pub async fn check_ironwood_tree(&mut self, activation: u64) -> CheckResult {
        const ID: &str = "endpoint.ironwood_tree";
        const TITLE: &str = "Ironwood commitment tree served";

        match self.client.get_latest_tree_state(Empty {}).await {
            Ok(resp) => {
                let ts = resp.into_inner();
                let pre_activation = ts.height < activation;
                if ts.ironwood_tree.trim().is_empty() {
                    if pre_activation {
                        CheckResult::skip(
                            ID,
                            TITLE,
                            format!(
                                "pre-activation: Ironwood activates at {} ({} blocks away)",
                                activation,
                                activation - ts.height
                            ),
                        )
                    } else {
                        CheckResult::fail(
                            ID,
                            TITLE,
                            format!("post-activation but no ironwoodTree at height {}", ts.height),
                        )
                    }
                } else {
                    CheckResult::pass(
                        ID,
                        TITLE,
                        format!("ironwoodTree present at height {}", ts.height),
                    )
                }
            }
            Err(e) => CheckResult::fail(ID, TITLE, format!("rpc error: {}", e.message())),
        }
    }

    /// endpoint.compact_ironwood — compact blocks at the tip carry Ironwood
    /// chain metadata (cumulative commitment-tree size).
    pub async fn check_compact_ironwood(&mut self, activation: u64) -> CheckResult {
        const ID: &str = "endpoint.compact_ironwood";
        const TITLE: &str = "Compact blocks carry Ironwood metadata";

        let tip = match self.client.get_latest_block(ChainSpec {}).await {
            Ok(r) => r.into_inner(),
            Err(e) => return CheckResult::fail(ID, TITLE, format!("GetLatestBlock: {}", e.message())),
        };

        let block = match self
            .client
            .get_block(BlockId { height: tip.height, hash: vec![] })
            .await
        {
            Ok(r) => r.into_inner(),
            Err(e) => return CheckResult::fail(ID, TITLE, format!("GetBlock({}): {}", tip.height, e.message())),
        };

        let pre_activation = block.height < activation;
        match &block.chain_metadata {
            Some(md) if md.ironwood_commitment_tree_size > 0 => CheckResult::pass(
                ID,
                TITLE,
                format!(
                    "height {} | ironwood tree size {}",
                    block.height, md.ironwood_commitment_tree_size
                ),
            ),
            Some(_) if pre_activation => CheckResult::skip(
                ID,
                TITLE,
                format!(
                    "pre-activation: Ironwood activates at {} ({} blocks away)",
                    activation,
                    activation - block.height
                ),
            ),
            Some(md) => CheckResult::warn(
                ID,
                TITLE,
                format!(
                    "post-activation but ironwood tree size is 0 at height {} (orchard {}) — no Ironwood notes yet or metadata not updated",
                    block.height, md.orchard_commitment_tree_size
                ),
            ),
            None => CheckResult::fail(ID, TITLE, "no chainMetadata in compact block"),
        }
    }
}

/// Compare dotted versions: is `v` >= `floor`? Non-numeric parts are ignored.
fn version_at_least(v: &str, floor: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    let (a, b) = (nums(v), nums(floor));
    for i in 0..b.len().max(a.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::version_at_least;

    #[test]
    fn version_compare() {
        assert!(version_at_least("6.2.3", "6.2"));
        assert!(version_at_least("6.2", "6.2"));
        assert!(!version_at_least("6.1.9", "6.2"));
        assert!(version_at_least("v0.6.0", "0.6"));
        assert!(!version_at_least("0.5.9", "0.6"));
    }
}
