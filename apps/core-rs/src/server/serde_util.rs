use serde::{Deserialize, Deserializer};

/// Distinguishes "field absent" (outer None, don't touch) from "field present
/// as null" (Some(None), clear it) from "field present with a value" — plain
/// `Option<Option<T>>` collapses the null case into the absent case, since
/// serde's default Option deserializer treats JSON null as its own None.
/// Used on PATCH input structs for nullable-optional fields (details, company, ...).
pub fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}
