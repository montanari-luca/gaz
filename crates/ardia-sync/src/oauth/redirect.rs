use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

const IO_TIMEOUT: Duration = Duration::from_millis(350);
const REQUEST_TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST_LIMIT: usize = 8192;

#[derive(Clone, Copy)]
pub(crate) struct Page {
    pub(crate) service: &'static str,
    pub(crate) host: &'static str,
    pub(crate) path: &'static str,
}

pub(crate) struct Redirect {
    page: Page,
    listener: TcpListener,
    port: u16,
}

impl Redirect {
    pub(crate) fn listen(page: Page, port: u16) -> Result<Self, String> {
        let open = || {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            io::Result::Ok(Self {
                page,
                listener,
                port,
            })
        };
        open().map_err(|_| format!("{} sign-in couldn’t open a local connection.", page.service))
    }

    pub(crate) fn address(&self) -> String {
        format!("http://{}:{}{}", self.page.host, self.port, self.page.path)
    }

    pub(crate) fn receive(
        &self,
        state: &str,
        timeout: Duration,
    ) -> Result<Zeroizing<String>, String> {
        let service = self.page.service;
        let at = Instant::now() + timeout;
        while Instant::now() < at {
            let mut stream = match accept_blocking_stream(&self.listener) {
                Ok(stream) => stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(30));
                    continue;
                }
                Err(_) => return Err(format!("{service} sign-in couldn’t receive a response.")),
            };
            if ready_for_redirect(&stream).is_err() {
                continue;
            }
            if let Some(result) = self.callback(&mut stream, state) {
                let message = if result.is_ok() {
                    format!("Return to Gaz to finish {service} setup.")
                } else {
                    format!("{service} sign-in was cancelled.")
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}",
                    message.len()
                );
                return result;
            }
            let _ = stream.write_all(
                b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            );
        }
        Err(format!("{service} sign-in timed out. Try again."))
    }

    fn callback(
        &self,
        stream: &mut TcpStream,
        state: &str,
    ) -> Option<Result<Zeroizing<String>, String>> {
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        let mut input = Zeroizing::new(Vec::new());
        let mut buffer = [0; 1024];
        while !input.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || input.len() >= REQUEST_LIMIT {
                return None;
            }
            stream.set_read_timeout(Some(remaining)).ok()?;
            let count = stream.read(&mut buffer).ok()?;
            if count == 0 {
                return None;
            }
            input.extend_from_slice(&buffer[..count]);
        }
        let request = std::str::from_utf8(&input).ok()?;
        let mut lines = request.split("\r\n");
        let first = lines.next()?;
        let target = first.strip_prefix("GET ")?.strip_suffix(" HTTP/1.1")?;
        let query = target.strip_prefix(self.page.path)?.strip_prefix('?')?;
        let host = format!("{}:{}", self.page.host, self.port);
        if !lines.take_while(|line| !line.is_empty()).any(|line| {
            line.split_once(':').is_some_and(|(key, value)| {
                key.eq_ignore_ascii_case("host") && value.trim() == host
            })
        }) {
            return None;
        }
        let mut received_state = None;
        let mut code = None;
        let mut denied = false;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "state" if received_state.is_none() => received_state = Some(value),
                "code" if code.is_none() && super::is_plain_token(&value) => {
                    code = Some(Zeroizing::new(value.into_owned()))
                }
                "error" if !denied => denied = true,
                "state" | "code" | "error" => return None,
                _ => (),
            }
        }
        if received_state.as_deref() != Some(state) {
            return None;
        }
        Some(match (denied, code) {
            (false, Some(code)) => Ok(code),
            (true, None) => Err(format!("{} sign-in was cancelled.", self.page.service)),
            _ => return None,
        })
    }
}

pub(crate) fn accept_blocking_stream(listener: &TcpListener) -> io::Result<TcpStream> {
    let (stream, _) = listener.accept()?;
    stream.set_nonblocking(false)?;
    Ok(stream)
}

fn ready_for_redirect(stream: &TcpStream) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader};

    use super::*;

    const PAGE: Page = Page {
        service: "Test",
        host: "localhost",
        path: "/back",
    };

    fn visit(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).unwrap();
        reply
    }

    fn outcome(
        requests: Vec<(String, &'static str)>,
        redirect: Redirect,
    ) -> Result<String, String> {
        let port = redirect.port;
        let browser = std::thread::spawn(move || {
            for (request, status) in requests {
                let reply = visit(port, &request);
                assert!(
                    reply.starts_with(&format!("HTTP/1.1 {status} ")),
                    "{request} got {reply}"
                );
            }
        });
        let result = redirect.receive("expected", Duration::from_secs(5));
        browser.join().unwrap();
        result.map(|code| code.to_string())
    }

    #[test]
    fn only_the_awaited_redirect_ends_the_wait() {
        let redirect = Redirect::listen(PAGE, 0).unwrap();
        let port = redirect.port;
        assert_eq!(redirect.address(), format!("http://localhost:{port}/back"));
        let get =
            |target: &str, host: &str| format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let host = format!("localhost:{port}");
        let refused = [
            get("/back?state=wrong&code=ab", &host),
            get("/back?code=ab", &host),
            get("/back?state=expected", &host),
            get("/back?state=expected&code=", &host),
            get("/back?state=expected&code=a%20b", &host),
            get("/back?state=expected&code=ab&code=cd", &host),
            get("/back?state=expected&state=expected&code=ab", &host),
            get("/back?state=expected&code=ab&error=denied", &host),
            get("/other?state=expected&code=ab", &host),
            get("/backwards?state=expected&code=ab", &host),
            get("/back?state=expected&code=ab", "example.com"),
            get("/back?state=expected&code=ab", &format!("127.0.0.1:{port}")),
            format!("POST /back?state=expected&code=ab HTTP/1.1\r\nHost: {host}\r\n\r\n"),
        ];
        let mut requests: Vec<_> = refused
            .into_iter()
            .map(|request| (request, "400"))
            .collect();
        requests.push((get("/back?state=expected&code=a%2Bb", &host), "200"));
        assert_eq!(outcome(requests, redirect).as_deref(), Ok("a+b"));
    }

    #[test]
    fn a_declined_sign_in_says_so_and_silence_times_out() {
        let redirect = Redirect::listen(PAGE, 0).unwrap();
        let declined = format!(
            "GET /back?state=expected&error=access_denied HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
            redirect.port
        );
        assert_eq!(
            outcome(vec![(declined, "200")], redirect),
            Err("Test sign-in was cancelled.".to_owned())
        );
        let silent = Redirect::listen(PAGE, 0).unwrap();
        assert_eq!(
            silent.receive("expected", Duration::from_millis(1)).err(),
            Some("Test sign-in timed out. Try again.".to_owned())
        );
        let taken = Redirect::listen(PAGE, silent.port);
        assert_eq!(
            taken.err(),
            Some("Test sign-in couldn’t open a local connection.".to_owned())
        );
    }

    #[test]
    fn a_redirect_accepted_from_the_polling_listener_reads_in_blocking_mode() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let _browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    std::thread::yield_now();
                }
                Err(error) => panic!("the browser connection never arrived: {error}"),
            }
        };
        stream.set_nonblocking(true).unwrap();
        ready_for_redirect(&stream).unwrap();
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let flags = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_GETFL) };
            assert!(flags >= 0);
            assert_eq!(flags & libc::O_NONBLOCK, 0);
        }
        #[cfg(not(unix))]
        {
            let error = (&stream).read(&mut [0]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        }
    }
}
