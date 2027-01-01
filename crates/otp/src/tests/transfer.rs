use zeroize::Zeroizing;

use super::{account, KEY};
use crate::code::Algorithm;
use crate::formats::Source;
use crate::transfer::{read, write, Handed, MOST_HANDED};
use crate::{base32, sites, Error};

const SECRET: &[u8] = b"12345678901234567890";

fn handed(title: &str, name: &str) -> Handed {
    Handed {
        title: title.to_owned(),
        issuer: String::new(),
        name: name.to_owned(),
        secret: base32::decode(KEY).unwrap(),
        algorithm: Algorithm::Sha1,
        digits: 6,
        period: 30,
        addresses: Vec::new(),
    }
}

#[test]
fn another_app_gives_codes_with_their_sites() {
    let github = Handed {
        issuer: "GitHub".to_owned(),
        addresses: vec![
            "https://github.com/login".to_owned(),
            "https://www.github.com".to_owned(),
            "ftp://github.com".to_owned(),
            "not an address".to_owned(),
        ],
        ..handed("github.com (sam)", "sam")
    };
    let found = read(vec![github, handed("Vercel", "sam@example.com")]).unwrap();
    assert_eq!(found.source, Some(Source::AnotherApp));
    let [first, second] = found.drafts.as_slice() else {
        panic!("{} drafts", found.drafts.len());
    };
    assert_eq!(
        (first.issuer.as_str(), first.name.as_str()),
        ("GitHub", "sam")
    );
    assert_eq!(first.sites, ["github.com"]);
    assert_eq!(
        (second.issuer.as_str(), second.name.as_str()),
        ("Vercel", "sam@example.com")
    );
    assert!(second.sites.is_empty());
}

#[test]
fn codes_gaz_cannot_make_are_listed_with_a_reason() {
    let bad = vec![
        Handed {
            digits: 300,
            ..handed("Long", "")
        },
        Handed {
            digits: 4,
            ..handed("Short", "")
        },
        Handed {
            period: 0,
            ..handed("Still", "")
        },
        Handed {
            secret: Zeroizing::new(Vec::new()),
            ..handed("Empty", "")
        },
    ];
    let found = read(bad).unwrap();
    assert!(found.drafts.is_empty());
    let reasons: Vec<_> = found
        .skipped
        .iter()
        .map(|skipped| (skipped.title.as_str(), skipped.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            ("Long", Error::Digits),
            ("Short", Error::Digits),
            ("Still", Error::Period),
            ("Empty", Error::Secret)
        ]
    );
}

#[test]
fn nothing_and_far_too_much_are_refused() {
    assert_eq!(read(Vec::new()).err(), Some(Error::NothingToImport));
    let many = vec![handed("a", "b"); MOST_HANDED + 1];
    assert_eq!(read(many).err(), Some(Error::TooLarge));
}

#[test]
fn what_is_handed_over_comes_back_the_same() {
    let mut accounts = vec![
        account("GitHub", "sam", SECRET),
        account("", "only a name", SECRET),
    ];
    accounts[0].sites = vec!["github.com".to_owned()];
    let back = read(write(&accounts)).unwrap();
    assert!(back.skipped.is_empty());
    for (account, draft) in accounts.iter().zip(&back.drafts) {
        assert_eq!(draft.generator, account.generator);
        assert_eq!(draft.name, account.name);
        assert_eq!(draft.sites, account.sites);
    }
    assert_eq!(back.drafts[0].issuer, "GitHub");
}

#[test]
fn an_account_knows_its_saved_sites_or_its_well_known_service() {
    let mut github = account("GitHub", "sam", SECRET);
    assert_eq!(sites::known(&github), ["github.com"]);
    github.sites = vec!["git.example.com".to_owned()];
    assert_eq!(sites::known(&github), ["git.example.com"]);
    assert!(sites::known(&account("Somebody Unknown", "sam", SECRET)).is_empty());
}
