use reqwest::Method;

use super::{ASK_WAIT, CARRY_WAIT, Problem, Relay, error_code, refusal};

const LARGEST_PART: usize = 1_900_000;

impl Relay {
    pub(crate) fn put_part(&self, blob: &str, part: u64, sealed: Vec<u8>) -> Result<(), Problem> {
        if sealed.len() > LARGEST_PART {
            return Err(Problem::TooLarge);
        }
        let url = self.endpoint(&["drop", blob, &part.to_string()])?;
        self.settle(Method::PUT, url, Some(sealed), CARRY_WAIT)
    }

    pub(crate) fn part(&self, blob: &str, part: u64) -> Result<Option<Vec<u8>>, Problem> {
        self.session.admit()?;
        let url = self.endpoint(&["drop", blob, &part.to_string()])?;
        let (status, reply) = self.send(Method::GET, url, None, LARGEST_PART, CARRY_WAIT)?;
        if status.is_success() {
            return Ok(Some(reply));
        }
        let code = error_code(&reply);
        if status.as_u16() == 404 && code.as_deref() == Some("none") {
            return Ok(None);
        }
        let problem = refusal(status.as_u16(), code.as_deref());
        self.session.pause(problem);
        Err(problem)
    }

    pub(crate) fn delete_blob(&self, blob: &str) -> Result<(), Problem> {
        let url = self.endpoint(&["drop", blob])?;
        self.settle(Method::DELETE, url, None, ASK_WAIT)
    }

    pub(crate) fn place(&self) -> String {
        format!("{}/{}", self.session.address, self.chain)
    }
}
