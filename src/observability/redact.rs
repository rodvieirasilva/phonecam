use serde_json::Value;

pub const REDACTED: &str = "[REDACTED]";

const SENSITIVE_KEY_FRAGMENTS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "access_key",
    "private_key",
    "authorization",
    "cookie",
    "credential",
    "client_secret",
];

const ASSIGNMENT_KEYS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_token",
    "refresh_token",
    "client_secret",
    "authorization",
    "cookie",
    "set-cookie",
    "private_key",
    "credential",
];

/// Central, logger-level redaction for secrets and personal-data payloads.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    secrets: Vec<String>,
}

impl Redactor {
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Self {
        let mut collected: Vec<String> = secrets
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| s.chars().count() >= 4)
            .collect();
        // Longest first so a longer secret is not partially replaced by a shorter one.
        collected.sort_by_key(|s| std::cmp::Reverse(s.len()));
        collected.dedup();
        Self { secrets: collected }
    }

    pub fn is_sensitive_key(key: &str) -> bool {
        let lower = key.to_ascii_lowercase();
        SENSITIVE_KEY_FRAGMENTS
            .iter()
            .any(|fragment| lower.contains(fragment))
    }

    pub fn redact_text(&self, input: &str) -> String {
        if input.is_empty() {
            return String::new();
        }
        let mut out = redact_private_key_blocks(input);
        for secret in &self.secrets {
            if out.contains(secret) {
                out = out.replace(secret, REDACTED);
            }
        }
        out = redact_auth_scheme_tokens(&out);
        out = redact_url_userinfo(&out);
        out = redact_query_parameters(&out);
        out = redact_assignments(&out);
        out
    }

    pub fn redact_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                *text = self.redact_text(text);
            }
            Value::Array(items) => {
                for item in items {
                    self.redact_value(item);
                }
            }
            Value::Object(map) => {
                let keys: Vec<String> = map.keys().cloned().collect();
                for key in keys {
                    if Self::is_sensitive_key(&key) {
                        if let Some(slot) = map.get_mut(&key) {
                            *slot = Value::String(REDACTED.to_string());
                        }
                    } else if let Some(slot) = map.get_mut(&key) {
                        self.redact_value(slot);
                    }
                }
            }
            _ => {}
        }
    }
}

