use super::{account, draft, QUICK};
use crate::recovery::RecoveryKey;
use crate::vault::{Made, Vault, VaultKey};
use crate::{backup, Cost, Error};

const PASSWORD: &str = "correct horse battery";

fn made() -> Made {
    Vault::create(PASSWORD, QUICK, 100).unwrap()
}

#[test]
fn a_vault_opens_with_its_password_or_recovery_key_only() {
    let Made {
        mut vault,
        key,
        recovery,
    } = made();
    vault
        .put(&key, &account("GitHub", "luca", b"secret-one"), 101)
        .unwrap();
    let vault = Vault::parse(&vault.to_bytes().unwrap()).unwrap();
    for opened in [
        vault.unlock(PASSWORD).unwrap(),
        vault.unlock_with_recovery(&recovery.text()).unwrap(),
        vault
            .unlock_with_recovery(&recovery.text().to_lowercase().replace('-', " "))
            .unwrap(),
    ] {
        assert_eq!(vault.list(&opened).unwrap().accounts[0].name, "luca");
    }
    for wrong in ["", "correct horse batter", "Correct horse battery"] {
        assert_eq!(vault.unlock(wrong).err(), Some(Error::Authentication));
    }
    let other = made().recovery.text();
    assert_eq!(
        vault.unlock_with_recovery(&other).err(),
        Some(Error::Authentication)
    );
    assert_eq!(
        vault.unlock_with_recovery("nonsense").err(),
        Some(Error::Format)
    );
}

#[test]
fn nothing_readable_is_in_the_file() {
    let Made { mut vault, key, .. } = made();
    let mut saved = account("GitHub", "luca@example.com", b"very secret bytes");
    saved.sites = vec!["github.com".into()];
    vault.put(&key, &saved, 101).unwrap();
    let file = String::from_utf8(vault.to_bytes().unwrap())
        .unwrap()
        .to_lowercase();
    for word in ["github", "luca", "example", PASSWORD, "very secret"] {
        assert!(!file.contains(word), "{word}");
    }
    assert!(!file.contains(&crate::base32::encode(b"very secret bytes").to_lowercase()));
}

#[test]
fn a_password_typed_with_other_accent_bytes_still_opens() {
    let Made { vault, .. } = Vault::create("perché sì sì", QUICK, 1).unwrap();
    assert!(vault.unlock("perche\u{301} si\u{300} si\u{300}").is_ok());
}

#[test]
fn short_passwords_and_absurd_costs_are_refused() {
    assert_eq!(
        Vault::create("1234567", QUICK, 1).err(),
        Some(Error::WeakPassword)
    );
    let Made { mut vault, .. } = made();
    for cost in [
        Cost {
            memory: u32::MAX,
            ..QUICK
        },
        Cost {
            passes: 1_000_000,
            ..QUICK
        },
        Cost { lanes: 0, ..QUICK },
    ] {
        vault.keys.password.cost = cost;
        assert_eq!(vault.unlock(PASSWORD).err(), Some(Error::Format));
    }
}

#[test]
fn changing_the_password_keeps_accounts_and_the_recovery_key() {
    let Made {
        mut vault,
        key,
        recovery,
    } = made();
    vault.put(&key, &account("a", "b", b"secret"), 1).unwrap();
    vault
        .set_password(&key, "another password", QUICK, 1)
        .unwrap();
    assert_eq!(vault.unlock(PASSWORD).err(), Some(Error::Authentication));
    assert_eq!(
        vault
            .list(&vault.unlock("another password").unwrap())
            .unwrap()
            .accounts
            .len(),
        1
    );
    assert!(vault.unlock_with_recovery(&recovery.text()).is_ok());
    assert!(vault.keys.changed > 100);
    let renewed = vault.new_recovery_key(&key, 1).unwrap();
    assert!(vault.unlock_with_recovery(&recovery.text()).is_err());
    assert!(vault.unlock_with_recovery(&renewed.text()).is_ok());
}

#[test]
fn a_key_from_another_vault_changes_nothing() {
    let (Made { mut vault, .. }, Made { key: stranger, .. }) = (made(), made());
    let before = vault.clone();
    assert!(vault.check(stranger.clone()).is_err());
    assert!(vault.put(&stranger, &account("a", "b", b"s"), 1).is_err());
    assert!(vault
        .set_password(&stranger, "another password", QUICK, 1)
        .is_err());
    assert!(vault.new_recovery_key(&stranger, 1).is_err());
    assert_eq!(vault, before);
    assert!(VaultKey::from_bytes(&[0; 31]).is_err());
}

#[test]
fn moved_or_altered_records_do_not_open() {
    let Made { mut vault, key, .. } = made();
    let (one, two) = (
        account("one", "", b"secret-one"),
        account("two", "", b"secret-two"),
    );
    vault.put(&key, &one, 1).unwrap();
    vault.put(&key, &two, 1).unwrap();
    let mut swapped = vault.clone();
    let taken = swapped.accounts[&one.id].clone();
    swapped.accounts.insert(two.id.clone(), taken);
    let listing = swapped.list(&key).unwrap();
    assert_eq!(
        (listing.accounts.len(), listing.unreadable),
        (1, vec![two.id.clone()])
    );
    let sealed = vault.accounts[&one.id].sealed.clone();
    for at in 0..sealed.len() {
        let mut bytes = sealed.clone().into_bytes();
        bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
        let mut altered = vault.clone();
        altered.accounts.get_mut(&one.id).unwrap().sealed = String::from_utf8(bytes).unwrap();
        if let Ok(read) = altered.open(&key, &one.id) {
            assert_eq!(read, one);
        }
    }
}

