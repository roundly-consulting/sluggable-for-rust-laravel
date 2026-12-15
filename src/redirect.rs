//! Renders [`SluggableError::Moved`] as a redirect to the model's current slug: the path segment
//! holding the old slug is replaced, the query string kept and the URL made absolute (the PHP twin's
//! `SlugMovedException::render`).

use laravel::http::{Method, Redirect, Request};

/// The redirect for a moved slug, or `None` (a 404) when the request isn't a GET or HEAD or the
/// old slug can't be placed: the matched route's parameter holding it, or else the one path
/// segment equal to it.
pub(crate) fn moved(request: &Request, requested: &str, current: &str, status: u16) -> Option<Redirect> {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return None;
    }
    let path = request.path();
    let segments: Vec<&str> = path.split('/').collect();
    let (index, replacement) = match by_route(request, &segments, requested, current) {
        Some(found) => found,
        None => by_value(&segments, requested, current)?,
    };
    let target: Vec<&str> = segments
        .iter()
        .enumerate()
        .map(|(position, segment)| {
            if position == index {
                replacement.as_str()
            } else {
                segment
            }
        })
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

/// The segment of the matched route's parameter that holds the old slug, rebuilt around the new
/// one (PHP rebuilds the route with the parameter replaced): `/blog/{post}` at `/blog/blog`
/// replaces the parameter, never the static `blog`, and `page-{post}` keeps its `page-`. `None`
/// when no route matched, no single parameter holds the slug, or its segment can't be told apart.
fn by_route(request: &Request, segments: &[&str], requested: &str, current: &str) -> Option<(usize, String)> {
    let route = request.current_route()?;
    let names: Vec<&str> = route
        .params()
        .iter()
        .filter(|(_, value)| value == requested || decode(value).as_deref() == Some(requested))
        .map(|(name, _)| name.as_str())
        .collect();
    let [name] = names.as_slice() else {
        return None;
    };
    let template = format!("/{}", route.uri().trim_start_matches('/'));
    let pattern: Vec<&str> = template.split('/').collect();
    if pattern.len() != segments.len() {
        return None;
    }
    let index = pattern.iter().position(|segment| placeholder(segment) == Some(*name))?;
    let segment = pattern[index];
    let (open, close) = (segment.find('{')?, segment.find('}')?);
    Some((
        index,
        format!("{}{}{}", &segment[..open], encode(current), &segment[close + 1..]),
    ))
}

/// The parameter name of a pattern segment holding exactly one placeholder (`{post}`,
/// `{post?}`, `{post:slug}`, `page-{post}`).
fn placeholder(segment: &str) -> Option<&str> {
    if segment.matches('{').count() != 1 {
        return None;
    }
    let inner = segment.split_once('{')?.1.split_once('}')?.0;
    inner.split(':').next().map(|name| name.trim_end_matches('?'))
}

/// Without a matched route: the one path segment equal to the old slug.
fn by_value(segments: &[&str], requested: &str, current: &str) -> Option<(usize, String)> {
    let matches: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| decode(segment).as_deref() == Some(requested))
        .map(|(index, _)| index)
        .collect();
    let [index] = matches.as_slice() else {
        return None;
    };
    Some((*index, encode(current)))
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
    use super::{decode, encode, placeholder};

    #[test]
    fn round_trips_unicode_slugs() {
        assert_eq!(encode("čaj-ü"), "%C4%8Daj-%C3%BC");
        assert_eq!(decode("%C4%8Daj-%C3%BC").as_deref(), Some("čaj-ü"));
        assert_eq!(decode("%zz"), None);
        assert_eq!(decode("%C4"), None);
    }

    #[test]
    fn reads_placeholder_names() {
        assert_eq!(placeholder("{post}"), Some("post"));
        assert_eq!(placeholder("{post?}"), Some("post"));
        assert_eq!(placeholder("page-{post:slug}"), Some("post"));
        assert_eq!(placeholder("blog"), None);
        assert_eq!(placeholder("{a}-{b}"), None);
    }
}
