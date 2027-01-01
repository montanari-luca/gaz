use super::account;
use crate::sites::{self, Fit};
use crate::{services, Account};

fn on(issuer: &str, saved: &[&str]) -> Account {
    let mut account = account(issuer, "me", issuer.as_bytes());
    account.sites = saved.iter().map(|site| (*site).to_owned()).collect();
    account
}

fn found(accounts: &[Account], origin: &str) -> Vec<(String, Fit)> {
    sites::matches(accounts, origin)
        .into_iter()
        .map(|found| {
            let account = accounts
                .iter()
                .find(|account| account.id == found.id)
                .unwrap();
            (account.issuer.clone(), found.fit)
        })
        .collect()
}

#[test]
fn a_site_is_the_part_someone_registers() {
    for (origin, site) in [
        ("https://github.com", Some("github.com")),
        ("https://auth.hostinger.com", Some("hostinger.com")),
        ("https://www.bbc.co.uk", Some("bbc.co.uk")),
        ("https://luca.github.io", Some("luca.github.io")),
        ("https://my-app.vercel.app", Some("my-app.vercel.app")),
        ("https://github.com:8443", Some("github.com")),
        ("http://localhost:3000", Some("localhost")),
        ("http://127.0.0.1:47811", Some("127.0.0.1")),
        ("http://github.com", None),
        ("http://192.168.1.10", None),
        ("https://192.168.1.10", Some("192.168.1.10")),
        ("https://co.uk", None),
        ("https://github.io", None),
        ("https://", None),
        ("https://user@github.com", None),
        ("https://github.com/path", None),
        ("https://GitHub.com", None),
        ("file://", None),
        ("null", None),
        ("chrome-extension://abcdef", None),
        ("data:text/html,x", None),
    ] {
        assert_eq!(sites::site_of_origin(origin).as_deref(), site, "{origin}");
    }
}

#[test]
fn lookalikes_never_match() {
    let accounts = [
        on("GitHub", &[]),
        on("Hostinger", &["hostinger.com"]),
        on("Vercel", &[]),
    ];
    for origin in [
        "https://github.com.evil.com",
        "https://github.xyz",
        "https://github.io",
        "https://github.github.io",
        "https://githud.com",
        "https://hostinger.net",
        "https://hostinger.com.co",
        "https://vercel.app",
        "https://vercel.vercel.app",
        "https://xn--gthub-cua.com",
        "http://github.com",
    ] {
        assert_eq!(found(&accounts, origin), [], "{origin}");
    }
}

#[test]
fn names_find_their_sites() {
    let accounts = [
        on("GitHub", &[]),
        on("Vercel", &[]),
        on("Hostinger", &[]),
        on("Name.com", &[]),
        on("Contoso", &[]),
        on("intranet.contoso.org", &[]),
    ];
    for (origin, issuer, fit) in [
        ("https://github.com", "GitHub", Fit::KnownService),
        ("https://vercel.com", "Vercel", Fit::KnownService),
        ("https://auth.hostinger.com", "Hostinger", Fit::KnownService),
        ("https://www.name.com", "Name.com", Fit::KnownService),
        ("https://login.contoso.com", "Contoso", Fit::SameName),
        ("https://x.contoso.org", "Contoso", Fit::SameName),
    ] {
        assert!(
            found(&accounts, origin).contains(&(issuer.to_owned(), fit)),
            "{origin}"
        );
    }
}

#[test]
fn a_saved_site_wins_and_stops_the_guessing() {
    let accounts = [
        on("GitHub", &[]),
        on("Work", &["github.com"]),
        on("Contoso", &["contoso.com"]),
    ];
    assert_eq!(
        found(&accounts, "https://github.com"),
        [("Work".to_owned(), Fit::Saved)]
    );
    assert_eq!(found(&accounts, "https://contoso.net"), []);
}

#[test]
fn remembering_a_site_saves_it_once() {
    let mut account = on("Something", &[]);
    assert!(sites::remember(&mut account, "https://login.example.com"));
    assert!(!sites::remember(&mut account, "https://www.example.com"));
    assert!(!sites::remember(&mut account, "http://other.com"));
    assert_eq!(account.sites, ["example.com"]);
}

#[test]
fn a_locked_vault_marks_exactly_the_sites_it_would_match() {
    let accounts = [
        on("GitHub", &[]),
        on("Contoso", &[]),
        on("Hostinger", &["hostinger.com"]),
        on("x", &["example.co.uk"]),
        on("Name.com", &[]),
    ];
    let key = [7u8; 32];
    let marks = sites::marks(&accounts, &key);
    for host in [
        "github.com",
        "github.xyz",
        "contoso.com",
        "a.contoso.dev",
        "contoso.github.io",
        "www.hostinger.com",
        "hostinger.net",
        "example.co.uk",
        "example.com",
        "name.com",
        "nothing.org",
    ] {
        let origin = format!("https://{host}");
        let open = !found(&accounts, &origin).is_empty();
        assert_eq!(sites::is_marked(&marks, &key, &origin), open, "{host}");
        assert!(!sites::is_marked(&marks, &[8u8; 32], &origin), "{host}");
    }
    assert!(marks.iter().all(|mark| !mark.contains("github")));
}

#[test]
fn the_service_list_is_tidy() {
    let mut names = Vec::new();
    for (issuers, domains) in services::all() {
        assert!(!issuers.is_empty() && !domains.is_empty());
        for domain in domains {
            assert!(sites::is_site(domain), "{domain}");
        }
        for name in issuers {
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
                "{name}"
            );
            assert!(!names.contains(name), "{name} is listed twice");
            names.push(*name);
        }
    }
}