#[test]
fn every_key_slot_is_bound_to_its_vault_and_cost() {
    let Made {
        vault, recovery, ..
    } = made();
    let mut renamed = vault.clone();
    renamed.id = crate::vault::new_id().unwrap();
    assert!(renamed.unlock(PASSWORD).is_err());
    assert!(renamed.unlock_with_recovery(&recovery.text()).is_err());
    let mut cheaper = vault.clone();
    cheaper.keys.password.cost.passes = 2;
    assert!(cheaper.unlock(PASSWORD).is_err());
}

#[test]
fn files_from_newer_versions_are_left_alone() {
    let text = String::from_utf8(made().vault.to_bytes().unwrap()).unwrap();
    let newer = text.replace("\"version\": 1", "\"version\": 2");
    assert_ne!(newer, text);
    assert_eq!(
        Vault::parse(newer.as_bytes()).err(),
        Some(Error::NewerVersion)
    );
    for broken in ["", "{}", "[]", "null", "{\"version\":0}"] {
        assert_eq!(
            Vault::parse(broken.as_bytes()).err(),
            Some(Error::Format),
            "{broken}"
        );
    }
}

#[test]
fn fields_a_newer_gaz_added_survive_an_edit() {
    let Made { mut vault, key, .. } = made();
    let mut saved = account("a", "b", b"secret");
    saved.extra.insert("icon".into(), "star".into());
    vault.put(&key, &saved, 1).unwrap();
    let mut read = vault.open(&key, &saved.id).unwrap();
    read.name = "c".into();
    vault.put(&key, &read, 2).unwrap();
    assert_eq!(vault.open(&key, &saved.id).unwrap().extra["icon"], "star");
}

#[test]
fn adding_the_same_account_twice_keeps_one_and_joins_its_sites() {
    let Made { mut vault, key, .. } = made();
    let first = vault
        .add(&key, vec![draft("GitHub", "luca", b"one")], 1)
        .unwrap();
    let again = draft("Github.com", "me", b"one").on_site("https://github.com/login");
    let second = vault
        .add(
            &key,
            vec![again.clone(), again, draft("Vercel", "luca", b"two")],
            2,
        )
        .unwrap();
    assert_eq!((first.ids.len(), first.already), (1, 0));
    assert_eq!((second.ids.len(), second.already), (1, 2));
    let known = vault.open(&key, &first.ids[0]).unwrap();
    assert_eq!(
        (known.issuer.as_str(), known.sites),
        ("GitHub", vec!["github.com".to_owned()])
    );
}

#[test]
fn two_vaults_join_into_one_in_either_direction_and_twice_over() {
    let (
        Made {
            vault: mut a,
            key: ka,
            ..
        },
        Made {
            vault: mut b,
            key: kb,
            ..
        },
    ) = (made(), made());
    a.add(
        &ka,
        vec![draft("shared", "", b"0"), draft("only a", "", b"1")],
        1,
    )
    .unwrap();
    b.add(
        &kb,
        vec![draft("shared", "", b"0"), draft("only b", "", b"2")],
        1,
    )
    .unwrap();
    let titles = |vault: &Vault, key: &VaultKey| -> Vec<String> {
        vault
            .list(key)
            .unwrap()
            .accounts
            .iter()
            .map(|a| a.title().to_owned())
            .collect()
    };
    let (mut into_a, mut into_b) = (a.clone(), b.clone());
    for _ in 0..2 {
        into_a.absorb(&ka, &b, &kb, 2).unwrap();
        into_b.absorb(&kb, &a, &ka, 2).unwrap();
    }
    assert_eq!(titles(&into_a, &ka), ["only a", "only b", "shared"]);
    assert_eq!(titles(&into_b, &kb), ["only a", "only b", "shared"]);
    let before = into_a.clone();
    assert!(into_a.absorb(&ka, &b, &ka, 3).is_err());
    assert_eq!(into_a, before);
}

#[test]
fn recovery_keys_catch_typing_mistakes() {
    let text = made().recovery.text();
    assert_eq!(text.split('-').map(str::len).collect::<Vec<_>>(), [5; 8]);
    let mut caught = 0;
    for at in text
        .char_indices()
        .filter(|(_, c)| *c != '-')
        .map(|(at, _)| at)
    {
        let mut typed = text.to_string();
        let wrong = if &typed[at..=at] == "A" { "C" } else { "A" };
        typed.replace_range(at..=at, wrong);
        caught += usize::from(RecoveryKey::parse(&typed).is_err());
    }
    assert!(caught >= 38, "{caught}");
}

#[test]
fn backups_open_only_with_their_password() {
    let mut saved = account("GitHub", "luca", b"one");
    saved.sites = vec!["github.com".into()];
    let accounts = [saved, account("Vercel", "me", b"two")];
    let file = backup::write(&accounts, PASSWORD, QUICK, 5).unwrap();
    assert!(backup::looks_like_backup(&file));
    assert!(!String::from_utf8_lossy(&file).contains("GitHub"));
    let read = backup::read(&file, PASSWORD).unwrap();
    assert_eq!(read.drafts.len(), 2);
    assert_eq!(read.drafts[0].sites, ["github.com"]);
    assert_eq!(read.drafts[1].generator, accounts[1].generator);
    assert_eq!(
        backup::read(&file, "wrong password").err(),
        Some(Error::Authentication)
    );
    assert_eq!(
        backup::write(&accounts, "short", QUICK, 5).err(),
        Some(Error::WeakPassword)
    );
    assert_eq!(
        crate::formats::read(&file).err(),
        Some(Error::EncryptedExport)
    );
}
