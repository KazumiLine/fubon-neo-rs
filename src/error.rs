//! `FubonError` 的 Display / Error impl（enum 本體在生成碼）。

use crate::FubonError;

impl std::fmt::Display for FubonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FubonError::Panic(m) => write!(f, "core panic: {m}"),
            FubonError::UnexpectedStatus { code, message } => {
                write!(f, "unexpected RustCallStatus code {code}: {message}")
            }
            FubonError::Codec(m) => write!(f, "codec error: {m}"),
            FubonError::ContractMismatch(m) => write!(f, "contract mismatch: {m}"),
            other => {
                // 官方 variant：以 Debug 的 variant 名 + 訊息呈現，
                // 對齊 C# 例外型別名 + Message 的資訊量。
                let name = format!("{other:?}");
                let name = name.split('(').next().unwrap_or("FubonError");
                write!(f, "{name}: {}", other.message())
            }
        }
    }
}

impl std::error::Error for FubonError {}
