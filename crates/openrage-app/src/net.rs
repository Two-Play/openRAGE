//! HTTPS downloads: rustls with the system's certificate authorities (no
//! bundled list, no other TLS stack). Only used when the user asks for a
//! download or has the update check on.

use std::time::Duration;

use anyhow::{Result, bail};

/// How OpenRAGE introduces itself to the servers it asks (GitHub's API wants a name).
pub const USER_AGENT: &str = concat!("OpenRAGE/", env!("CARGO_PKG_VERSION"));

/// An HTTPS client that gives up after `timeout` for a whole request and refuses plain HTTP.
pub fn agent(timeout: Duration) -> Result<ureq::Agent> {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};

    let native = rustls_native_certs::load_native_certs();
    let certs: Vec<Certificate<'static>> =
        native.certs.iter().map(|c| Certificate::from_der(c.as_ref()).to_owned()).collect();
    if certs.is_empty() {
        bail!("no certificate authorities found on this system to check the download with");
    }
    Ok(ureq::Agent::config_builder()
        // A redirect or an address from downloaded data must not take a download off TLS.
        .https_only(true)
        .timeout_global(Some(timeout))
        .user_agent(USER_AGENT)
        .tls_config(TlsConfig::builder().root_certs(RootCerts::new_with_certs(&certs)).build())
        .build()
        .into())
}
