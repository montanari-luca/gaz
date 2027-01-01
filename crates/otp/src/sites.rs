use crate::account::Account;
use crate::{seal, services};

const LONGEST_HOST: usize = 253;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    Saved,
    KnownService,
    SameName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub id: String,
    pub fit: Fit,
}

fn is_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= LONGEST_HOST
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.len() <= 63
        })
        && host
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_'))
}

fn is_ipv4(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok()
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

fn site_of_host(host: &str) -> Option<String> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if !is_host(host) {
        return None;
    }
    if is_ipv4(host) || is_loopback(host) {
        return Some(host.to_owned());
    }
    let suffix = psl::suffix_str(host)?;
    if suffix == host {
        return None;
    }
    psl::domain_str(host).map(str::to_owned)
}

pub fn is_site(text: &str) -> bool {
    site_of_host(text).is_some_and(|site| site == text)
}

fn split_origin(origin: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = origin.split_once("://")?;
    let host = match rest.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return None,
        None => rest,
    };
    Some((scheme, host))
}

pub fn site_of_origin(origin: &str) -> Option<String> {
    let (scheme, host) = split_origin(origin)?;
    match scheme {
        "https" => site_of_host(host),
        "http" if is_loopback(host) => site_of_host(host),
        _ => None,
    }
}

pub fn site_of_address(address: &str) -> Option<String> {
    let address = address.trim().to_ascii_lowercase();
    let rest = match address.split_once("://") {
        Some(("https" | "http", rest)) => rest,
        Some(_) => return None,
        None => &address,
    };
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => host,
    };
    site_of_host(host)
}

fn plain_name(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn first_label(site: &str) -> &str {
    site.split('.').next().unwrap_or(site)
}

enum Guess {
    Sites(Vec<String>),
    Label(String),
    Nothing,
}

fn guess(account: &Account) -> Guess {
    if !account.sites.is_empty() {
        return Guess::Nothing;
    }
    let issuer = match account.issuer.is_empty() {
        true => account.name.as_str(),
        false => account.issuer.as_str(),
    };
    if let Some(domains) = services::domains(&plain_name(issuer)) {
        return Guess::Sites(domains.iter().map(|domain| (*domain).to_owned()).collect());
    }
    if issuer.contains('.') && !issuer.contains('@') {
        if let Some(site) = site_of_address(issuer) {
            return Guess::Sites(vec![site]);
        }
    }
    let label = plain_name(issuer);
    match label.len() >= 3 && label.is_ascii() && !services::owns_label(&label) {
        true => Guess::Label(label),
        false => Guess::Nothing,
    }
}

fn plain_label(site: &str) -> String {
    plain_name(first_label(site))
}

pub fn fit(account: &Account, site: &str) -> Option<Fit> {
    if account.sites.iter().any(|known| known == site) {
        return Some(Fit::Saved);
    }
    match guess(account) {
        Guess::Sites(sites) => sites
            .iter()
            .any(|known| known == site)
            .then_some(Fit::KnownService),
        Guess::Label(label) => (plain_label(site) == label).then_some(Fit::SameName),
        Guess::Nothing => None,
    }
}

pub fn known(account: &Account) -> Vec<String> {
    match guess(account) {
        Guess::Sites(sites) => sites,
        Guess::Label(_) | Guess::Nothing => account.sites.clone(),
    }
}

pub fn matches(accounts: &[Account], origin: &str) -> Vec<Match> {
    let Some(site) = site_of_origin(origin) else {
        return Vec::new();
    };
    let mut out: Vec<Match> = accounts
        .iter()
        .filter_map(|account| {
            Some(Match {
                id: account.id.clone(),
                fit: fit(account, &site)?,
            })
        })
        .collect();
    out.sort_by_key(|found| found.fit);
    let saved = out.iter().any(|found| found.fit == Fit::Saved);
    if saved {
        out.retain(|found| found.fit == Fit::Saved);
    }
    out
}

pub fn remember(account: &mut Account, origin: &str) -> bool {
    let Some(site) = site_of_origin(origin) else {
        return false;
    };
    if account.sites.contains(&site) || account.sites.len() >= crate::account::MOST_SITES {
        return false;
    }
    account.sites.push(site);
    true
}

const SITE: &str = "site";
const LABEL: &str = "label";

pub fn marks(accounts: &[Account], key: &[u8; 32]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for account in accounts {
        for site in &account.sites {
            out.push(seal::fingerprint(key, &[SITE, site]));
        }
        match guess(account) {
            Guess::Sites(sites) => out.extend(
                sites
                    .iter()
                    .map(|site| seal::fingerprint(key, &[SITE, site])),
            ),
            Guess::Label(label) => out.push(seal::fingerprint(key, &[LABEL, &label])),
            Guess::Nothing => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn is_marked(marks: &[String], key: &[u8; 32], origin: &str) -> bool {
    let Some(site) = site_of_origin(origin) else {
        return false;
    };
    let has = |mark: String| marks.binary_search(&mark).is_ok();
    has(seal::fingerprint(key, &[SITE, &site]))
        || has(seal::fingerprint(key, &[LABEL, &plain_label(&site)]))
}
