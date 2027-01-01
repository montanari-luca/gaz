use super::{account, draft, KEY};
use crate::account::Account;
use crate::code::{Algorithm, Generator};
use crate::formats::{read, Source};
use crate::{export, google, Error};

fn titles(text: &str) -> Vec<(String, String)> {
    read(text.as_bytes())
        .unwrap()
        .drafts
        .into_iter()
        .map(|draft| (draft.issuer, draft.name))
        .collect()
}

fn pair(issuer: &str, name: &str) -> (String, String) {
    (issuer.to_owned(), name.to_owned())
}

#[test]
fn apple_passwords_gives_codes_and_ignores_passwords() {
    let file = format!(
        "Title,URL,Username,Password,Notes,OTPAuth\n\
         github.com (luca),https://github.com/,luca,hunter2,\"a, \"\"note\"\"\nover two lines\",otpauth://totp/GitHub:luca?secret={KEY}&issuer=GitHub\n\
         No code,https://example.com/,me,hunter3,,\n\
         vercel.com (me),https://vercel.com/login,me,hunter4,,otpauth://totp/?secret={KEY}&digits=8\n"
    );
    let found = read(file.as_bytes()).unwrap();
    assert_eq!(found.source, Some(Source::ApplePasswords));
    assert_eq!(found.drafts.len(), 2);
    assert_eq!(found.drafts[0].issuer, "GitHub");
    assert_eq!(found.drafts[0].sites, ["github.com"]);
    assert_eq!(
        (
            found.drafts[1].issuer.as_str(),
            found.drafts[1].name.as_str()
        ),
        ("vercel.com", "me")
    );
    assert_eq!(found.drafts[1].sites, ["vercel.com"]);
    assert!(!format!("{found:?}").contains("hunter"));
}

#[test]
fn an_apple_export_without_codes_says_there_is_nothing() {
    let file = "Title,URL,Username,Password,Notes,OTPAuth\r\na,https://a.com/,b,c,,\r\n";
    assert_eq!(read(file.as_bytes()).err(), Some(Error::NothingToImport));
}

#[test]
fn aegis_plain_and_encrypted() {
    let file = format!(
        r#"{{"version":1,"header":{{"slots":null,"params":null}},"db":{{"version":3,"entries":[
        {{"type":"totp","uuid":"1","name":"luca","issuer":"GitHub","note":"","info":{{"secret":"{KEY}","algo":"SHA256","digits":8,"period":60}}}},
        {{"type":"hotp","uuid":"2","name":"old","issuer":"Bank","info":{{"secret":"{KEY}","algo":"SHA1","digits":6,"counter":3}}}},
        {{"type":"steam","uuid":"3","name":"me","issuer":"Steam","info":{{"secret":"{KEY}","algo":"SHA1","digits":5,"period":30}}}}]}}}}"#
    );
    let found = read(file.as_bytes()).unwrap();
    assert_eq!(found.drafts.len(), 1);
    assert_eq!(found.drafts[0].generator.algorithm, Algorithm::Sha256);
    let skipped: Vec<_> = found
        .skipped
        .iter()
        .map(|s| (s.title.as_str(), s.reason))
        .collect();
    assert_eq!(
        skipped,
        [
            ("Bank (old)", Error::CounterBased),
            ("Steam (me)", Error::Algorithm)
        ]
    );
    let sealed = r#"{"version":1,"header":{"slots":[{}],"params":{}},"db":"b64"}"#;
    assert_eq!(read(sealed.as_bytes()).err(), Some(Error::EncryptedExport));
}

