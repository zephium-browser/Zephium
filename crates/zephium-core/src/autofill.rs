//! Strongly typed Autofill & Save Manager domain rules:
//! - Exact-origin normalization & HTTPS/loopback enforcement
//! - Luhn validation, card brand detection & expiry validation (**never stores CVV/CVC**)
//! - Strict general form-field sensitivity filter
//! - Save / Update / Never state machine

use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;
use zeroize::Zeroizing;

/// Maximum byte length of a normalized origin.
pub const MAX_ORIGIN_BYTES: usize = 512;
/// Maximum byte length of a saved username or cardholder name.
pub const MAX_USERNAME_BYTES: usize = 256;
/// Maximum byte length of a saved password.
pub const MAX_PASSWORD_BYTES: usize = 4096;
/// Maximum byte length of a card nickname.
pub const MAX_CARD_NICKNAME_BYTES: usize = 64;
/// Maximum byte length of a normalized general form field key.
pub const MAX_FORM_FIELD_KEY_BYTES: usize = 64;
/// Maximum character count of a general form entry value.
pub const MAX_FORM_VALUE_CHARS: usize = 256;
/// Maximum saved logins per Space (`storage_profile`).
pub const MAX_LOGINS_PER_SPACE: usize = 4096;
/// Maximum saved cards per Space (`storage_profile`).
pub const MAX_CARDS_PER_SPACE: usize = 128;
/// Maximum saved form entries per Space (`storage_profile`).
pub const MAX_FORM_ENTRIES_PER_SPACE: usize = 2048;
/// Maximum never-save site entries per Space (`storage_profile`).
pub const MAX_NEVER_SAVE_PER_SPACE: usize = 2048;

