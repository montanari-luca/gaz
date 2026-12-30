use ardia_mobile_sync::SyncKeys;
use ardia_mobile_sync::relay::{RelayLost, RelayMethod, RelayReply, RelayRequest, RelayWire};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

pub struct Host {
    process: Child,
    pub address: String,
}

impl Host {
    pub fn for_keys(keys: &SyncKeys) -> Host {
        let mut hash = Vec::new();
        for byte in Sha256::digest(keys.relay_token().as_bytes()) {
            write!(hash, "{byte:02x}").unwrap();
        }
        let hash = String::from_utf8(hash).unwrap();
        let mut process = Command::new("node")
            .arg("--no-warnings")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/relay/test/serve.mjs"
            ))
            .args(["unused", &hash])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node runs the relay");
        let mut port = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut port)
            .unwrap();
        Host {
            process,
            address: format!("127.0.0.1:{}", port.trim()),
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Unreachable,
    LostReply,
    Stopped,
    Cut,
    Answer(u16, &'static str),
}

#[derive(Default)]
struct Plan {
    fault: Option<(usize, usize, Fault)>,
    sent: usize,
    asked: Vec<String>,
}

#[derive(Default)]
pub struct Loopback {
    plan: Mutex<Plan>,
}

impl Loopback {
    pub fn break_from(&self, first: usize, count: usize, fault: Fault) {
        let mut plan = self.plan.lock();
        let first = plan.sent + first;
        plan.fault = Some((first, count, fault));
    }

    pub fn heal(&self) {
        self.plan.lock().fault = None;
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.plan.lock().asked)
    }
}

fn line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    reader.read_line(&mut line).ok().filter(|read| *read > 0)?;
    Some(line.trim_end().to_owned())
}

pub fn exchange(request: &RelayRequest) -> Option<RelayReply> {
    let rest = request.url.strip_prefix("http://")?;
    let (address, path) = rest.split_once('/')?;
    let method = match request.method {
        RelayMethod::Get => "GET",
        RelayMethod::Put => "PUT",
        RelayMethod::Post => "POST",
        RelayMethod::Delete => "DELETE",
    };
    let mut head = Vec::new();
    write!(
        head,
        "{method} /{path} HTTP/1.1\r\nhost: {address}\r\nconnection: close\r\n"
    )
    .ok()?;
    if let Some(token) = &request.token {
        write!(head, "authorization: Bearer {token}\r\n").ok()?;
    }
    if let Some(device) = &request.device {
        write!(head, "x-gaz-device: {device}\r\n").ok()?;
    }
    let body = request.body.clone().unwrap_or_default();
    write!(head, "content-length: {}\r\n\r\n", body.len()).ok()?;
    let mut stream = TcpStream::connect(address).ok()?;
    stream.write_all(&head).ok()?;
    stream.write_all(&body).ok()?;
    let mut reader = BufReader::new(stream);
    let status = line(&mut reader)?.split(' ').nth(1)?.parse().ok()?;
    let (mut length, mut chunked) = (None, false);
    loop {
        let header = line(&mut reader)?.to_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(size) = header.strip_prefix("content-length:") {
            length = Some(size.trim().parse::<usize>().ok()?);
        }
        chunked |= header == "transfer-encoding: chunked";
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let size = usize::from_str_radix(&line(&mut reader)?, 16).ok()?;
            let mut chunk = vec![0; size + 2];
            reader.read_exact(&mut chunk).ok()?;
            if size == 0 {
                break;
            }
            body.extend(&chunk[..size]);
        }
    } else {
        body.resize(length?, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some(RelayReply { status, body })
}

impl RelayWire for Loopback {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayLost> {
        let fault = {
            let mut plan = self.plan.lock();
            let at = plan.sent;
            plan.sent += 1;
            let path = request.url.split("/v1/").nth(1).unwrap_or_default();
            plan.asked
                .push(path.split(['/', '?']).next().unwrap_or_default().to_owned());
            plan.fault
                .filter(|(first, count, _)| (*first..first.saturating_add(*count)).contains(&at))
                .map(|(_, _, fault)| fault)
        };
        match fault {
            Some(Fault::Unreachable) => Err(RelayLost::Unreachable),
            Some(Fault::Stopped) => Err(RelayLost::Stopped),
            Some(Fault::Answer(status, body)) => Ok(RelayReply {
                status,
                body: body.as_bytes().to_vec(),
            }),
            Some(Fault::LostReply) => {
                let _ = exchange(&request);
                Err(RelayLost::Unreachable)
            }
            Some(Fault::Cut) => {
                let mut reply = exchange(&request).ok_or(RelayLost::Unreachable)?;
                reply.body.truncate(reply.body.len() / 2);
                Ok(reply)
            }
            None => {
                let reply = exchange(&request).ok_or(RelayLost::Unreachable)?;
                if reply.body.len() as u64 > request.most_bytes {
                    return Err(RelayLost::TooLong);
                }
                Ok(reply)
            }
        }
    }
}