#[test]
fn two_fas_plain_and_encrypted() {
    let file = format!(
        r#"{{"schemaVersion":4,"groups":[],"services":[
        {{"name":"GitHub","secret":"{KEY}","otp":{{"label":"GitHub:luca","account":"luca","issuer":"GitHub","digits":6,"period":30,"algorithm":"SHA1","tokenType":"TOTP","source":"Link"}}}},
        {{"name":"Typed","secret":"{KEY}","otp":{{"source":"Manual"}}}}]}}"#
    );
    assert_eq!(titles(&file), [pair("GitHub", "luca"), pair("Typed", "")]);
    let sealed = r#"{"schemaVersion":4,"services":[],"servicesEncrypted":"a:b:c"}"#;
    assert_eq!(read(sealed.as_bytes()).err(), Some(Error::EncryptedExport));
}

#[test]
fn bitwarden_json_csv_and_encrypted() {
    let file = format!(
        r#"{{"encrypted":false,"items":[
        {{"name":"GitHub","type":1,"login":{{"username":"luca","totp":"{KEY}","uris":[{{"match":null,"uri":"https://github.com/login"}}]}}}},
        {{"name":"No code","type":1,"login":{{"username":"x","totp":null}}}},
        {{"name":"Card","type":3}},
        {{"name":"Steam","type":1,"login":{{"username":"me","totp":"steam://{KEY}"}}}}]}}"#
    );
    let found = read(file.as_bytes()).unwrap();
    assert_eq!((found.drafts.len(), found.skipped.len()), (1, 1));
    assert_eq!(found.drafts[0].sites, ["github.com"]);
    let table =
        format!("folder,favorite,type,name,login_uri,login_totp\n,,1,GitHub,,otpauth://totp/luca?secret={KEY}\n");
    assert_eq!(titles(&table), [pair("GitHub", "luca")]);
    let sealed = r#"{"encrypted":true,"passwordProtected":true,"data":"2.x"}"#;
    assert_eq!(read(sealed.as_bytes()).err(), Some(Error::EncryptedExport));
}

#[test]
fn link_lists_and_ente_exports() {
    let file = format!(
        "\u{feff}otpauth://totp/GitHub:luca?secret={KEY}&issuer=GitHub&codeDisplay=%7B%22pinned%22%3Atrue%7D\r\n\r\notpauth://hotp/Bank:me?secret={KEY}\n"
    );
    let found = read(file.as_bytes()).unwrap();
    assert_eq!(found.drafts[0].issuer, "GitHub");
    assert_eq!(
        (found.skipped[0].title.as_str(), found.skipped[0].reason),
        ("Bank:me", Error::CounterBased)
    );
    let ente =
        r#"{"version":1,"kdfParams":{"memLimit":1},"encryptedData":"x","encryptionNonce":"y"}"#;
    assert_eq!(read(ente.as_bytes()).err(), Some(Error::EncryptedExport));
}

#[test]
fn google_exports_published_by_another_project_read() {
    for data in [
        "CjEKCkhlbGxvId6tvu8SGEV4YW1wbGU6YWxpY2VAZ29vZ2xlLmNvbRoHRXhhbXBsZTAC",
        "CjEKCkhlbGxvId6tvu8SGEV4YW1wbGU6YWxpY2VAZ29vZ2xlLmNvbRoHRXhhbXBsZSABKAEwAhABGAEgACjr4JKK%2B%2F%2F%2F%2F%2F8B",
    ] {
        let part = google::parse(&format!("otpauth-migration://offline?data={data}")).unwrap();
        assert_eq!((part.index, part.size), (0, 1));
        let draft = &part.imported.drafts[0];
        assert_eq!(
            (draft.issuer.as_str(), draft.name.as_str()),
            ("Example", "alice@google.com")
        );
        assert_eq!(
            crate::base32::encode(&draft.generator.secret).as_str(),
            "JBSWY3DPEHPK3PXP"
        );
    }
    assert!(google::parse("otpauth-migration://offline?data=CjEKCkhello").is_err());
}

fn many(count: usize) -> Vec<Account> {
    (0..count)
        .map(|i| {
            account(
                &format!("Service {i}"),
                &format!("user:{i}"),
                format!("secret {i}").as_bytes(),
            )
        })
        .collect()
}

