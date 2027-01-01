use super::KEY;
use crate::code::{Algorithm, Generator};
use crate::{base32, uri, Error};

fn generator(secret: &[u8], algorithm: Algorithm, digits: u8) -> Generator {
    Generator::new(secret.to_vec().into(), algorithm, digits, 30).unwrap()
}

#[test]
fn counter_codes_match_rfc_4226() {
    let codes = generator(b"12345678901234567890", Algorithm::Sha1, 6);
    let expected = [
        "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871",
        "520489",
    ];
    for (counter, code) in expected.iter().enumerate() {
        assert_eq!(codes.counter_code(counter as u64).as_str(), *code);
    }
}

#[test]
fn timed_codes_match_rfc_6238() {
    let long = b"1234567890".repeat(7);
    let table = [
        (59, "94287082", "46119246", "90693936"),
        (1_111_111_109, "07081804", "68084774", "25091201"),
        (1_111_111_111, "14050471", "67062674", "99943326"),
        (1_234_567_890, "89005924", "91819424", "93441116"),
        (2_000_000_000, "69279037", "90698825", "38618901"),
        (20_000_000_000, "65353130", "77737706", "47863826"),
    ];
    for (time, sha1, sha256, sha512) in table {
        for (algorithm, length, code) in [
            (Algorithm::Sha1, 20, sha1),
            (Algorithm::Sha256, 32, sha256),
            (Algorithm::Sha512, 64, sha512),
        ] {
            assert_eq!(
                generator(&long[..length], algorithm, 8)
                    .code_at(time)
                    .text
                    .as_str(),
                code
            );
        }
    }
}

#[test]
fn a_code_counts_down_to_the_next_one() {
    let codes = generator(b"12345678901234567890", Algorithm::Sha1, 6);
    let (last, next) = (codes.code_at(59), codes.code_at(60));
    assert_eq!((last.remaining, next.remaining), (1, 30));
    assert_ne!(last.text, next.text);
    assert_eq!(codes.code_at(30).text, last.text);
}

#[test]
fn base32_reads_what_people_paste() {
    for (text, bytes) in [("MZXW6===", "foo"), ("mzxw 6ytb-oi", "foobar"), ("", "")] {
        assert_eq!(base32::decode(text).unwrap().as_slice(), bytes.as_bytes());
    }
    for wrong in ["MZXW1", "MZ=XW", "é"] {
        assert_eq!(base32::decode(wrong).unwrap_err(), Error::Secret);
    }
    for length in 0..70usize {
        let bytes: Vec<u8> = (0..length).map(|i| (i * 37 + length) as u8).collect();
        assert_eq!(
            base32::decode(&base32::encode(&bytes)).unwrap().as_slice(),
            bytes
        );
    }
}

#[test]
fn setup_links_are_read_in_every_common_shape() {
    let full = uri::parse(&format!(
        "otpauth://totp/ACME%20Co:john@example.com?secret={KEY}&issuer=ACME%20Co&algorithm=SHA256&digits=8&period=60"
    ))
    .unwrap();
    assert_eq!(
        (full.issuer.as_str(), full.name.as_str()),
        ("ACME Co", "john@example.com")
    );
    assert_eq!(
        (
            full.generator.algorithm,
            full.generator.digits,
            full.generator.period
        ),
        (Algorithm::Sha256, 8, 60)
    );
    for (link, issuer, name) in [
        (
            "OTPAUTH://TOTP/GitHub:luca?SECRET=mzxw6ytboi",
            "GitHub",
            "luca",
        ),
        (
            "otpauth://totp/GitHub%3Aluca?secret=mzxw6ytboi",
            "GitHub",
            "luca",
        ),
        (
            "otpauth://totp/luca?secret=mzxw6ytboi&issuer=Vercel",
            "Vercel",
            "luca",
        ),
        ("otpauth://totp/?secret=mzxw6ytboi&issuer=A+B", "A B", ""),
        ("otpauth://totp?secret=mzxw6ytboi", "", ""),
        (
            "otpauth://totp/Old:me?secret=mzxw6ytboi&issuer=New&issuer=Newer",
            "New",
            "me",
        ),
    ] {
        let read = uri::parse(link).unwrap();
        assert_eq!(
            (read.issuer.as_str(), read.name.as_str()),
            (issuer, name),
            "{link}"
        );
        assert_eq!(read.generator.secret.as_slice(), b"foobar", "{link}");
    }
}

#[test]
fn setup_links_gaz_cannot_use_say_why() {
    for (link, reason) in [
        (
            "otpauth://hotp/a?secret=mzxw6ytboi&counter=1",
            Error::CounterBased,
        ),
        ("otpauth://totp/a?issuer=b", Error::Secret),
        ("otpauth://totp/a?secret=", Error::Secret),
        ("otpauth://totp/a?secret=mzxw6ytboi&digits=5", Error::Digits),
        (
            "otpauth://totp/a?secret=mzxw6ytboi&digits=999",
            Error::Digits,
        ),
        ("otpauth://totp/a?secret=mzxw6ytboi&period=0", Error::Period),
        (
            "otpauth://totp/a?secret=mzxw6ytboi&algorithm=MD5",
            Error::Algorithm,
        ),
        (
            "otpauth://totp/a?secret=mzxw6ytboi&encoder=steam",
            Error::Algorithm,
        ),
        ("https://example.com", Error::Format),
    ] {
        assert_eq!(uri::parse(link).unwrap_err(), reason, "{link}");
    }
}

#[test]
fn a_written_link_reads_back_the_same() {
    for (issuer, name) in [
        ("", ""),
        ("A&B=C#?", "d/e:f%"),
        ("Città", "名前+x"),
        ("Only", ""),
    ] {
        for algorithm in [Algorithm::Sha1, Algorithm::Sha256, Algorithm::Sha512] {
            let codes = Generator::new(vec![1, 2, 3, 250].into(), algorithm, 7, 45).unwrap();
            let read = uri::parse(&uri::write(issuer, name, &codes)).unwrap();
            assert_eq!((read.issuer.as_str(), read.name.as_str()), (issuer, name));
            assert_eq!(read.generator, codes);
        }
    }
}

#[test]
fn printing_a_generator_never_shows_its_secret() {
    let shown = format!("{:?}", generator(b"hunter2hunter2", Algorithm::Sha1, 6));
    assert!(
        !shown.contains("secret") && !shown.contains("104"),
        "{shown}"
    );
}

#[test]
fn a_secret_longer_than_a_hash_block_is_hashed_first() {
    use hmac::{Hmac, Mac};
    for length in [1, 63, 64, 65, 127, 128, 129, 512] {
        let secret = vec![0x5a; length];
        let expected = |digest: &[u8]| {
            let at = usize::from(digest[digest.len() - 1] & 15);
            let number = u32::from_be_bytes(digest[at..at + 4].try_into().unwrap()) & 0x7fff_ffff;
            format!("{:06}", number % 1_000_000)
        };
        let mut sha1 = Hmac::<sha1::Sha1>::new_from_slice(&secret).unwrap();
        sha1.update(&7u64.to_be_bytes());
        let mut sha512 = Hmac::<sha2::Sha512>::new_from_slice(&secret).unwrap();
        sha512.update(&7u64.to_be_bytes());
        for (algorithm, digest) in [
            (Algorithm::Sha1, sha1.finalize().into_bytes().to_vec()),
            (Algorithm::Sha512, sha512.finalize().into_bytes().to_vec()),
        ] {
            let generator = Generator::new(secret.clone().into(), algorithm, 6, 30).unwrap();
            assert_eq!(*generator.counter_code(7), expected(&digest), "{length}");
        }
    }
}
