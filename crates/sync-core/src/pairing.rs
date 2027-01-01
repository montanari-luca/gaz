use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use crypto::{Backend, Crypto, KEY_BYTES, NONCE_BYTES, TAG_BYTES};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::base32::base32_encode;
use crate::Error;

pub const INVITE_PREFIX: &str = "gaz-pair:1:";
pub const LONGEST_NAME: usize = 64;
pub const CODE_DIGITS: usize = 6;

const SALT: &[u8] = b"gaz-pairing/v1";
const CODES: u64 = 1_000_000;
const ASK_VERSION: u8 = 1;
const SECRET_TEXT: usize = 43;

type Bytes = [u8; KEY_BYTES];

fn random() -> Result<Zeroizing<Bytes>, Error> {
    let mut bytes = Zeroizing::new([0u8; KEY_BYTES]);
    Backend::fill_random(bytes.as_mut()).map_err(|_| Error::Random)?;
    Ok(bytes)
}

fn derive(secret: &[u8], info: &[u8]) -> Result<Zeroizing<Bytes>, Error> {
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);
    Backend::hkdf_sha256(secret, SALT, info, key.as_mut()).map_err(|_| Error::Format)?;
    Ok(key)
}

fn seal(key: &Bytes, plain: &[u8], about: &[u8]) -> Result<Vec<u8>, Error> {
    let mut nonce = [0u8; NONCE_BYTES];
    Backend::fill_random(&mut nonce).map_err(|_| Error::Random)?;
    let mut sealed = nonce.to_vec();
    sealed.extend(Backend::aes256gcm_seal(key, &nonce, about, plain).map_err(|_| Error::Format)?);
    Ok(sealed)
}

fn open(key: &Bytes, sealed: &[u8], about: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let (nonce, body) = sealed
        .split_first_chunk::<NONCE_BYTES>()
        .ok_or(Error::Format)?;
    if body.len() < TAG_BYTES {
        return Err(Error::Format);
    }
    Backend::aes256gcm_open(key, nonce, about, body).map_err(|_| Error::Authentication)
}

fn whole(message: &[u8]) -> Result<Bytes, Error> {
    message.try_into().map_err(|_| Error::Format)
}

fn digest(label: &str, parts: &[&[u8]]) -> Bytes {
    let mut text = Vec::new();
    for part in std::iter::once(label.as_bytes()).chain(parts.iter().copied()) {
        text.extend((part.len() as u64).to_be_bytes());
        text.extend(part);
    }
    Backend::sha256(&text)
}

pub fn new_mailbox() -> Result<String, Error> {
    Ok(base32_encode(&random()?[..16]))
}

#[must_use]
pub fn clean_name(name: &str) -> String {
    let mut clean = String::new();
    for scalar in name.trim().chars().filter(|scalar| !is_hidden(*scalar)) {
        if clean.len() + scalar.len_utf8() > LONGEST_NAME {
            break;
        }
        clean.push(scalar);
    }
    clean.trim().to_owned()
}

fn is_hidden(scalar: char) -> bool {
    scalar.is_control()
        || matches!(u32::from(scalar), 0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xE0000..=0xE007F)
}

pub struct Invite {
    secret: Zeroizing<Bytes>,
}

impl Invite {
    pub fn new() -> Result<Self, Error> {
        Ok(Self { secret: random()? })
    }

    #[must_use]
    pub fn code(&self, address: &str) -> Zeroizing<String> {
        let secret = Zeroizing::new(URL_SAFE_NO_PAD.encode(self.secret.as_slice()));
        let mut code = Zeroizing::new(String::with_capacity(
            INVITE_PREFIX.len() + SECRET_TEXT + 1 + address.len(),
        ));
        code.push_str(INVITE_PREFIX);
        code.push_str(&secret);
        code.push(':');
        code.push_str(address);
        code
    }

    #[must_use]
    pub fn read(code: &str) -> Option<(Self, String)> {
        let rest = code.trim().strip_prefix(INVITE_PREFIX)?;
        let (secret, address) = rest.split_once(':')?;
        if secret.len() != SECRET_TEXT || address.is_empty() || address.len() > 255 {
            return None;
        }
        let secret = Zeroizing::new(URL_SAFE_NO_PAD.decode(secret).ok()?);
        let secret = Zeroizing::new(whole(&secret).ok()?);
        Some((Self { secret }, address.to_owned()))
    }

    pub fn mailbox(&self) -> Result<String, Error> {
        Ok(base32_encode(
            &derive(self.secret.as_slice(), b"mailbox")?[..16],
        ))
    }