#[test]
fn a_google_export_reads_back_in_any_order() {
    for count in [1, 10, 11, 35] {
        let accounts = many(count);
        let written = google::write(&accounts).unwrap();
        assert_eq!(written.links.len(), count.div_ceil(google::PER_PART));
        let mut joiner = google::Joiner::default();
        for link in written.links.iter().rev().chain(written.links.first()) {
            joiner.add(google::parse(link).unwrap());
        }
        assert!(joiner.is_complete());
        let read = joiner.finish();
        assert_eq!(read.drafts.len(), count);
        for (draft, account) in read.drafts.iter().zip(&accounts) {
            assert_eq!(
                (&draft.issuer, &draft.name),
                (&account.issuer, &account.name)
            );
            assert_eq!(draft.generator, account.generator);
        }
    }
}

#[test]
fn an_incomplete_google_export_says_how_many_parts_are_missing() {
    let written = google::write(&many(25)).unwrap();
    let file = format!("{}\n{}\n", *written.links[2], *written.links[0]);
    let read = read(file.as_bytes()).unwrap();
    assert_eq!((read.drafts.len(), read.parts_missing), (15, 1));
}

#[test]
fn a_part_of_another_google_export_starts_over() {
    let (first, second) = (
        google::write(&many(25)).unwrap(),
        google::write(&many(12)).unwrap(),
    );
    let mut joiner = google::Joiner::default();
    joiner.add(google::parse(&first.links[0]).unwrap());
    let progress = joiner.add(google::parse(&second.links[1]).unwrap());
    assert_eq!((progress.have, progress.of), (1, 2));
}

#[test]
fn google_is_told_nothing_it_cannot_hold() {
    let mut odd = many(3);
    odd[0].generator.period = 60;
    odd[1].generator.digits = 7;
    let written = google::write(&odd).unwrap();
    assert_eq!(written.links.len(), 1);
    let reasons: Vec<_> = written.skipped.iter().map(|s| s.reason).collect();
    assert_eq!(reasons, [Error::Period, Error::Digits]);
}

#[test]
fn every_readable_export_comes_back_the_same() {
    let mut accounts = many(3);
    accounts[0].issuer = "Comma, \"quote\"; Inc".into();
    accounts[0].sites = vec!["github.com".into()];
    accounts[1].generator = Generator::new(vec![9; 40].into(), Algorithm::Sha512, 8, 60).unwrap();
    for text in [export::setup_links(&accounts), export::apple_csv(&accounts)] {
        let read = read(text.as_bytes()).unwrap();
        assert_eq!(read.drafts.len(), 3);
        for (draft, account) in read.drafts.iter().zip(&accounts) {
            assert_eq!(
                (&draft.issuer, &draft.name),
                (&account.issuer, &account.name)
            );
            assert_eq!(draft.generator, account.generator);
        }
    }
    assert_eq!(
        read(export::apple_csv(&accounts).as_bytes())
            .unwrap()
            .drafts[0]
            .sites,
        ["github.com"]
    );
}

#[test]
fn files_that_are_not_exports_are_named_as_such() {
    for (file, reason) in [
        ("", Error::NothingToImport),
        ("hello", Error::Format),
        ("{\"a\":1}", Error::Format),
        ("{", Error::Format),
        ("name,password\na,b", Error::Format),
        ("{\"items\":[]}", Error::NothingToImport),
    ] {
        assert_eq!(read(file.as_bytes()).err(), Some(reason), "{file}");
    }
    assert_eq!(read(&[0xff, 0xfe, 0x00]).err(), Some(Error::Format));
}

#[test]
fn long_and_odd_names_are_tidied() {
    let tidy = draft("  a\u{0}\n b  ", &"x".repeat(900), b"s");
    assert_eq!(tidy.issuer, "a b");
    assert_eq!(tidy.name.len(), 200);
}
