use zeroize::Zeroizing;

use crate::account::Account;
use crate::csv;

pub fn setup_links(accounts: &[Account]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(accounts.len() * 512));
    for account in accounts {
        out.push_str(&account.setup_link());
        out.push('\n');
    }
    out
}

pub fn apple_csv(accounts: &[Account]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(accounts.len() * 640 + 64));
    out.push_str("Title,URL,Username,Password,Notes,OTPAuth\n");
    for account in accounts {
        let address = account
            .sites
            .first()
            .map(|site| format!("https://{site}/"))
            .unwrap_or_default();
        csv::write_cell(&mut out, account.title());
        out.push(',');
        csv::write_cell(&mut out, &address);
        out.push(',');
        csv::write_cell(&mut out, &account.name);
        out.push_str(",,,");
        csv::write_cell(&mut out, &account.setup_link());
        out.push('\n');
    }
    out
}