/// Validation failures for autofill domain types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutofillError {
    InvalidOrigin(&'static str),
    InsecureOrigin,
    InvalidUsername(&'static str),
    InvalidPassword(&'static str),
    InvalidCardNumber(&'static str),
    InvalidCardExpiry(&'static str),
    InvalidCardholder(&'static str),
    InvalidNickname(&'static str),
    InvalidFormKey(&'static str),
    SensitiveOrInvalidFormValue(&'static str),
}

impl fmt::Display for AutofillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOrigin(r) => write!(f, "Invalid origin: {r}"),
            Self::InsecureOrigin => {
                f.write_str("HTTPS is required (except for localhost / 127.0.0.1)")
            }
            Self::InvalidUsername(r) => write!(f, "Invalid username: {r}"),
            Self::InvalidPassword(r) => write!(f, "Invalid password: {r}"),
            Self::InvalidCardNumber(r) => write!(f, "Invalid card number: {r}"),
            Self::InvalidCardExpiry(r) => write!(f, "Invalid expiry date: {r}"),
            Self::InvalidCardholder(r) => write!(f, "Invalid cardholder name: {r}"),
            Self::InvalidNickname(r) => write!(f, "Invalid nickname: {r}"),
            Self::InvalidFormKey(r) => write!(f, "Invalid form field key: {r}"),
            Self::SensitiveOrInvalidFormValue(r) => write!(f, "Refused form value: {r}"),
        }
    }
}

impl std::error::Error for AutofillError {}

/// Normalized exact origin (`scheme://host[:non-default-port]`), enforcing
/// HTTPS except for local loopback (`localhost`, `127.0.0.1`, `[::1]`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NormalizedOrigin(String);

impl NormalizedOrigin {
    /// Parses a full URL or origin string into a canonical exact origin.
    /// Rejects non-HTTPS remote origins, userinfo, opaque/non-HTTP(S) schemes.
    pub fn from_url(raw: &str) -> Result<Self, AutofillError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_ORIGIN_BYTES * 4 {
            return Err(AutofillError::InvalidOrigin("empty or oversized URL"));
        }
        if trimmed.bytes().any(|b| b.is_ascii_control()) {
            return Err(AutofillError::InvalidOrigin("contains control characters"));
        }
        let parsed =
            Url::parse(trimmed).map_err(|_| AutofillError::InvalidOrigin("malformed URL"))?;
        let scheme = parsed.scheme();
        if !matches!(scheme, "https" | "http") {
            return Err(AutofillError::InvalidOrigin("unsupported scheme"));
        }
        let Some(host) = parsed.host_str() else {
            return Err(AutofillError::InvalidOrigin("missing host"));
        };
        let host_lower = host.to_ascii_lowercase();
        let is_loopback = matches!(host_lower.as_str(), "localhost" | "127.0.0.1" | "[::1]");
        if scheme == "http" && !is_loopback {
            return Err(AutofillError::InsecureOrigin);
        }
        let canonical = match parsed.port() {
            Some(port) => format!("{scheme}://{host_lower}:{port}"),
            None => format!("{scheme}://{host_lower}"),
        };
        if canonical.len() > MAX_ORIGIN_BYTES {
            return Err(AutofillError::InvalidOrigin("origin exceeds length limit"));
        }
        Ok(Self(canonical))
    }

    /// Exact host string (for human display like `"Save password for example.com?"`).
    pub fn host(&self) -> String {
        Url::parse(&self.0)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| self.0.clone())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for NormalizedOrigin {
    type Error = AutofillError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_url(&value)
    }
}

impl From<NormalizedOrigin> for String {
    fn from(value: NormalizedOrigin) -> Self {
        value.0
    }
}

/// Validates a login username (may be empty for password-only forms, bounded, no NUL/newlines).
pub fn validate_username(raw: &str) -> Result<String, AutofillError> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_USERNAME_BYTES {
        return Err(AutofillError::InvalidUsername("exceeds 256 bytes"));
    }
    if trimmed.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
        return Err(AutofillError::InvalidUsername(
            "contains control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

/// Validates a non-empty password, bounded to [`MAX_PASSWORD_BYTES`].
pub fn validate_password(raw: &str) -> Result<Zeroizing<String>, AutofillError> {
    if raw.is_empty() {
        return Err(AutofillError::InvalidPassword("password cannot be empty"));
    }
    if raw.len() > MAX_PASSWORD_BYTES {
        return Err(AutofillError::InvalidPassword("exceeds 4096 bytes"));
    }
    if raw.bytes().any(|b| b == 0) {
        return Err(AutofillError::InvalidPassword("contains NUL byte"));
    }
    Ok(Zeroizing::new(raw.to_owned()))
}

/// Payment card network brand detected from the PAN prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardBrand {
    Visa,
    Mastercard,
    Amex,
    Discover,
    Jcb,
    DinersClub,
    UnionPay,
    Unknown,
}

impl CardBrand {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Visa => "visa",
            Self::Mastercard => "mastercard",
            Self::Amex => "amex",
            Self::Discover => "discover",
            Self::Jcb => "jcb",
            Self::DinersClub => "diners_club",
            Self::UnionPay => "unionpay",
            Self::Unknown => "unknown",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Visa => "Visa",
            Self::Mastercard => "Mastercard",
            Self::Amex => "American Express",
            Self::Discover => "Discover",
            Self::Jcb => "JCB",
            Self::DinersClub => "Diners Club",
            Self::UnionPay => "UnionPay",
            Self::Unknown => "Card",
        }
    }

    pub fn from_digits(digits: &str) -> Self {
        if digits.starts_with('4') {
            return Self::Visa;
        }
        if digits.starts_with("34") || digits.starts_with("37") {
            return Self::Amex;
        }
        if digits.starts_with("62") {
            return Self::UnionPay;
        }
        if let Some(p4) = digits.get(0..4).and_then(|s| s.parse::<u32>().ok()) {
            if (2221..=2720).contains(&p4) {
                return Self::Mastercard;
            }
            if (3528..=3589).contains(&p4) {
                return Self::Jcb;
            }
            if p4 == 6011 {
                return Self::Discover;
            }
        }
        if let Some(p2) = digits.get(0..2).and_then(|s| s.parse::<u32>().ok()) {
            if (51..=55).contains(&p2) {
                return Self::Mastercard;
            }
            if matches!(p2, 36 | 38 | 39) {
                return Self::DinersClub;
            }
            if p2 == 65 {
                return Self::Discover;
            }
        }
        if let Some(p3) = digits.get(0..3).and_then(|s| s.parse::<u32>().ok()) {
            if (300..=305).contains(&p3) {
                return Self::DinersClub;
            }
            if (644..=649).contains(&p3) {
                return Self::Discover;
            }
        }
        Self::Unknown
    }
}

/// Pure Luhn checksum check over ASCII digits.
pub fn luhn_valid(digits: &str) -> bool {
    if !(13..=19).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for b in digits.bytes().rev() {
        let mut d = u32::from(b - b'0');
        if double {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// Validated payment card number (PAN) held in zeroizing memory.
/// CVV/CVC is explicitly excluded by design.
pub struct ValidatedCardNumber {
    digits: Zeroizing<String>,
    last4: String,
    brand: CardBrand,
}

impl fmt::Debug for ValidatedCardNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValidatedCardNumber")
            .field("brand", &self.brand)
            .field("last4", &self.last4)
            .finish()
    }
}

impl ValidatedCardNumber {
    pub fn parse(raw: &str) -> Result<Self, AutofillError> {
        let mut digits = Zeroizing::new(String::with_capacity(19));
        for ch in raw.chars() {
            if ch.is_ascii_digit() {
                digits.push(ch);
            } else if matches!(ch, ' ' | '-') {
                continue;
            } else {
                return Err(AutofillError::InvalidCardNumber(
                    "must contain only digits, spaces, or hyphens",
                ));
            }
        }
        if !(13..=19).contains(&digits.len()) {
            return Err(AutofillError::InvalidCardNumber("must be 13–19 digits"));
        }
        if !luhn_valid(&digits) {
            return Err(AutofillError::InvalidCardNumber(
                "card number failed Luhn check",
            ));
        }
        let brand = CardBrand::from_digits(&digits);
        let last4 = digits[digits.len() - 4..].to_owned();
        Ok(Self {
            digits,
            last4,
            brand,
        })
    }

    pub fn digits(&self) -> &str {
        &self.digits
    }

    pub fn last4(&self) -> &str {
        &self.last4
    }

    pub fn brand(&self) -> CardBrand {
        self.brand
    }
}

/// Validated payment card expiration month (`1..=12`) and 4-digit year (`2000..=2100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardExpiry {
    pub month: u8,
    pub year: u16,
}

impl CardExpiry {
    pub fn new(month: u8, raw_year: u16) -> Result<Self, AutofillError> {
        if !(1..=12).contains(&month) {
            return Err(AutofillError::InvalidCardExpiry("month must be 1–12"));
        }
        let year = if raw_year < 100 {
            2000 + raw_year
        } else {
            raw_year
        };
        if !(2000..=2100).contains(&year) {
            return Err(AutofillError::InvalidCardExpiry("year out of valid range"));
        }
        Ok(Self { month, year })
    }
}

pub fn validate_cardholder_name(raw: &str) -> Result<String, AutofillError> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_USERNAME_BYTES
        || trimmed.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
    {
        return Err(AutofillError::InvalidCardholder("invalid cardholder name"));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_card_nickname(raw: &str) -> Result<String, AutofillError> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_CARD_NICKNAME_BYTES
        || trimmed.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
    {
        return Err(AutofillError::InvalidNickname(
            "nickname exceeds 64 bytes or has control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

/// Category for `autofill_never_save` site suppression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutofillNeverCategory {
    Password,
    Payment,
    Form,
}

impl AutofillNeverCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Payment => "payment",
            Self::Form => "form",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "password" => Some(Self::Password),
            "payment" => Some(Self::Payment),
            "form" => Some(Self::Form),
            _ => None,
        }
    }
}

/// Sensitive substrings that MUST NEVER be stored as general form answers.
const FORBIDDEN_FORM_KEY_PATTERNS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "passcode",
    "cc-",
    "cc_",
    "cardnumber",
    "card-number",
    "card_number",
    "cardno",
    "pan",
    "cvv",
    "cvc",
    "csc",
    "cid",
    "security-code",
    "security_code",
    "securitycode",
    "otp",
    "2fa",
    "mfa",
    "totp",
    "one-time",
    "onetime",
    "verification-code",
    "verification_code",
    "pin",
    "captcha",
    "recaptcha",
    "hcaptcha",
    "turnstile",
    "csrf",
    "xsrf",
    "token",
    "nonce",
    "secret",
    "apikey",
    "api-key",
    "api_key",
    "ssn",
    "social-security",
    "nik",
    "ktp",
    "npwp",
    "passport",
    "tax-id",
    "tax_id",
    "iban",
    "routing",
    "bank-account",
    "account-number",
    "account_number",
    "search",
    "query",
];

/// Normalizes and validates a safe general form field key.
pub fn normalize_form_field_key(raw: &str) -> Result<String, AutofillError> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err(AutofillError::InvalidFormKey("empty key"));
    }
    // Map standard semantic autocomplete tokens first.
    let canonical = match lower.as_str() {
        "email" | "e-mail" | "mail" => "email".to_owned(),
        "name" | "fullname" | "full-name" | "full_name" => "name".to_owned(),
        "given-name" | "firstname" | "first-name" | "first_name" | "fname" => {
            "given-name".to_owned()
        }
        "family-name" | "lastname" | "last-name" | "last_name" | "lname" => {
            "family-name".to_owned()
        }
        "tel" | "phone" | "telephone" | "mobile" | "tel-national" => "tel".to_owned(),
        "address-line1" | "street-address" | "address1" | "address" => "address-line1".to_owned(),
        "address-line2" | "address2" | "apt" | "suite" => "address-line2".to_owned(),
        "address-level2" | "city" | "locality" => "city".to_owned(),
        "address-level1" | "state" | "province" | "region" => "state".to_owned(),
        "postal-code" | "postal_code" | "postalcode" | "zip" | "zipcode" | "zip_code"
        | "postcode" => "postal-code".to_owned(),
        "country" | "country-name" => "country".to_owned(),
        "organization" | "company" => "organization".to_owned(),
        other => {
            let sanitized: String = other
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect();
            sanitized.trim_matches('-').to_owned()
        }
    };
    if canonical.is_empty()
        || canonical.len() > MAX_FORM_FIELD_KEY_BYTES
        || canonical == "q"
        || canonical == "s"
    {
        return Err(AutofillError::InvalidFormKey(
            "key is empty, too long, or generic search parameter",
        ));
    }
    if FORBIDDEN_FORM_KEY_PATTERNS
        .iter()
        .any(|pat| canonical.contains(pat))
    {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "sensitive or excluded field key",
        ));
    }
    Ok(canonical)
}