    pub fn seal(&self, gift: &[u8]) -> Result<Vec<u8>, Error> {
        seal(
            &*derive(self.secret.as_slice(), b"gift")?,
            gift,
            self.mailbox()?.as_bytes(),
        )
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        open(
            &*derive(self.secret.as_slice(), b"gift")?,
            sealed,
            self.mailbox()?.as_bytes(),
        )
    }
}

struct Hello {
    guest: Bytes,
    name: String,
}

impl Hello {
    fn write(&self) -> Vec<u8> {
        let mut message = vec![ASK_VERSION];
        message.extend(self.guest);
        message.extend(self.name.as_bytes());
        message
    }

    fn read(message: &[u8]) -> Result<Self, Error> {
        let (version, rest) = message.split_first().ok_or(Error::Format)?;
        let (guest, name) = rest.split_first_chunk::<KEY_BYTES>().ok_or(Error::Format)?;
        let name = std::str::from_utf8(name).map_err(|_| Error::Format)?;
        if *version != ASK_VERSION || name.is_empty() || clean_name(name) != name {
            return Err(Error::Format);
        }
        Ok(Self {
            guest: *guest,
            name: name.to_owned(),
        })
    }
}

struct Agreement<'a> {
    mailbox: &'a str,
    hello: &'a Hello,
    host: &'a Bytes,
    host_nonce: &'a Bytes,
    guest_nonce: &'a Bytes,
}

impl Agreement<'_> {
    fn settle(&self, own: &StaticSecret, other: &Bytes) -> Result<Agreed, Error> {
        let shared = own.diffie_hellman(&PublicKey::from(*other));
        if !shared.was_contributory() {
            return Err(Error::Authentication);
        }
        let hello = self.hello.write();
        let parts: [&[u8]; 5] = [
            self.mailbox.as_bytes(),
            &hello,
            self.host,
            self.host_nonce,
            self.guest_nonce,
        ];
        let [a, b, c, d, e, f, g, h, ..] = digest("code", &parts);
        let number = u64::from_be_bytes([a, b, c, d, e, f, g, h]) % CODES;
        Ok(Agreed {
            code: format!("{number:0width$}", width = CODE_DIGITS),
            key: derive(shared.as_bytes(), &digest("key", &parts))?,
            about: digest("grant", &parts),
        })
    }
}

fn promise(mailbox: &str, hello: &Hello, host: &Bytes, nonce: &Bytes) -> Bytes {
    digest("commit", &[mailbox.as_bytes(), &hello.write(), host, nonce])
}

pub struct Agreed {
    code: String,
    key: Zeroizing<Bytes>,
    about: Bytes,
}

impl Agreed {
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn seal(&self, grant: &[u8]) -> Result<Vec<u8>, Error> {
        seal(&self.key, grant, &self.about)
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        open(&self.key, sealed, &self.about)
    }
}

pub struct Guest {
    mailbox: String,
    secret: StaticSecret,
    hello: Hello,
}

impl Guest {
    pub fn new(mailbox: &str, name: &str) -> Result<Self, Error> {
        let secret = StaticSecret::from(*random()?);
        let name = clean_name(name);
        let hello = Hello {
            guest: PublicKey::from(&secret).to_bytes(),
            name: if name.is_empty() {
                "New device".to_owned()
            } else {
                name
            },
        };
        Ok(Self {
            mailbox: mailbox.to_owned(),
            secret,
            hello,
        })
    }

    #[must_use]
    pub fn ask(&self) -> Vec<u8> {
        self.hello.write()
    }

    pub fn promised(self, commit: &[u8]) -> Result<PromisedGuest, Error> {
        Ok(PromisedGuest {
            commit: whole(commit)?,
            nonce: *random()?,
            guest: self,
        })
    }
}

pub struct PromisedGuest {
    guest: Guest,
    commit: Bytes,
    nonce: Bytes,
}

impl PromisedGuest {
    #[must_use]
    pub fn nonce(&self) -> Vec<u8> {
        self.nonce.to_vec()
    }

    pub fn revealed(self, reveal: &[u8]) -> Result<Agreed, Error> {
        let (host, nonce) = reveal
            .split_first_chunk::<KEY_BYTES>()
            .ok_or(Error::Format)?;
        let nonce = whole(nonce)?;
        let Guest {
            mailbox,
            secret,
            hello,
        } = &self.guest;
        if promise(mailbox, hello, host, &nonce) != self.commit {
            return Err(Error::Authentication);
        }
        let agreement = Agreement {
            mailbox,
            hello,
            host,
            host_nonce: &nonce,
            guest_nonce: &self.nonce,
        };
        agreement.settle(secret, host)
    }
}