fn redact_private_key_blocks(input: &str) -> String {
    if !input.contains("PRIVATE KEY-----") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(begin) = rest.find("-----BEGIN") {
        let tail = &rest[begin..];
        if !tail.contains("PRIVATE KEY-----") {
            break;
        }
        out.push_str(&rest[..begin]);
        out.push_str(REDACTED);
        if let Some(end_marker) = tail.find("-----END") {
            if let Some(line_end) = tail[end_marker..].find('\n') {
                rest = &tail[end_marker + line_end + 1..];
            } else {
                rest = "";
            }
        } else {
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn redact_auth_scheme_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    loop {
        let lower = rest.to_ascii_lowercase();
        let next = ["bearer ", "basic "]
            .iter()
            .filter_map(|needle| lower.find(needle).map(|pos| (pos, *needle)))
            .min_by_key(|(pos, _)| *pos);
        let Some((pos, needle)) = next else {
            out.push_str(rest);
            break;
        };
        // Only match the scheme word at a token boundary.
        let boundary_ok = pos == 0
            || !rest[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if !boundary_ok {
            out.push_str(&rest[..pos + 1]);
            rest = &rest[pos + 1..];
            continue;
        }
        out.push_str(&rest[..pos]);
        out.push_str(&rest[pos..pos + needle.len()]);
        let after = &rest[pos + needle.len()..];
        let token_len = after
            .char_indices()
            .find(|(_, c)| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | '}' | ']'))
            .map(|(idx, _)| idx)
            .unwrap_or(after.len());
        if token_len > 0 {
            out.push_str(REDACTED);
        }
        rest = &after[token_len..];
    }
    out
}

fn redact_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme = scheme_pos + 3;
        out.push_str(&rest[..after_scheme]);
        let tail = &rest[after_scheme..];
        let delimiter = tail.char_indices().find(|(_, c)| {
            c.is_whitespace() || matches!(c, '@' | '/' | '?' | '#' | '"' | '\'' | ',' | ';')
        });
        match delimiter {
            Some((at_pos, '@')) => {
                out.push_str(REDACTED);
                out.push('@');
                rest = &tail[at_pos + 1..];
            }
            _ => {
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn redact_query_parameters(input: &str) -> String {
    let Some(query_start) = input.find('?') else {
        return input.to_string();
    };
    let (before, query_part) = input.split_at(query_start);
    let query_body = &query_part[1..];
    let end = query_body
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || matches!(c, '#' | '"' | '\''))
        .map(|(idx, _)| idx)
        .unwrap_or(query_body.len());
    let (params, suffix) = query_body.split_at(end);
    let mut out = String::with_capacity(input.len());
    out.push_str(before);
    out.push('?');
    let mut first = true;
    for pair in params.split('&') {
        if !first {
            out.push('&');
        }
        first = false;
        if let Some((key, value)) = pair.split_once('=') {
            out.push_str(key);
            out.push('=');
            if Redactor::is_sensitive_key(key) {
                out.push_str(REDACTED);
            } else {
                out.push_str(value);
            }
        } else {
            out.push_str(pair);
        }
    }
    out.push_str(suffix);
    out
}

fn redact_assignments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        let mut matched_key: Option<&str> = None;
        if boundary {
            for key in ASSIGNMENT_KEYS {
                let end = i + key.len();
                if end <= input.len()
                    && input.as_bytes()[i..end].eq_ignore_ascii_case(key.as_bytes())
                {
                    let next = bytes.get(end).copied();
                    let key_boundary =
                        next.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_'));
                    if key_boundary {
                        matched_key = Some(key);
                        break;
                    }
                }
            }
        }
        let Some(key) = matched_key else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        };
        let key_end = i + key.len();
        // Inspect ahead before emitting anything so a non-assignment doesn't duplicate text.
        let mut probe = key_end;
        if probe < input.len() && matches!(bytes[probe], b'"' | b'\'') {
            probe += 1;
        }
        while probe < input.len() && matches!(bytes[probe], b' ' | b'\t') {
            probe += 1;
        }
        if probe >= input.len() || !matches!(bytes[probe], b'=' | b':') {
            out.push_str(&input[i..key_end]);
            i = key_end;
            continue;
        }
        out.push_str(&input[i..key_end]);
        // Preserve an optional quote after the key and spaces before the separator.
        out.push_str(&input[key_end..probe]);
        out.push(bytes[probe] as char);
        let mut j = probe + 1;
        while j < input.len() && matches!(bytes[j], b' ' | b'\t') {
            out.push(bytes[j] as char);
            j += 1;
        }
        if j < input.len() && matches!(bytes[j], b'"' | b'\'') {
            let quote = bytes[j];
            out.push(quote as char);
            j += 1;
            let value_start = j;
            while j < input.len() && bytes[j] != quote {
                j += 1;
            }
            if j > value_start {
                out.push_str(REDACTED);
            }
            if j < input.len() {
                out.push(quote as char);
                j += 1;
            }
            i = j;
            continue;
        }
        let value_start = j;
        if key.eq_ignore_ascii_case("cookie") || key.eq_ignore_ascii_case("set-cookie") {
            while j < input.len() && !matches!(bytes[j], b'\n' | b'\r') {
                j += 1;
            }
        } else if key.eq_ignore_ascii_case("authorization") {
            // Redact the scheme token and, when present, the credential token.
            while j < input.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(bytes[j], b',' | b';' | b'&' | b'}')
            {
                j += 1;
            }
            let mut next_token = j;
            while next_token < input.len() && matches!(bytes[next_token], b' ' | b'\t') {
                next_token += 1;
            }
            if next_token > j
                && next_token < input.len()
                && !matches!(bytes[next_token], b'\n' | b'\r' | b',' | b';' | b'&' | b'}')
            {
                j = next_token;
                while j < input.len()
                    && !bytes[j].is_ascii_whitespace()
                    && !matches!(bytes[j], b',' | b';' | b'&' | b'}')
                {
                    j += 1;
                }
            }
        } else {
            while j < input.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(bytes[j], b'\n' | b'\r' | b',' | b';' | b'&' | b'}')
            {
                j += 1;
            }
        }
        if j > value_start {
            out.push_str(REDACTED);
        }
        i = j;
    }
    out
}
