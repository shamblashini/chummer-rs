//! The campaigns' pictures and files in an S3-compatible bucket (AWS S3,
//! MinIO, Garage, Cloudflare R2...): `<campaign>/<hash>`.
//!
//! The server reads and writes them itself and hands them to members
//! over its own picture route, under the campaign's rules (proxied, not
//! presigned links): the bucket need not be reachable by players (a MinIO
//! beside the server on a private network is enough), a member never
//! holds a link that outlives what they may see, and the app needs no
//! change. The cost is the server's bandwidth, small at a table's scale;
//! the apps keep their copies by hash, so a picture is fetched once.
//!
//! Requests are signed with AWS Signature Version 4 (written here: two
//! hashes and an HMAC; tested against AWS's published example).

use std::fmt;
use std::io;
use std::path::Path;

use chummer_core::blob::BlobId;
use chummer_net::invite::CampaignId;
use chummer_sync::media::MediaStore;
use sha2::{Digest, Sha256};

/// Where the bucket is, and the keys to it.
#[derive(Clone, clap::Args)]
pub struct S3Config {
    /// The S3 service, e.g. https://s3.eu-central-1.amazonaws.com or
    /// http://minio:9000.
    #[arg(long = "s3-endpoint", env = "CHUMMER_S3_ENDPOINT")]
    pub endpoint: Option<String>,
    #[arg(long = "s3-bucket", env = "CHUMMER_S3_BUCKET")]
    pub bucket: Option<String>,
    #[arg(long = "s3-region", env = "CHUMMER_S3_REGION", default_value = "us-east-1")]
    pub region: String,
    #[arg(long = "s3-access-key", env = "CHUMMER_S3_ACCESS_KEY", hide_env_values = true)]
    pub access_key: Option<String>,
    #[arg(long = "s3-secret-key", env = "CHUMMER_S3_SECRET_KEY", hide_env_values = true)]
    pub secret_key: Option<String>,
    /// Bucket in the path (`<endpoint>/<bucket>/<key>`, MinIO and Garage)
    /// rather than in the host name (`<bucket>.<host>`).
    #[arg(long = "s3-path-style", env = "CHUMMER_S3_PATH_STYLE", default_value_t = true, action = clap::ArgAction::Set)]
    pub path_style: bool,
}

impl fmt::Debug for S3Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // (Never the keys.)
        f.debug_struct("S3Config").field("endpoint", &self.endpoint).field("bucket", &self.bucket).field("region", &self.region).field("path_style", &self.path_style).finish_non_exhaustive()
    }
}

impl S3Config {
    /// The settings missing, by their environment names.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut m = Vec::new();
        for (v, name) in [(&self.endpoint, "CHUMMER_S3_ENDPOINT"), (&self.bucket, "CHUMMER_S3_BUCKET"), (&self.access_key, "CHUMMER_S3_ACCESS_KEY"), (&self.secret_key, "CHUMMER_S3_SECRET_KEY")] {
            if v.as_deref().is_none_or(|s| s.trim().is_empty()) {
                m.push(name);
            }
        }
        m
    }
}

/// The bucket as a [`MediaStore`].
pub struct S3Media {
    endpoint: url::Url,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    path_style: bool,
    client: reqwest::Client,
}

impl fmt::Debug for S3Media {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3Media").field("endpoint", &self.endpoint.as_str()).field("bucket", &self.bucket).finish_non_exhaustive()
    }
}

/// A request, signed.
struct Signed {
    url: String,
    headers: Vec<(String, String)>,
}

impl S3Media {
    pub fn new(cfg: &S3Config) -> Result<S3Media, String> {
        let missing = cfg.missing();
        if !missing.is_empty() {
            return Err(format!("the media store needs {}", missing.join(", ")));
        }
        let endpoint = url::Url::parse(cfg.endpoint.as_deref().unwrap_or_default().trim()).map_err(|e| format!("CHUMMER_S3_ENDPOINT: {e}"))?;
        // reqwest is built without a crypto provider of its own: ring.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(20)).timeout(std::time::Duration::from_secs(300)).build().map_err(|e| e.to_string())?;
        Ok(S3Media {
            endpoint,
            bucket: cfg.bucket.clone().unwrap_or_default().trim().to_owned(),
            region: cfg.region.trim().to_owned(),
            access_key: cfg.access_key.clone().unwrap_or_default().trim().to_owned(),
            secret_key: cfg.secret_key.clone().unwrap_or_default().trim().to_owned(),
            path_style: cfg.path_style,
            client,
        })
    }

