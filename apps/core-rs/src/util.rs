use chrono::Utc;
use uuid::Uuid;

pub fn now() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// How the assistant addresses its owner, from `LUMARD_USER_NAME`; `None` when unset.
pub fn user_name() -> Option<String> {
    std::env::var("LUMARD_USER_NAME")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// "Bom dia" → "Bom dia, Ana." when the owner's name is known, "Bom dia." otherwise.
pub fn addressed(greeting: &str, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{greeting}, {name}."),
        None => format!("{greeting}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_the_owner_only_when_the_name_is_known() {
        assert_eq!(addressed("Bom dia", Some("Ana")), "Bom dia, Ana.");
        assert_eq!(addressed("Bom dia", None), "Bom dia.");
    }
}
