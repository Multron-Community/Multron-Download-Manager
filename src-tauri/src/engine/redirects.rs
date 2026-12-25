use super::*;

pub(super) fn server_of(url: &str) -> Option<(String, String, Option<u16>)> {
    let u = url::Url::parse(url).ok()?;
    Some((
        u.scheme().to_string(),
        u.host_str()?.to_ascii_lowercase(),
        u.port_or_known_default(),
    ))
}

pub fn same_server(a: &str, b: &str) -> bool {
    matches!((server_of(a), server_of(b)), (Some(a), Some(b)) if a == b)
}

pub fn same_site(page: &str, target: &str) -> bool {
    let (Some((from, page, _)), Some((to, target, _))) = (server_of(page), server_of(target))
    else {
        return false;
    };
    let base = page.strip_prefix("www.").unwrap_or(&page);
    (from == to || to == "https") && (target == base || target.ends_with(&format!(".{base}")))
}

pub fn without_logins(mut headers: HeaderMap) -> HeaderMap {
    headers.remove(reqwest::header::COOKIE);
    headers.remove(reqwest::header::AUTHORIZATION);
    headers.remove(reqwest::header::PROXY_AUTHORIZATION);
    headers
}

pub fn headers_after_redirect(headers: HeaderMap, asked: &str, answered: &str) -> HeaderMap {
    if same_server(asked, answered) {
        headers
    } else {
        without_logins(headers)
    }
}

pub(super) fn app_headers(headers: &HeaderMap) -> Option<HeaderMap> {
    if headers
        .get(reqwest::header::USER_AGENT)
        .is_some_and(|v| v == APP_USER_AGENT)
    {
        return None;
    }
    let mut alt = headers.clone();
    alt.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(APP_USER_AGENT),
    );
    Some(alt)
}