    /// (host, path) of object `key` (`""`: the bucket).
    fn place(&self, key: &str) -> (String, String) {
        let port = self.endpoint.port().map(|p| format!(":{p}")).unwrap_or_default();
        let host = self.endpoint.host_str().unwrap_or_default();
        let base = self.endpoint.path().trim_end_matches('/');
        if self.path_style {
            (format!("{host}{port}"), format!("{base}/{}/{}", self.bucket, key))
        } else {
            (format!("{}.{host}{port}", self.bucket), format!("{base}/{key}"))
        }
    }

    fn sign(&self, method: &str, key: &str, query: &[(&str, &str)], payload: &[u8], now: (String, String)) -> Signed {
        let (host, path) = self.place(key);
        let mut q: Vec<(String, String)> = query.iter().map(|(k, v)| (uri_encode(k, true), uri_encode(v, true))).collect();
        q.sort();
        let query = q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let hash = hex(&Sha256::digest(payload));
        let (amz_date, date) = now;
        let headers = vec![("host".to_owned(), host.clone()), ("x-amz-content-sha256".to_owned(), hash.clone()), ("x-amz-date".to_owned(), amz_date.clone())];
        let auth = sigv4(&SigInput { method, path: &uri_encode(&path, false), query: &query, headers: &headers, payload_hash: &hash, amz_date: &amz_date, date: &date, region: &self.region, access_key: &self.access_key, secret_key: &self.secret_key });
        let url = format!("{}://{host}{}{}", self.endpoint.scheme(), uri_encode(&path, false), if query.is_empty() { String::new() } else { format!("?{query}") });
        let mut out: Vec<(String, String)> = headers.into_iter().filter(|(k, _)| k != "host").collect();
        out.push(("authorization".into(), auth));
        Signed { url, headers: out }
    }

    async fn call(&self, method: reqwest::Method, key: &str, query: &[(&str, &str)], body: Vec<u8>) -> io::Result<reqwest::Response> {
        let s = self.sign(method.as_str(), key, query, &body, amz_now());
        let mut req = self.client.request(method, &s.url);
        for (k, v) in s.headers {
            req = req.header(k, v);
        }
        req.body(body).send().await.map_err(|e| io::Error::other(format!("the media store: {e}")))
    }

    /// Runs `f` to the end from synchronous code (a server's blocking
    /// task, a command).
    fn run<F: std::future::Future>(f: F) -> F::Output {
        match tokio::runtime::Handle::try_current() {
            Ok(h) => tokio::task::block_in_place(|| h.block_on(f)),
            Err(_) => tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(f),
        }
    }

    /// Makes the bucket when it is not there yet (a new MinIO).
    pub fn ensure_bucket(&self) -> Result<(), String> {
        Self::run(async {
            let r = self.call(reqwest::Method::HEAD, "", &[], Vec::new()).await.map_err(|e| e.to_string())?;
            if r.status().is_success() {
                return Ok(());
            }
            if r.status() != reqwest::StatusCode::NOT_FOUND {
                return Err(format!("the bucket {} answered {}", self.bucket, r.status()));
            }
            let r = self.call(reqwest::Method::PUT, "", &[], Vec::new()).await.map_err(|e| e.to_string())?;
            if !r.status().is_success() {
                return Err(format!("the bucket {} could not be made ({})", self.bucket, r.status()));
            }
            tracing::info!("made the bucket {}", self.bucket);
            Ok(())
        })
    }

    fn key(campaign: &CampaignId, id: &BlobId) -> String {
        format!("{campaign}/{id}")
    }
}

fn status_error(r: reqwest::Response) -> io::Error {
    io::Error::other(format!("the media store answered {}", r.status()))
}

impl MediaStore for S3Media {
    fn get(&self, campaign: &CampaignId, id: &BlobId) -> io::Result<Option<Vec<u8>>> {
        if !id.is_valid() {
            return Ok(None);
        }
        Self::run(async {
            let r = self.call(reqwest::Method::GET, &Self::key(campaign, id), &[], Vec::new()).await?;
            if r.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !r.status().is_success() {
                return Err(status_error(r));
            }
            let bytes = r.bytes().await.map_err(io::Error::other)?.to_vec();
            // A damaged copy is no copy.
            Ok((BlobId::of(&bytes) == *id).then_some(bytes))
        })
    }

