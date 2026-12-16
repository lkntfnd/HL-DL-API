//! Centralised-exchange liquidation streams.
//!
//! Coin rule for every venue: only linear contracts quoted and settled in
//! USDT or USDC are kept, and the coin is the base asset as the venue names
//! it (`BTCUSDT` -> `BTC`, `BTC-USDT-SWAP` -> `BTC`, `1000PEPEUSDT` ->
//! `1000PEPE`). Inverse (coin-margined) and dated contracts are skipped.
//! `side` is the side of the liquidated position; notional is in USD
//! (USDT/USDC counted at par).

pub(crate) mod binance;
pub(crate) mod bybit;
pub(crate) mod okx;

/// Base asset of a USDT/USDC-quoted perpetual symbol without separators,
/// e.g. `BTCUSDT`. Dated contracts (`BTCUSDT_250328`) are rejected.
pub(crate) fn base_from_concat_symbol(symbol: &str) -> Option<&str> {
    if symbol.contains('_') || symbol.contains('-') {
        return None;
    }
    let base = symbol
        .strip_suffix("USDT")
        .or_else(|| symbol.strip_suffix("USDC"))?;
    (!base.is_empty() && base.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(base)
}

/// Base asset of an OKX USDT/USDC swap id, e.g. `BTC-USDT-SWAP`.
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