pub struct Host {
    mailbox: String,
    secret: StaticSecret,
    public: Bytes,
    nonce: Bytes,
    hello: Hello,
}

impl Host {
    pub fn new(mailbox: &str, ask: &[u8]) -> Result<Self, Error> {
        let hello = Hello::read(ask)?;
        let secret = StaticSecret::from(*random()?);
        Ok(Self {
            mailbox: mailbox.to_owned(),
            public: PublicKey::from(&secret).to_bytes(),
            secret,
            nonce: *random()?,
            hello,
        })
    }

    #[must_use]
    pub fn guest_name(&self) -> &str {
        &self.hello.name
    }

    #[must_use]
    pub fn commit(&self) -> Vec<u8> {
        promise(&self.mailbox, &self.hello, &self.public, &self.nonce).to_vec()
    }

    pub fn answered(self, nonce: &[u8]) -> Result<(Agreed, Vec<u8>), Error> {
        let guest_nonce = whole(nonce)?;
        let agreement = Agreement {
            mailbox: &self.mailbox,
            hello: &self.hello,
            host: &self.public,
            host_nonce: &self.nonce,
            guest_nonce: &guest_nonce,
        };
        let agreed = agreement.settle(&self.secret, &self.hello.guest)?;
        let reveal = [self.public, self.nonce].concat();
        Ok((agreed, reveal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAILBOX: &str = "abcdefghijklmnopqrstuvwxyz";

    fn meet(name: &str) -> (Agreed, Agreed) {
        let guest = Guest::new(MAILBOX, name).unwrap();
        let host = Host::new(MAILBOX, &guest.ask()).unwrap();
        let guest = guest.promised(&host.commit()).unwrap();
        let (host, reveal) = host.answered(&guest.nonce()).unwrap();
        (guest.revealed(&reveal).unwrap(), host)
    }

    #[test]
    fn both_sides_show_the_same_code_and_only_they_can_open_the_grant() {
        let (guest, host) = meet("Luca’s PC");
        assert_eq!(guest.code(), host.code());
        assert!(
            guest.code().len() == CODE_DIGITS
                && guest.code().bytes().all(|digit| digit.is_ascii_digit())
        );
        let mut grant = host.seal(b"a phrase").unwrap();
        assert_eq!(*guest.open(&grant).unwrap(), b"a phrase");
        let (stranger, _) = meet("Luca’s PC");
        assert_eq!(stranger.open(&grant).unwrap_err(), Error::Authentication);
        for at in 0..grant.len() {
            grant[at] ^= 1;
            assert_eq!(guest.open(&grant).unwrap_err(), Error::Authentication);
            grant[at] ^= 1;
        }
        assert_eq!(guest.open(&grant[..20]).unwrap_err(), Error::Format);
    }

    #[test]
    fn a_relay_in_the_middle_shows_each_side_a_different_code() {
        let mut same = 0;
        for _ in 0..200 {
            let guest = Guest::new(MAILBOX, "PC").unwrap();
            let forged = Guest::new(MAILBOX, "PC").unwrap();
            let host = Host::new(MAILBOX, &forged.ask()).unwrap();
            let forged = forged.promised(&host.commit()).unwrap();
            let (host, reveal) = host.answered(&forged.nonce()).unwrap();
            let forged = forged.revealed(&reveal).unwrap();
            assert_eq!(forged.code(), host.code());
            let middle = Host::new(MAILBOX, &guest.ask()).unwrap();
            let guest = guest.promised(&middle.commit()).unwrap();
            let (_, reveal) = middle.answered(&guest.nonce()).unwrap();
            same += usize::from(guest.revealed(&reveal).unwrap().code() == host.code());
        }
        assert_eq!(same, 0);
    }

    #[test]
    fn a_host_cannot_change_its_key_or_nonce_after_seeing_the_guests() {
        for at in 0..2 * KEY_BYTES {
            let guest = Guest::new(MAILBOX, "PC").unwrap();
            let host = Host::new(MAILBOX, &guest.ask()).unwrap();
            let guest = guest.promised(&host.commit()).unwrap();
            let (_, mut reveal) = host.answered(&guest.nonce()).unwrap();
            reveal[at] ^= 1;
            assert_eq!(guest.revealed(&reveal).err(), Some(Error::Authentication));
        }
    }

    #[test]
    fn a_changed_name_mailbox_or_key_is_noticed() {
        let guest = || Guest::new(MAILBOX, "PC").unwrap();
        let run = |guest: Guest, mailbox: &str, ask: &[u8]| {
            let host = Host::new(mailbox, ask).unwrap();
            let guest = guest.promised(&host.commit()).unwrap();
            let (_, reveal) = host.answered(&guest.nonce()).unwrap();
            guest.revealed(&reveal).err()
        };
        let one = guest();
        let ask = one.ask();
        assert_eq!(run(one, MAILBOX, &ask), None);
        let one = guest();
        let ask = [&one.ask()[..], b"2"].concat();
        assert_eq!(run(one, MAILBOX, &ask), Some(Error::Authentication));
        let one = guest();
        let ask = one.ask();
        assert_eq!(
            run(one, "bbcdefghijklmnopqrstuvwxyz", &ask),
            Some(Error::Authentication)
        );
        let mut weak = guest().ask();
        weak[1..=KEY_BYTES].fill(0);
        let host = Host::new(MAILBOX, &weak).unwrap();
        assert_eq!(host.answered(&[7; 32]).err(), Some(Error::Authentication));
    }

    #[test]
    fn odd_messages_are_refused() {
        let ask = Guest::new(MAILBOX, "PC").unwrap().ask();
        let named = |name: &[u8]| Host::new(MAILBOX, &[&ask[..=KEY_BYTES], name].concat()).err();
        assert_eq!(named(b"PC"), None);
        for name in [
            &b""[..],
            b" PC",
            b"P\nC",
            b"\xff",
            &[b'a'; LONGEST_NAME + 1],
            "PC\u{202e}".as_bytes(),
        ] {
            assert_eq!(named(name), Some(Error::Format));
        }
        assert_eq!(
            Host::new(MAILBOX, &[&[2], &ask[1..]].concat()).err(),
            Some(Error::Format)
        );
        assert_eq!(Host::new(MAILBOX, &ask[..20]).err(), Some(Error::Format));
        let guest = Guest::new(MAILBOX, "PC").unwrap();
        assert_eq!(guest.promised(&[1; 31]).err(), Some(Error::Format));
        assert_eq!(clean_name("  Luca\u{200b}’s\tPC \n"), "Luca’sPC");
        assert_eq!(clean_name(&"é".repeat(40)).len(), LONGEST_NAME);
        assert_eq!(
            Hello::read(&Guest::new(MAILBOX, "\n").unwrap().ask())
                .unwrap()
                .name,
            "New device"
        );
    }

    #[test]
    fn an_invite_reads_back_and_opens_only_its_own_gift() {
        let invite = Invite::new().unwrap();
        let code = invite.code("gaz-relay.someone.workers.dev");
        let (read, address) = Invite::read(&format!(" {} \n", *code)).unwrap();
        assert_eq!(address, "gaz-relay.someone.workers.dev");
        assert_eq!(read.mailbox(), invite.mailbox());
        assert!(crate::is_tag(&read.mailbox().unwrap()));
        let gift = invite.seal(b"a phrase").unwrap();
        assert_eq!(*read.open(&gift).unwrap(), b"a phrase");
        assert_eq!(
            Invite::new().unwrap().open(&gift).err(),
            Some(Error::Authentication)
        );
        for odd in [
            "",
            "gaz-pair:1:",
            "gaz-pair:2:x:y",
            "gaz-pair:1:short:host",
            &code[..INVITE_PREFIX.len() + SECRET_TEXT + 1],
        ] {
            assert!(Invite::read(odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn the_wire_format_stays_as_it_is() {
        let invite = Invite {
            secret: Zeroizing::new([7; KEY_BYTES]),
        };
        assert_eq!(
            *invite.code("host.dev"),
            "gaz-pair:1:BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc:host.dev"
        );
        let secret = StaticSecret::from([1; KEY_BYTES]);
        let guest = Guest {
            mailbox: MAILBOX.to_owned(),
            hello: Hello {
                guest: PublicKey::from(&secret).to_bytes(),
                name: "PC".to_owned(),
            },
            secret,
        };
        let secret = StaticSecret::from([2; KEY_BYTES]);
        let host = Host {
            mailbox: MAILBOX.to_owned(),
            public: PublicKey::from(&secret).to_bytes(),
            secret,
            nonce: [3; KEY_BYTES],
            hello: Hello::read(&guest.ask()).unwrap(),
        };
        let guest = PromisedGuest {
            commit: whole(&host.commit()).unwrap(),
            nonce: [4; KEY_BYTES],
            guest,
        };
        let (agreed, reveal) = host.answered(&guest.nonce()).unwrap();
        assert_eq!(invite.mailbox().unwrap(), "mvtdr7myqflpjpplririwnaflu");
        assert_eq!(agreed.code(), "757646");
        assert_eq!(guest.revealed(&reveal).unwrap().code(), agreed.code());
    }
}