    fn put(&self, campaign: &CampaignId, id: &BlobId, bytes: &[u8]) -> io::Result<()> {
        if BlobId::of(bytes) != *id {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the bytes are not those of the blob named"));
        }
        Self::run(async {
            let r = self.call(reqwest::Method::PUT, &Self::key(campaign, id), &[], bytes.to_vec()).await?;
            if !r.status().is_success() {
                return Err(status_error(r));
            }
            Ok(())
        })
    }

    fn list(&self, campaign: &CampaignId) -> io::Result<Vec<(BlobId, u64)>> {
        let prefix = format!("{campaign}/");
        Self::run(async {
            let mut out = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut q = vec![("list-type", "2"), ("prefix", prefix.as_str())];
                if let Some(t) = &token {
                    q.push(("continuation-token", t.as_str()));
                }
                let r = self.call(reqwest::Method::GET, "", &q, Vec::new()).await?;
                if !r.status().is_success() {
                    return Err(status_error(r));
                }
                let text = r.text().await.map_err(io::Error::other)?;
                let page = parse_list(&text);
                out.extend(page.items.into_iter().filter_map(|(k, n)| k.strip_prefix(&prefix).map(|h| (BlobId(h.to_owned()), n))).filter(|(b, _)| b.is_valid()));
                match page.next {
                    Some(t) => token = Some(t),
                    None => break,
                }
            }
            out.sort();
            Ok(out)
        })
    }

    fn adopt(&self, campaign: &CampaignId, dir: &Path) -> io::Result<()> {
        for (id, _) in chummer_sync::media::files_in(dir) {
            if let Some(bytes) = chummer_core::blob::Store::new(dir).get(&id) {
                self.put(campaign, &id, &bytes)?;
            }
        }
        Ok(())
    }
}

/// A page of a ListObjectsV2 answer: (key, size), and the next page's
/// token.
struct ListPage {
    items: Vec<(String, u64)>,
    next: Option<String>,
}

fn parse_list(xml: &str) -> ListPage {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut items = Vec::new();
    let (mut key, mut size, mut next, mut truncated) = (None::<String>, 0u64, None::<String>, false);
    let mut at = String::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => at = e.local_name().as_ref().to_owned(),
            Ok(Event::Text(t)) => {
                let raw: &str = &t;
                let v = raw.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
                match at.as_str() {
                    "Key" => key = Some(v),
                    "Size" => size = v.trim().parse().unwrap_or(0),
                    "NextContinuationToken" => next = Some(v),
                    "IsTruncated" => truncated = v.trim() == "true",
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                if e.local_name().as_ref() == "Contents" {
                    if let Some(k) = key.take() {
                        items.push((k, size));
                    }
                    size = 0;
                }
                at.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    ListPage { items, next: next.filter(|_| truncated) }
}

// ----- AWS Signature Version 4 -----

struct SigInput<'a> {
    method: &'a str,
    /// The path, URI-encoded.
    path: &'a str,
    /// The canonical query (sorted, encoded).
    query: &'a str,
    /// Lower-case names.
    headers: &'a [(String, String)],
    payload_hash: &'a str,
    /// `YYYYMMDDTHHMMSSZ`, `YYYYMMDD`.
    amz_date: &'a str,
    date: &'a str,
    region: &'a str,
    access_key: &'a str,
    secret_key: &'a str,
}

/// The `Authorization` header of a request.
fn sigv4(i: &SigInput<'_>) -> String {
    let mut headers: Vec<(String, String)> = i.headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_owned())).collect();
    headers.sort();
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed: String = headers.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
    let canonical = format!("{}\n{}\n{}\n{canonical_headers}\n{signed}\n{}", i.method, i.path, i.query, i.payload_hash);
    let scope = format!("{}/{}/s3/aws4_request", i.date, i.region);
    let to_sign = format!("AWS4-HMAC-SHA256\n{}\n{scope}\n{}", i.amz_date, hex(&Sha256::digest(canonical.as_bytes())));
    let k = hmac(format!("AWS4{}", i.secret_key).as_bytes(), i.date.as_bytes());
    let k = hmac(&k, i.region.as_bytes());
    let k = hmac(&k, b"s3");
    let k = hmac(&k, b"aws4_request");
    let sig = hex(&hmac(&k, to_sign.as_bytes()));
    format!("AWS4-HMAC-SHA256 Credential={}/{scope},SignedHeaders={signed},Signature={sig}", i.access_key)
}

