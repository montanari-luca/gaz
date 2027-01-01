use super::{account, Dice, KEY, QUICK};
use crate::vault::{Made, Vault};
use crate::{backup, export, formats, google, uri};

fn mutate(dice: &mut Dice, seed: &[u8]) -> Vec<u8> {
    let mut bytes = seed.to_vec();
    for _ in 0..=dice.roll(6) {
        let at = dice.roll(bytes.len());
        match dice.roll(4) {
            0 if !bytes.is_empty() => bytes[at] = dice.roll(256) as u8,
            1 => bytes.insert(at, dice.roll(256) as u8),
            2 if !bytes.is_empty() => {
                bytes.remove(at);
            }
            _ => bytes.truncate(at),
        }
    }
    bytes
}

#[test]
fn damaged_exports_never_panic() {
    let accounts = [
        account("GitHub", "luca", b"one"),
        account("Vercel", "me", b"two"),
    ];
    let google = google::write(&accounts).unwrap();
    let aegis = format!(
        r#"{{"header":{{}},"db":{{"entries":[{{"type":"totp","name":"a","issuer":"b","info":{{"secret":"{KEY}","digits":6}}}}]}}}}"#
    );
    let seeds: Vec<Vec<u8>> = vec![
        google.links[0].as_bytes().to_vec(),
        export::setup_links(&accounts).as_bytes().to_vec(),
        export::apple_csv(&accounts).as_bytes().to_vec(),
        aegis.into_bytes(),
    ];
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    for round in 0..20_000 {
        let bytes = mutate(&mut dice, &seeds[round % seeds.len()]);
        let _ = formats::read(&bytes);
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let _ = uri::parse(text);
            let _ = google::parse(text);
        }
    }
}

#[test]
fn every_short_google_payload_is_answered() {
    for a in 0..=255u8 {
        for b in 0..=255u8 {
            let mut reader = google::Reader(&[a, b]);
            match reader.number() {
                Ok(value) if a < 0x80 => assert_eq!(value, u64::from(a)),
                Ok(value) => assert_eq!(value, u64::from(a & 0x7f) | u64::from(b) << 7),
                Err(_) => assert!(a >= 0x80 && b >= 0x80),
            }
        }
    }
    for length in 1..=11 {
        let ok = google::Reader(&vec![0xff; length]).number().is_ok();
        assert!(!ok);
    }
    let mut largest = vec![0xff; 9];
    largest.push(1);
    assert_eq!(google::Reader(&largest).number(), Ok(u64::MAX));
}

#[test]
fn a_damaged_vault_never_panics_and_never_opens_wrongly() {
    let Made { mut vault, key, .. } = Vault::create("a good password", QUICK, 1).unwrap();
    let saved = account("GitHub", "luca", b"one");
    vault.put(&key, &saved, 1).unwrap();
    let (file, mut dice) = (vault.to_bytes().unwrap(), Dice(42));
    for _ in 0..4_000 {
        if let Ok(read) = Vault::parse(&mutate(&mut dice, &file)) {
            for found in read.list(&key).unwrap().accounts {
                assert_eq!(
                    (found.issuer.as_str(), &found.generator),
                    ("GitHub", &saved.generator)
                );
            }
        }
    }
}

#[test]
fn a_damaged_backup_never_opens() {
    let file = backup::write(&[account("a", "b", b"c")], "a good password", QUICK, 1).unwrap();
    let mut dice = Dice(7);
    for _ in 0..2_000 {
        if let Ok(read) = backup::read(&mutate(&mut dice, &file), "a good password") {
            assert_eq!(read.drafts.len(), 1);
            assert_eq!(read.drafts[0].issuer, "a");
        }
    }
}
