//! Centralised-exchange liquidation streams.

pub(crate) mod binance;
pub(crate) mod bybit;
pub(crate) mod okx;

/// Dated contracts (`BTCUSDT_250328`) are rejected.
pub(crate) fn base_from_concat_symbol(symbol: &str) -> Option<&str> {
    if symbol.contains('_') || symbol.contains('-') {
        return None;
    }
    let base = symbol
        .strip_suffix("USDT")
        .or_else(|| symbol.strip_suffix("USDC"))?;
    (!base.is_empty() && base.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(base)
}

pub(crate) fn base_from_okx_inst(inst_id: &str) -> Option<&str> {
    let mut parts = inst_id.split('-');
    let (base, quote, kind) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || kind != "SWAP" || !matches!(quote, "USDT" | "USDC") {
        return None;
    }
    (!base.is_empty()).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concat_symbols() {
        assert_eq!(base_from_concat_symbol("BTCUSDT"), Some("BTC"));
        assert_eq!(base_from_concat_symbol("ETHUSDC"), Some("ETH"));
        assert_eq!(base_from_concat_symbol("1000PEPEUSDT"), Some("1000PEPE"));
        assert_eq!(base_from_concat_symbol("BTCUSDT_250328"), None);
        assert_eq!(base_from_concat_symbol("BTCUSD"), None);
        assert_eq!(base_from_concat_symbol("USDT"), None);
        assert_eq!(base_from_concat_symbol("BTC-USDT"), None);
        assert_eq!(base_from_concat_symbol(""), None);
    }

    #[test]
    fn okx_ids() {
        assert_eq!(base_from_okx_inst("BTC-USDT-SWAP"), Some("BTC"));
        assert_eq!(base_from_okx_inst("ETH-USDC-SWAP"), Some("ETH"));
        assert_eq!(base_from_okx_inst("BTC-USD-SWAP"), None);
        assert_eq!(base_from_okx_inst("BTC-USDT-250328"), None);
        assert_eq!(base_from_okx_inst("BTC-USDT"), None);
        assert_eq!(base_from_okx_inst("BTC-USDT-SWAP-X"), None);
    }
}