/// HMAC-SHA256 (RFC 2104).
fn hmac(key: &[u8], msg: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 64;
    let mut k = if key.len() > BLOCK { Sha256::digest(key).to_vec() } else { key.to_vec() };
    k.resize(BLOCK, 0);
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let inner = Sha256::new().chain_update(&ipad).chain_update(msg).finalize();
    Sha256::new().chain_update(&opad).chain_update(inner).finalize().to_vec()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// URI-encodes as SigV4 wants: unreserved characters as they are, `/`
/// kept in a path (`slash` false).
fn uri_encode(s: &str, slash: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b'/' if !slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Now as (`YYYYMMDDTHHMMSSZ`, `YYYYMMDD`).
fn amz_now() -> (String, String) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    // "YYYY-MM-DDTHH:MM:SS"
    let iso = chummer_core::chargen::iso_from_unix(secs);
    let compact: String = iso.chars().filter(|c| c.is_ascii_digit() || *c == 'T').collect();
    let amz = format!("{compact}Z");
    (amz.clone(), amz[..8].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AWS's published example (S3 docs, "Example: GET Object"): the
    /// first 10 bytes of examplebucket/test.txt.
    #[test]
    fn signs_as_aws_does() {
        let empty = hex(&Sha256::digest(b""));
        assert_eq!(empty, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let headers = vec![
            ("host".to_owned(), "examplebucket.s3.amazonaws.com".to_owned()),
            ("range".to_owned(), "bytes=0-9".to_owned()),
            ("x-amz-content-sha256".to_owned(), empty.clone()),
            ("x-amz-date".to_owned(), "20130524T000000Z".to_owned()),
        ];
        let auth = sigv4(&SigInput {
            method: "GET",
            path: "/test.txt",
            query: "",
            headers: &headers,
            payload_hash: &empty,
            amz_date: "20130524T000000Z",
            date: "20130524",
            region: "us-east-1",
            access_key: "AKIAIOSFODNN7EXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        });
        assert_eq!(auth, "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request,SignedHeaders=host;range;x-amz-content-sha256;x-amz-date,Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 2.
        assert_eq!(hex(&hmac(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn list_pages() {
        let xml = r#"<?xml version="1.0"?><ListBucketResult><IsTruncated>true</IsTruncated><Contents><Key>c/aa</Key><Size>3</Size></Contents><Contents><Key>c/bb</Key><Size>5</Size></Contents><NextContinuationToken>tok</NextContinuationToken></ListBucketResult>"#;
        let p = parse_list(xml);
        assert_eq!(p.items, vec![("c/aa".to_owned(), 3), ("c/bb".to_owned(), 5)]);
        assert_eq!(p.next.as_deref(), Some("tok"));
    }

    #[test]
    fn keys_never_show() {
        let cfg = S3Config { endpoint: Some("http://minio:9000".into()), bucket: Some("b".into()), region: "us-east-1".into(), access_key: Some("AKIA-secret-id".into()), secret_key: Some("very-secret".into()), path_style: true };
        let shown = format!("{cfg:?} {:?}", S3Media::new(&cfg).unwrap());
        assert!(!shown.contains("very-secret") && !shown.contains("AKIA-secret-id"), "{shown}");
        assert!(S3Config { secret_key: None, ..cfg }.missing().contains(&"CHUMMER_S3_SECRET_KEY"));
    }

    /// Against a real bucket, when one is set in the environment
    /// (CHUMMER_S3_TEST_ENDPOINT, _BUCKET, _ACCESS_KEY, _SECRET_KEY).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_real_bucket() {
        let Ok(endpoint) = std::env::var("CHUMMER_S3_TEST_ENDPOINT") else { return };
        let var = |k: &str| std::env::var(k).ok();
        let cfg = S3Config { endpoint: Some(endpoint), bucket: var("CHUMMER_S3_TEST_BUCKET"), region: var("CHUMMER_S3_TEST_REGION").unwrap_or_else(|| "us-east-1".into()), access_key: var("CHUMMER_S3_TEST_ACCESS_KEY"), secret_key: var("CHUMMER_S3_TEST_SECRET_KEY"), path_style: true };
        let s = S3Media::new(&cfg).unwrap();
        let c = CampaignId::random();
        let bytes = b"a picture".to_vec();
        let id = BlobId::of(&bytes);
        assert_eq!(s.get(&c, &id).unwrap(), None);
        s.put(&c, &id, &bytes).unwrap();
        assert_eq!(s.get(&c, &id).unwrap(), Some(bytes.clone()));
        assert_eq!(s.list(&c).unwrap(), vec![(id, bytes.len() as u64)]);
    }
}
