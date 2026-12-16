//! Operator labels and registry tags attached to wallet addresses.

use std::{collections::HashMap, sync::Arc};

use hldl_core::{Address, Liquidation, Store, Tags, Trade};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WalletMeta {
    pub label: Option<Arc<str>>,
    pub tags: Tags,
}

pub type MetaMap = HashMap<Address, WalletMeta>;

pub fn wallet_meta<I: IntoIterator<Item = Address>>(store: &Store, addrs: I) -> MetaMap {
    let mut out: MetaMap = addrs
        .into_iter()
        .map(|a| (a, WalletMeta::default()))
        .collect();
    if out.is_empty() {
        return out;
    }
    {
        let labels = store.labels.read();
        if !labels.is_empty() {
            for (a, m) in &mut out {
                m.label = labels.get(a).cloned();
            }
        }
    }
    {
        let whales = store.whales.read();
        for (a, m) in &mut out {
            m.tags = whales.tags_of(a);
        }
    }
    out
}

#[derive(Clone, Debug, Serialize)]
pub struct Labeled<T> {
    #[serde(flatten)]
    pub item: T,
    pub label: Option<Arc<str>>,
    pub tags: Tags,
}

impl<T> Labeled<T> {
    #[must_use]
    pub fn new(item: T, meta: Option<&WalletMeta>) -> Self {
        let meta = meta.cloned().unwrap_or_default();
        Self {
            item,
            label: meta.label,
            tags: meta.tags,
        }
    }
}

pub fn label_all<T>(store: &Store, items: Vec<T>, addr: impl Fn(&T) -> Address) -> Vec<Labeled<T>> {
    let meta = wallet_meta(store, items.iter().map(&addr));
    items
        .into_iter()
        .map(|it| {
            let m = meta.get(&addr(&it));
            Labeled::new(it, m)
        })
        .collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeOut {
    #[serde(flatten)]
    pub trade: Trade,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buyer_label: Option<Option<Arc<str>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buyer_tags: Option<Tags>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seller_label: Option<Option<Arc<str>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seller_tags: Option<Tags>,
}

#[must_use]
pub fn label_trades(store: &Store, trades: Vec<Trade>) -> Vec<TradeOut> {
    let meta = wallet_meta(
        store,
        trades
            .iter()
            .flat_map(|t| [t.buyer, t.seller].into_iter().flatten()),
    );
    let get = |a: Option<Address>| a.map(|a| meta.get(&a).cloned().unwrap_or_default());
    trades
        .into_iter()
        .map(|trade| {
            let b = get(trade.buyer);
            let s = get(trade.seller);
            TradeOut {
                buyer_label: b.as_ref().map(|m| m.label.clone()),
                buyer_tags: b.map(|m| m.tags),
                seller_label: s.as_ref().map(|m| m.label.clone()),
                seller_tags: s.map(|m| m.tags),
                trade,
            }
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct LiqSnapshot {
    pub items: Vec<Liquidation>,
    pub meta: MetaMap,
}

impl LiqSnapshot {
    #[must_use]
    pub fn new(store: &Store, items: Vec<Liquidation>) -> Self {
        let meta = wallet_meta(store, items.iter().filter_map(|l| l.user));
        Self { items, meta }
    }

    #[must_use]
    pub fn out<'a>(&'a self, l: &'a Liquidation) -> LiqOut<'a> {
        LiqOut {
            liquidation: l,
            meta: l.user.map(|u| self.meta.get(&u).unwrap_or(&NO_META)),
        }
    }
}

static NO_META: WalletMeta = WalletMeta {
    label: None,
    tags: Tags::empty(),
};

#[derive(Debug, Serialize)]
pub struct LiqOut<'a> {
    #[serde(flatten)]
    pub liquidation: &'a Liquidation,
    #[serde(flatten)]
    pub meta: Option<&'a WalletMeta>,
}
