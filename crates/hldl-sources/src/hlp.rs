//! HLP strategy vault positions.
//!
//! The Hyperliquidity Provider vault [`HLP_VAULT`] trades through child
//! vaults. `vaultDetails` of the parent lists them in
//! `relationship.data.childAddresses` (`relationship.type` = `"parent"`);
//! each child's own `vaultDetails` carries its name (live: "HLP Strategy A",
//! "HLP Liquidator 2", ...) and `relationship.type` = `"child"`. Shape per
//! <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint>
//! (`vaultDetails`), checked live.
//!
//! Every [`POLL_EVERY`] the `clearinghouseState` (weight 2) of each child is
//! read into an [`HlpStrategy`]. The child list is refreshed every
//! [`CHILDREN_EVERY`] (one `vaultDetails`, weight 20); a child's name is
//! fetched once and kept (one `vaultDetails` per [`NAME_EVERY`] until all
//! names are known). All calls are paid from the
//! `market_ctx` budget (see [`crate::BudgetSplit`]).

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use hldl_core::{AccountSnapshot, Address, HlpStrategy, Store};
use serde::Deserialize;
use tokio::sync::watch;

use crate::{
    SourceError,
    backoff::Backoff,
    hl_poll::{PollHealth, TICK},
    info::InfoClient,
    parse::{clean_text, parse_address},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const FEED: &str = "hyperliquid_hlp";

/// The HLP parent vault.
pub(crate) const HLP_VAULT: &str = "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303";
pub(crate) const POLL_EVERY: Duration = Duration::from_secs(30);
pub(crate) const CHILDREN_EVERY: Duration = Duration::from_secs(30 * 60);
/// Most child vaults accepted from upstream (7 live).
pub(crate) const MAX_CHILDREN: usize = 32;
const MAX_NAME_CHARS: usize = 64;
/// At most one missing child name is looked up per this interval.
pub(crate) const NAME_EVERY: Duration = Duration::from_secs(120);
/// Wait after our own budget refused a call.
const BUDGET_RETRY: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
struct RawVault {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    relationship: Option<RawRelationship>,
}

#[derive(Deserialize)]
struct RawRelationship {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    data: Option<RawRelationshipData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRelationshipData {
    #[serde(default)]
    child_addresses: Vec<serde_json::Value>,
}

/// Child vault addresses from the parent's `vaultDetails`, deduplicated, in
/// upstream order, at most [`MAX_CHILDREN`]. Unparsable entries are skipped.
/// `None` if the body is not a parent vault.
pub(crate) fn parse_children(body: &[u8]) -> Option<Vec<Address>> {
    let v: RawVault = serde_json::from_slice(body).ok()?;
    let rel = v.relationship?;
    if rel.kind != "parent" {
        return None;
    }
    let mut out: Vec<Address> = Vec::new();
    for a in rel.data?.child_addresses {
        let Some(addr) = a.as_str().and_then(parse_address) else {
            continue;
        };
        if !out.contains(&addr) {
            out.push(addr);
        }
        if out.len() >= MAX_CHILDREN {
            break;
        }
    }
    Some(out)
}

/// The vault name from `vaultDetails`: control characters removed, trimmed,
/// at most 64 characters; `None` if empty or the body is malformed.
pub(crate) fn parse_vault_name(body: &[u8]) -> Option<String> {
    let v: RawVault = serde_json::from_slice(body).ok()?;
    clean_text(v.name.as_deref()?, MAX_NAME_CHARS)
}

/// Build the strategy record from a child's account snapshot.
pub(crate) fn to_strategy(
    address: Address,
    name: Option<String>,
    s: AccountSnapshot,
) -> HlpStrategy {
    HlpStrategy {
        address,
        name,
        account_value: s.account_value,
        positions: s.positions,
        updated: s.updated,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Children,
    Poll,
    Name(Address),
}

#[derive(Debug)]
struct HlpPoller {
    parent: Address,
    children: Vec<Address>,
    names: HashMap<Address, String>,
    next_children: Instant,
    next_poll: Instant,
    next_name: Instant,
}

impl HlpPoller {
    fn new(parent: Address, now: Instant) -> Self {
        Self {
            parent,
            children: Vec::new(),
            names: HashMap::new(),
            next_children: now,
            next_poll: now,
            next_name: now + NAME_EVERY,
        }
    }

    /// The child list first (nothing to poll without it), then the
    /// positions, then at most one missing name per [`NAME_EVERY`].
    fn pick(&self, now: Instant) -> Option<Job> {
        if now >= self.next_children {
            return Some(Job::Children);
        }
        if self.children.is_empty() {
            return None;
        }
        if now >= self.next_poll {
            return Some(Job::Poll);
        }
        if now >= self.next_name {
            return self
                .children
                .iter()
                .find(|c| !self.names.contains_key(c))
                .map(|c| Job::Name(*c));
        }
        None
    }

    fn set_children(&mut self, children: Vec<Address>) {
        self.names.retain(|a, _| children.contains(a));
        self.children = children;
    }

    fn reschedule(&mut self, job: Job, at: Instant) {
        match job {
            Job::Children => self.next_children = at,
            Job::Poll => self.next_poll = at,
            Job::Name(_) => self.next_name = at,
        }
    }

    async fn run_job(
        &mut self,
        job: Job,
        store: &Store,
        info: &InfoClient,
    ) -> Result<(), SourceError> {
        match job {
            Job::Children => {
                let raw = info.vault_details(self.parent).await?;
                let children = parse_children(&raw).ok_or(SourceError::Decode)?;
                if children.is_empty() {
                    return Err(SourceError::Decode);
                }
                store.retain_hlp_strategies(&children);
                self.set_children(children);
                Ok(())
            }
            Job::Poll => self.poll(store, info).await,
            Job::Name(child) => {
                let raw = info.vault_details(child).await?;
                if let Some(n) = parse_vault_name(&raw) {
                    self.names.insert(child, n);
                }
                Ok(())
            }
        }
    }

    /// Snapshot every child; `Ok` if at least one succeeded.
    async fn poll(&self, store: &Store, info: &InfoClient) -> Result<(), SourceError> {
        let mut any_ok = false;
        let mut last_err = SourceError::Decode;
        for child in &self.children {
            match info.account_snapshot(*child).await {
                Ok(s) => {
                    store.upsert_hlp_strategy(to_strategy(
                        *child,
                        self.names.get(child).cloned(),
                        s,
                    ));
                    any_ok = true;
                }
                Err(SourceError::BudgetExhausted) if !any_ok => {
                    return Err(SourceError::BudgetExhausted);
                }
                Err(e) => last_err = e,
            }
        }
        if any_ok { Ok(()) } else { Err(last_err) }
    }
}

/// Poll the HLP strategy vaults until shutdown.
pub(crate) async fn run(
    store: Arc<Store>,
    info: Arc<InfoClient>,
    mut shutdown: watch::Receiver<bool>,
) {
    let Some(parent) = parse_address(HLP_VAULT) else {
        return;
    };
    let mut p = HlpPoller::new(parent, Instant::now());
    let mut health = PollHealth::new(FEED);
    let mut backoff = Backoff::new();
    let mut healthy_since = Instant::now();
    loop {
        if sleep_or_shutdown(TICK, &mut shutdown).await {
            return;
        }
        let Some(job) = p.pick(Instant::now()) else {
            continue;
        };
        let result = tokio::select! {
            r = p.run_job(job, &store, &info) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let now = Instant::now();
        match result {
            Ok(()) => {
                let every = match job {
                    Job::Children => CHILDREN_EVERY,
                    Job::Poll => POLL_EVERY,
                    Job::Name(_) => NAME_EVERY,
                };
                p.reschedule(job, now + every);
                if !health.healthy {
                    healthy_since = now;
                }
                health.ok(&store);
                backoff.reset();
            }
            Err(SourceError::BudgetExhausted) => p.reschedule(job, now + BUDGET_RETRY),
            Err(e) => {
                tracing::debug!(feed = FEED, error = %e, "HLP poll failed");
                health.fail(&store, &e);
                let delay = backoff.next_delay(healthy_since.elapsed());
                let delay = match job {
                    // Keep polling known children; retry the list or a name later.
                    Job::Children if !p.children.is_empty() => delay.max(POLL_EVERY),
                    Job::Name(_) => delay.max(NAME_EVERY),
                    _ => delay,
                };
                p.reschedule(job, now + delay);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_clearinghouse, tests::addr};

    // Live `vaultDetails` of the HLP vault, trimmed (portfolio and followers cut).
    const PARENT: &str = r#"{"name":"Hyperliquidity Provider (HLP)","vaultAddress":"0xdfc24b077bc1425ad1dea75bcb6f8158e10df303","leader":"0xcccccccccccccccccccccccccccccccccccccccc","description":"This community-owned vault provides liquidity to Hyperliquid through multiple market making strategies","portfolio":[],"apr":0.05,"followerState":null,"leaderFraction":0.0,"leaderCommission":0,"followers":[],"maxDistributable":1.0,"maxWithdrawable":1.0,"isClosed":false,
      "relationship":{"type":"parent","data":{"childAddresses":["0x010461c14e146ac35fe42271bdc1134ee31c703a","0x2e3d94f0562703b25c83308a05046ddaf9a8dd14","0x2ed5c4484ea3ff8b57d5f2fb152a40d9f2b68308","0x31ca8395cf837de08b24da3f660e77761dfb974b","0x469f690213c467c39a23efacfd2816896009d7d8","0x5e177e5e39c0f4e421f5865a6d8beed8d921cb70","0xb0a55f13d22f66e6d495ac98113841b2326e9540"]}},
      "allowDeposits":true,"alwaysCloseOnWithdraw":false}"#;
    // Live `vaultDetails` of one child, trimmed.
    const CHILD: &str = r#"{"name":"HLP Strategy A","vaultAddress":"0x010461c14e146ac35fe42271bdc1134ee31c703a","leader":"0x677d831aef5328190852e24f13c46cac05f984e7","description":"","portfolio":[],"followers":[],"isClosed":false,"relationship":{"type":"child"},"allowDeposits":false}"#;

    #[test]
    fn parent_lists_children() {
        let c = parse_children(PARENT.as_bytes()).expect("parent");
        assert_eq!(c.len(), 7);
        assert_eq!(c[0], addr("0x010461c14e146ac35fe42271bdc1134ee31c703a"));
        // The liquidator vault used for liquidation detection is one of them.
        assert!(c.contains(&addr(crate::hl_poll::LIQUIDATOR_VAULT)));
        assert_eq!(
            parse_vault_name(PARENT.as_bytes()).as_deref(),
            Some("Hyperliquidity Provider (HLP)")
        );
    }

    #[test]
    fn child_has_name_but_no_children() {
        assert_eq!(parse_children(CHILD.as_bytes()), None);
        assert_eq!(
            parse_vault_name(CHILD.as_bytes()).as_deref(),
            Some("HLP Strategy A")
        );
    }

    #[test]
    fn malformed_children_are_skipped_not_fatal() {
        let body = br#"{"relationship":{"type":"parent","data":{"childAddresses":["0x010461c14e146ac35fe42271bdc1134ee31c703a","nope",7,null,"0x010461c14e146ac35fe42271bdc1134ee31c703a"]}}}"#;
        assert_eq!(parse_children(body).expect("parent").len(), 1);
        assert_eq!(parse_children(b"null"), None);
        assert_eq!(parse_children(b"[]"), None);
        assert_eq!(
            parse_children(br#"{"relationship":{"type":"parent"}}"#),
            None
        );
        let many: Vec<String> = (0..100u8).map(|i| format!("\"0x{}\"", hex40(i))).collect();
        let body = format!(
            r#"{{"relationship":{{"type":"parent","data":{{"childAddresses":[{}]}}}}}}"#,
            many.join(",")
        );
        assert_eq!(
            parse_children(body.as_bytes()).expect("many").len(),
            MAX_CHILDREN
        );
    }

    fn hex40(i: u8) -> String {
        format!("{i:02x}").repeat(20)
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(
            parse_vault_name(br#"{"name":"  a\u0000b\n "}"#).as_deref(),
            Some("ab")
        );
        assert_eq!(parse_vault_name(br#"{"name":"   "}"#), None);
        assert_eq!(parse_vault_name(br#"{"name":null}"#), None);
        let long = format!(r#"{{"name":"{}"}}"#, "x".repeat(500));
        assert_eq!(parse_vault_name(long.as_bytes()).map(|n| n.len()), Some(64));
    }

    #[test]
    fn strategy_from_live_child_clearinghouse() {
        // Live clearinghouseState of HLP Strategy A, trimmed to one position.
        let body = r#"{"marginSummary":{"accountValue":"3240301.6736349999","totalNtlPos":"2647509.0933059999","totalRawUsd":"3670644.407753","totalMarginUsed":"132375.454604"},"assetPositions":[{"type":"oneWay","position":{"coin":"BTC","szi":"-0.16893","leverage":{"type":"cross","value":20},"entryPx":"43991.5","positionValue":"7425.098541","unrealizedPnl":"6.3925","returnOnEquity":"0.0172038154","liquidationPx":"18880196.6267122179","marginUsed":"371.254927","maxLeverage":50,"cumFunding":{"allTime":"-612214.124038","sinceOpen":"-1.651202","sinceChange":"0.0"}}}],"time":1797421333413}"#;
        let a = addr("0x010461c14e146ac35fe42271bdc1134ee31c703a");
        let s = parse_clearinghouse(body.as_bytes(), a, 0).expect("snapshot");
        let st = to_strategy(a, Some("HLP Strategy A".into()), s);
        assert_eq!(st.address, a);
        assert_eq!(st.name.as_deref(), Some("HLP Strategy A"));
        assert!((st.account_value - 3_240_301.673_635).abs() < 1e-6);
        assert_eq!(st.positions.len(), 1);
        assert_eq!(st.positions[0].side, hldl_core::Side::Short);
        assert_eq!(st.updated, 1_797_421_333_413);
    }

    #[test]
    fn schedule_children_then_poll_then_names() {
        let t0 = Instant::now();
        let mut p = HlpPoller::new(addr(HLP_VAULT), t0);
        assert_eq!(p.pick(t0), Some(Job::Children));
        p.reschedule(Job::Children, t0 + CHILDREN_EVERY);
        // No children known yet: nothing to poll.
        assert_eq!(p.pick(t0), None);
        let a = addr("0x010461c14e146ac35fe42271bdc1134ee31c703a");
        let b = addr("0x31ca8395cf837de08b24da3f660e77761dfb974b");
        p.set_children(vec![a, b]);
        assert_eq!(p.pick(t0), Some(Job::Poll));
        p.reschedule(Job::Poll, t0 + POLL_EVERY);
        assert_eq!(p.pick(t0), None);
        // Positions come before names.
        let t1 = t0 + NAME_EVERY;
        assert_eq!(p.pick(t1), Some(Job::Poll));
        p.reschedule(Job::Poll, t1 + POLL_EVERY);
        assert_eq!(p.pick(t1), Some(Job::Name(a)));
        p.names.insert(a, "A".into());
        assert_eq!(p.pick(t1), Some(Job::Name(b)));
        p.names.insert(b, "B".into());
        assert_eq!(p.pick(t1), None);
        p.reschedule(Job::Name(b), t1 + NAME_EVERY);
        assert_eq!(p.pick(t1 + POLL_EVERY), Some(Job::Poll));
        // A child that left the list loses its name.
        p.set_children(vec![b]);
        assert!(!p.names.contains_key(&a));
        assert_eq!(p.pick(t0 + CHILDREN_EVERY), Some(Job::Children));
    }
}
