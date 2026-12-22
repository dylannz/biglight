//! The box's own certificate, so phones can open it over https (which iOS
//! needs before a page may read the phone's motion sensors).
//!
//! The box is its own little certificate authority: the authority's key is
//! made once and kept in the data folder, and a phone trusts it once (by
//! installing it from `/api/cert/biglight.crt`). Then the box signs its own
//! server certificate for whatever names and addresses it has, and makes a
//! fresh one whenever those change (a new network at the festival) - with no
//! internet and nothing to install again.

use anyhow::Context;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use std::path::{Path, PathBuf};

/// The authority phones install, once https is running.
pub static CA: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
/// The https port, once it's running.
pub static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

/// What the phone shows when it installs the authority.
const CA_NAME: &str = "biglight light box";

pub struct Tls {
    dir: PathBuf,
    ca_key: KeyPair,
    /// The authority, as installed on phones (DER).
    pub ca_der: Vec<u8>,
}

/// A server certificate and its key, ready for rustls.
pub struct ServerCert {
    pub cert_pem: String,
    pub key_pem: String,
    pub names: Vec<String>,
}

impl Tls {
    /// Load the authority from `<data>/tls`, making it the first time.
    pub fn open(data: &Path) -> anyhow::Result<Tls> {
        let dir = data.join("tls");
        std::fs::create_dir_all(&dir)?;
        let key_path = dir.join("ca.key.pem");
        let ca_key = match std::fs::read_to_string(&key_path) {
            Ok(pem) => KeyPair::from_pem(&pem).context("reading the box's certificate key")?,
            Err(_) => {
                let key = KeyPair::generate()?;
                write_private(&key_path, &key.serialize_pem())?;
                tracing::info!("made a new certificate authority in {dir:?}");
                key
            }
        };
        // The authority is remade from the same key and the same details every
        // time, so it's the same authority the phones already trust.
        let ca_der = ca_params().self_signed(&ca_key)?.der().to_vec();
        std::fs::write(dir.join("biglight.crt"), &ca_der)?;
        Ok(Tls {
            dir,
            ca_key,
            ca_der,
        })
    }

    /// A server certificate for these names, reusing the saved one if it
    /// already covers exactly them and has a good while left.
    pub fn server(&self, names: &[String]) -> anyhow::Result<ServerCert> {
        let saved = (
            std::fs::read_to_string(self.dir.join("server.pem")),
            std::fs::read_to_string(self.dir.join("server.key.pem")),
            std::fs::read_to_string(self.dir.join("server.names")),
        );
        if let (Ok(cert_pem), Ok(key_pem), Ok(info)) = saved {
            let mut lines = info.lines();
            let until: i64 = lines.next().and_then(|l| l.parse().ok()).unwrap_or(0);
            let had: Vec<String> = lines.map(str::to_string).collect();
            let now = time::OffsetDateTime::now_utc().unix_timestamp();
            if had == names && until - now > 30 * 86_400 {
                return Ok(ServerCert {
                    cert_pem,
                    key_pem,
                    names: had,
                });
            }
        }

        let issuer = ca_params().self_signed(&self.ca_key)?;
        let key = KeyPair::generate()?;
        let mut p = CertificateParams::new(names.to_vec())?;
        let mut dn = DistinguishedName::new();
        dn.push(
            DnType::CommonName,
            names.first().cloned().unwrap_or_else(|| "biglight".into()),
        );
        p.distinguished_name = dn;
        p.is_ca = IsCa::ExplicitNoCa;
        p.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        // Apple refuses server certificates that last longer than 825 days.
        let now = time::OffsetDateTime::now_utc();
        p.not_before = now - time::Duration::days(1);
        p.not_after = now + time::Duration::days(800);
        let until = p.not_after.unix_timestamp();
        let cert = p.signed_by(&key, &issuer, &self.ca_key)?;

        let cert_pem = format!("{}{}", cert.pem(), issuer.pem());
        let key_pem = key.serialize_pem();
        std::fs::write(self.dir.join("server.pem"), &cert_pem)?;
        write_private(&self.dir.join("server.key.pem"), &key_pem)?;
        let mut info = format!("{until}\n");
        for n in names {
            info.push_str(n);
            info.push('\n');
        }
        std::fs::write(self.dir.join("server.names"), info)?;
        tracing::info!("made a certificate for {}", names.join(", "));
        Ok(ServerCert {
            cert_pem,
            key_pem,
            names: names.to_vec(),
        })
    }
}

fn ca_params() -> CertificateParams {
    let mut p = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, CA_NAME);
    dn.push(DnType::OrganizationName, "biglight");
    p.distinguished_name = dn;
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    p.not_before = rcgen::date_time_ymd(2025, 1, 1);
    p.not_after = rcgen::date_time_ymd(2045, 1, 1);
    p
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Every name a phone might use for the box: `<host>.local`, the bare host
/// name, `localhost`, and each of its addresses.
pub fn names() -> Vec<String> {
    let host = std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        })
        .map(|h| h.trim().trim_end_matches(".local").to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "biglight".into());
    let mut out = vec![format!("{host}.local"), host, "localhost".into()];
    let mut ips: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.ip().is_ipv4())
        .map(|i| i.ip().to_string())
        .collect();
    ips.sort();
    ips.dedup();
    out.extend(ips);
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_authority_stays_the_same_and_server_certificates_follow_the_names() {
        let dir = std::env::temp_dir().join(format!("biglight-tls-{}", uuid::Uuid::new_v4()));
        let tls = Tls::open(&dir).unwrap();
        let again = Tls::open(&dir).unwrap();
        assert_eq!(
            tls.ca_key.public_key_der(),
            again.ca_key.public_key_der(),
            "same authority"
        );

        let a = tls
            .server(&["ace.local".into(), "192.168.0.52".into()])
            .unwrap();
        let b = tls
            .server(&["ace.local".into(), "192.168.0.52".into()])
            .unwrap();
        assert_eq!(a.cert_pem, b.cert_pem, "kept while the names are the same");
        let c = tls
            .server(&["ace.local".into(), "10.0.0.7".into()])
            .unwrap();
        assert_ne!(a.cert_pem, c.cert_pem, "remade for a new address");
        assert!(
            c.cert_pem.matches("BEGIN CERTIFICATE").count() == 2,
            "sent with its authority"
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