/// Validates a general form entry against all security & sensitivity filters.
/// Rejects password/card/CVV/OTP/2FA/CAPTCHA/CSRF/token/SSN/NIK/search/off inputs,
/// >256-char blobs, multiline values, and any accidental Luhn-valid card number.
pub fn validate_form_entry(
    raw_field_key: &str,
    raw_value: &str,
    input_type: &str,
    autocomplete: &str,
) -> Result<(String, String), AutofillError> {
    let itype = input_type.trim().to_ascii_lowercase();
    if !matches!(itype.as_str(), "" | "text" | "email" | "tel" | "url") {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "excluded input type",
        ));
    }
    let ac = autocomplete.trim().to_ascii_lowercase();
    if ac == "off"
        || ac == "false"
        || ac.contains("password")
        || ac.contains("cc-")
        || ac.contains("one-time-code")
    {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "excluded autocomplete attribute",
        ));
    }
    let key = normalize_form_field_key(raw_field_key)?;
    let value = raw_value.trim();
    if value.is_empty() {
        return Err(AutofillError::SensitiveOrInvalidFormValue("empty value"));
    }
    if value.chars().count() > MAX_FORM_VALUE_CHARS {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "value exceeds 256 characters",
        ));
    }
    if value.bytes().any(|b| b.is_ascii_control()) {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "contains control or newline characters",
        ));
    }
    // Defense-in-depth: never let a payment card PAN slip into general form history!
    let digits_only: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if (13..=19).contains(&digits_only.len()) && luhn_valid(&digits_only) {
        return Err(AutofillError::SensitiveOrInvalidFormValue(
            "looks like a payment card number",
        ));
    }
    Ok((key, value.to_owned()))
}

