//! RFC 9116 `security.txt` validation (hint only, no score impact, #1445).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Status of `/.well-known/security.txt` (or `/security.txt`) on the audited
/// origin. Purely informational — never deducts points from the security score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SecurityTxtStatus {
    /// Present, contains at least one `Contact:` and a future RFC 3339 `Expires:`.
    Valid {
        contact_count: usize,
        expires: String,
    },
    /// Present and syntactically valid, but `Expires:` is in the past.
    Expired {
        contact_count: usize,
        expires: String,
    },
    /// Present, but missing a required RFC 9116 field or containing an invalid date.
    Invalid { reason: String },
    /// Not found on the origin.
    Missing,
}

/// Parse and validate the body of a `security.txt` file against the core
/// RFC 9116 requirements (`Contact:` and RFC 3339 `Expires:`).
pub fn parse_security_txt(body: &str, now: DateTime<Utc>) -> SecurityTxtStatus {
    let mut contacts = 0usize;
    let mut expires_raw: Option<String> = None;

    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let key = name.trim().to_ascii_lowercase();
        let val = value.trim();
        match key.as_str() {
            "contact" if !val.is_empty() => contacts += 1,
            "expires" if !val.is_empty() && expires_raw.is_none() => {
                expires_raw = Some(val.to_string());
            }
            _ => {}
        }
    }

    if contacts == 0 {
        return SecurityTxtStatus::Invalid {
            reason: "missing Contact field".to_string(),
        };
    }

    let Some(expires) = expires_raw else {
        return SecurityTxtStatus::Invalid {
            reason: "missing Expires field".to_string(),
        };
    };

    let Ok(parsed) = DateTime::parse_from_rfc3339(&expires) else {
        return SecurityTxtStatus::Invalid {
            reason: format!("invalid Expires timestamp: {expires}"),
        };
    };

    if parsed.with_timezone(&Utc) < now {
        SecurityTxtStatus::Expired {
            contact_count: contacts,
            expires,
        }
    } else {
        SecurityTxtStatus::Valid {
            contact_count: contacts,
            expires,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2027-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn valid_security_txt_is_accepted() {
        let body = "\
# Security policy
Contact: mailto:security@example.com
Contact: https://example.com/security
Expires: 2028-01-01T00:00:00Z
Preferred-Languages: de, en
";
        assert_eq!(
            parse_security_txt(body, now()),
            SecurityTxtStatus::Valid {
                contact_count: 2,
                expires: "2028-01-01T00:00:00Z".to_string(),
            }
        );
    }

    #[test]
    fn expired_security_txt_is_reported() {
        let body = "Contact: mailto:sec@example.com\nExpires: 2026-06-01T00:00:00Z\n";
        assert_eq!(
            parse_security_txt(body, now()),
            SecurityTxtStatus::Expired {
                contact_count: 1,
                expires: "2026-06-01T00:00:00Z".to_string(),
            }
        );
    }

    #[test]
    fn missing_required_fields_and_bad_date_are_invalid() {
        assert!(matches!(
            parse_security_txt("Expires: 2028-01-01T00:00:00Z\n", now()),
            SecurityTxtStatus::Invalid { .. }
        ));
        assert!(matches!(
            parse_security_txt("Contact: mailto:sec@example.com\n", now()),
            SecurityTxtStatus::Invalid { .. }
        ));
        assert!(matches!(
            parse_security_txt(
                "Contact: mailto:sec@example.com\nExpires: next year\n",
                now()
            ),
            SecurityTxtStatus::Invalid { .. }
        ));
    }
}
