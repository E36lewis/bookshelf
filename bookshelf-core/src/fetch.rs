use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::{redirect, StatusCode};
use serde_json::Value;

use crate::openlibrary::{read_capped, read_json, APP_AGENT, MAX_BODY_BYTES, MAX_REDIRECTS};
use crate::{Error, Result};

pub(crate) fn client(site: &'static str, timeout: Duration) -> Result<Client> {
    let policy = redirect::Policy::custom(move |attempt| {
        let ours = attempt.url().scheme() == "https"
            && attempt
                .url()
                .host_str()
                .is_some_and(|h| h == site || h.ends_with(&format!(".{site}")));
        if !ours {
            attempt.stop()
        } else if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else {
            attempt.follow()
        }
    });
    Ok(Client::builder()
        .redirect(policy)
        .https_only(true)
        .referer(false)
        .user_agent(APP_AGENT)
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .build()?)
}

pub(crate) fn json(request: RequestBuilder, source: &str) -> Result<Option<Value>> {
    let resp = request.send()?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(read_json(resp.error_for_status()?, source)?))
}

pub(crate) fn text(request: RequestBuilder, source: &str) -> Result<Option<String>> {
    let resp = request.send()?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let body = read_capped(resp.error_for_status()?, MAX_BODY_BYTES)?;
    String::from_utf8(body)
        .map(Some)
        .map_err(|_| Error::Invalid(format!("bad response from {source}: not UTF-8")))
}

pub(crate) fn cql_term(text: &str) -> String {
    let words: String = text
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    format!(
        "\"{}\"",
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text_stays_one_cql_term() {
        assert_eq!(cql_term(" der  Process "), "\"der Process\"");
        assert_eq!(cql_term("x\" or dc.title=\"y\\"), "\"x or dc.title= y\"");
        assert_eq!(cql_term("a\nb\u{0}c"), "\"a b c\"");
    }
}
