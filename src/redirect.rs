//! Renders [`SluggableError::Moved`] as a redirect to the model's current slug: the path segment
//! holding the old slug is replaced, the query string kept and the URL made absolute (the PHP twin's
//! `SlugMovedException::render`).

use laravel::http::{Method, Redirect, Request};

/// The redirect for a moved slug, or `None` (a 404) when the request isn't a GET or HEAD or its
/// path doesn't hold the old slug exactly once.
pub(crate) fn moved(request: &Request, requested: &str, current: &str, status: u16) -> Option<Redirect> {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return None;
    }
    let path = request.path();
    let segments: Vec<&str> = path.split('/').collect();
    let matches: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| decode(segment).as_deref() == Some(requested))
        .map(|(index, _)| index)
        .collect();
    let [index] = matches.as_slice() else {
        return None;
    };
    let encoded = encode(current);
    let target: Vec<&str> = segments
        .iter()
        .enumerate()
        .map(|(position, segment)| if position == *index { encoded.as_str() } else { segment })
        .collect();
    // An absolute URL on the app's origin, as PHP's `toRoute` builds: a request path starting
    // with `//` would otherwise turn into a scheme-relative, off-site `Location`.
    let mut url = format!("{}{}", laravel::url::to("/"), target.join("/"));
    if let Some(query) = request.uri().query() {
        url.push('?');
        url.push_str(query);
    }
    Some(Redirect::to(url).status(status))
}

/// Percent-decodes a path segment (`None` for invalid UTF-8 or a broken escape).
fn decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = segment.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

/// Percent-encodes everything but RFC 3986's unreserved characters.
fn encode(value: &str) -> String {
    use std::fmt::Write;

    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn round_trips_unicode_slugs() {
        assert_eq!(encode("čaj-ü"), "%C4%8Daj-%C3%BC");
        assert_eq!(decode("%C4%8Daj-%C3%BC").as_deref(), Some("čaj-ü"));
        assert_eq!(decode("%zz"), None);
        assert_eq!(decode("%C4"), None);
    }
}
