use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub address: Option<String>,
    pub error: Option<String>,
}

pub fn status() -> Status {
    let s = librqbit::i2p_status();
    Status {
        running: s.running,
        address: s.address,
        error: s.error,
    }
}

pub fn is_hidden(hash: &str) -> bool {
    use std::str::FromStr;
    librqbit_core::hash_id::Id20::from_str(hash).is_ok_and(|id| librqbit::i2p_only(&id.0))
}

#[cfg(test)]
pub(crate) mod tests;