/// Outcome of the Save / Update / Never state machine for an observed submission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavePromptDecision {
    Ignore,
    Unchanged,
    OfferSave,
    OfferUpdate { existing_id: String },
}

/// Classifies an observed login submission against existing saved credentials
/// and the `autofill_never_save` table for one Space.
pub fn classify_login_candidate(
    save_enabled: bool,
    never_saved_for_origin: bool,
    existing_match: Option<(&str, &str)>,
    submitted_password: &str,
) -> SavePromptDecision {
    if !save_enabled || never_saved_for_origin || submitted_password.is_empty() {
        return SavePromptDecision::Ignore;
    }
    match existing_match {
        None => SavePromptDecision::OfferSave,
        Some((_, stored_password)) if stored_password == submitted_password => {
            SavePromptDecision::Unchanged
        }
        Some((existing_id, _)) => SavePromptDecision::OfferUpdate {
            existing_id: existing_id.to_owned(),
        },
    }
}

/// Classifies an observed payment card submission against existing saved cards
/// (matched by exact decrypted PAN) and the `autofill_never_save` table.
pub fn classify_card_candidate(
    save_enabled: bool,
    never_saved_for_origin: bool,
    existing_match: Option<(&str, &str, CardExpiry)>,
    submitted_cardholder: &str,
    submitted_expiry: CardExpiry,
) -> SavePromptDecision {
    if !save_enabled || never_saved_for_origin {
        return SavePromptDecision::Ignore;
    }
    match existing_match {
        None => SavePromptDecision::OfferSave,
        Some((_, stored_holder, stored_expiry))
            if stored_expiry == submitted_expiry
                && (submitted_cardholder.is_empty()
                    || stored_holder.eq_ignore_ascii_case(submitted_cardholder)) =>
        {
            SavePromptDecision::Unchanged
        }
        Some((existing_id, _, _)) => SavePromptDecision::OfferUpdate {
            existing_id: existing_id.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_matching_enforces_https_except_loopback() {
        assert_eq!(
            NormalizedOrigin::from_url("https://Login.Example.com:443/path?a=1")
                .unwrap()
                .as_str(),
            "https://login.example.com"
        );
        assert_eq!(
            NormalizedOrigin::from_url("https://app.example.com:8443/sign-in")
                .unwrap()
                .as_str(),
            "https://app.example.com:8443"
        );
        assert_eq!(
            NormalizedOrigin::from_url("http://localhost:3000/login")
                .unwrap()
                .as_str(),
            "http://localhost:3000"
        );
        assert_eq!(
            NormalizedOrigin::from_url("http://127.0.0.1:8080/auth")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:8080"
        );

        // Remote HTTP and non-HTTP schemes must be rejected.
        assert_eq!(
            NormalizedOrigin::from_url("http://example.com/login"),
            Err(AutofillError::InsecureOrigin)
        );
        assert!(NormalizedOrigin::from_url("javascript:alert(1)").is_err());
        assert!(NormalizedOrigin::from_url("file:///C:/login.html").is_err());
        assert!(NormalizedOrigin::from_url("data:text/html,hi").is_err());
    }

    #[test]
    fn card_luhn_brand_and_expiry_validation() {
        // Test Visa (standard test PAN 4242...)
        let visa = ValidatedCardNumber::parse("4242 4242 4242 4242").unwrap();
        assert_eq!(visa.brand(), CardBrand::Visa);
        assert_eq!(visa.last4(), "4242");
        assert!(!format!("{visa:?}").contains("42424242"));

        // Mastercard 5555...
        let mc = ValidatedCardNumber::parse("5555-5555-5555-4444").unwrap();
        assert_eq!(mc.brand(), CardBrand::Mastercard);
        assert_eq!(mc.last4(), "4444");

        // Amex 3782...
        let amex = ValidatedCardNumber::parse("378282246310005").unwrap();
        assert_eq!(amex.brand(), CardBrand::Amex);
        assert_eq!(amex.last4(), "0005");

        // Invalid Luhn must fail.
        assert!(ValidatedCardNumber::parse("4242 4242 4242 4243").is_err());
        // Too short must fail.
        assert!(ValidatedCardNumber::parse("424242").is_err());

        // Expiry validation and 2-digit year normalization.
        assert_eq!(
            CardExpiry::new(12, 29).unwrap(),
            CardExpiry {
                month: 12,
                year: 2029
            }
        );
        assert!(CardExpiry::new(0, 2028).is_err());
        assert!(CardExpiry::new(13, 2028).is_err());
    }

    #[test]
    fn form_sensitivity_filter_blocks_secrets_tokens_and_cards() {
        // Safe reusable form answers pass.
        assert_eq!(
            validate_form_entry("email", "alice@example.com", "email", "email").unwrap(),
            ("email".into(), "alice@example.com".into())
        );
        assert_eq!(
            validate_form_entry("first_name", "Alice", "text", "given-name").unwrap(),
            ("given-name".into(), "Alice".into())
        );
        assert_eq!(
            validate_form_entry("postal_code", "10110", "text", "postal-code").unwrap(),
            ("postal-code".into(), "10110".into())
        );

        // Sensitive fields, search, autocomplete=off, >256 chars, and Luhn PANs MUST be rejected.
        for (key, val, itype, ac) in [
            ("cvv", "123", "text", ""),
            ("cvc", "999", "text", ""),
            ("cc-csc", "456", "text", "cc-csc"),
            ("otp_code", "123456", "text", ""),
            ("2fa_token", "654321", "text", ""),
            ("totp", "111222", "text", ""),
            ("captcha", "ab12", "text", ""),
            ("csrf_token", "xyz", "text", ""),
            ("ssn", "123-45-6789", "text", ""),
            ("nik", "3171234567890001", "text", ""),
            ("q", "rust browser", "text", ""),
            ("name", "Alice", "search", ""),
            ("name", "Alice", "password", ""),
            ("name", "Alice", "text", "off"),
            ("name", "Alice", "text", "one-time-code"),
            ("notes", &"x".repeat(257), "text", ""),
            ("reference", "4242 4242 4242 4242", "text", ""),
        ] {
            assert!(
                validate_form_entry(key, val, itype, ac).is_err(),
                "must refuse ({key:?}, {val:?}, {itype:?}, {ac:?})"
            );
        }
    }

    #[test]
    fn save_update_never_state_machine() {
        assert_eq!(
            classify_login_candidate(true, false, None, "pw1"),
            SavePromptDecision::OfferSave
        );
        assert_eq!(
            classify_login_candidate(true, false, Some(("id-1", "pw1")), "pw1"),
            SavePromptDecision::Unchanged
        );
        assert_eq!(
            classify_login_candidate(true, false, Some(("id-1", "pw1")), "pw2"),
            SavePromptDecision::OfferUpdate {
                existing_id: "id-1".into()
            }
        );
        assert_eq!(
            classify_login_candidate(true, true, None, "pw1"),
            SavePromptDecision::Ignore
        );
        assert_eq!(
            classify_login_candidate(false, false, None, "pw1"),
            SavePromptDecision::Ignore
        );

        let exp1 = CardExpiry::new(5, 2028).unwrap();
        let exp2 = CardExpiry::new(6, 2030).unwrap();
        assert_eq!(
            classify_card_candidate(true, false, None, "Alice", exp1),
            SavePromptDecision::OfferSave
        );
        assert_eq!(
            classify_card_candidate(true, false, Some(("c-1", "Alice", exp1)), "alice", exp1),
            SavePromptDecision::Unchanged
        );
        assert_eq!(
            classify_card_candidate(true, false, Some(("c-1", "Alice", exp1)), "Alice", exp2),
            SavePromptDecision::OfferUpdate {
                existing_id: "c-1".into()
            }
        );
        assert_eq!(
            classify_card_candidate(true, true, None, "Alice", exp1),
            SavePromptDecision::Ignore
        );
    }
}
