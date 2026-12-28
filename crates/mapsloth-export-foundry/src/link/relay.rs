//! The Foundry REST API relay's HTTP interface (ADR-0073).

use std::{io::ErrorKind, sync::Arc, time::Duration};

use mapsloth_image_encoding::base64;
use mapsloth_plugin_api::{Connection, LinkError, World};
use rustls::crypto::ring;
use serde_json::{Value, json};
use ureq::{
    Agent, Body,
    http::Response,
    tls::{Certificate, RootCerts, TlsConfig, TlsProvider},
};

use super::Roots;

/// An image encoded for sending.
pub(super) struct Encoded {
    pub(super) bytes: Vec<u8>,
    pub(super) extension: &'static str,
    pub(super) mime: &'static str,
}

/// Requests to the relay: JSON in and out, the key in a header, errors as
/// [`LinkError`]s.
pub(super) struct Relay<'a> {
    agent: Agent,
    connection: &'a Connection,
}

/// The largest answer read (a scene with all its walls).
const ANSWER_LIMIT: u64 = 256 * 1024 * 1024;

impl<'a> Relay<'a> {
    // ring, not aws-lc-rs (ADR-0073): no C toolchain, no OpenSSL license.
    // rustls deprecates it for lacking post-quantum key exchange, which a
    // relay connection doesn't need.
    #[allow(deprecated)]
    pub(super) fn new(connection: &'a Connection, roots: Option<&Roots>) -> Self {
        let certs = roots.map_or(RootCerts::PlatformVerifier, |roots| {
            roots()
                .iter()
                .map(|der| Certificate::from_der(der).to_owned())
                .collect::<Vec<_>>()
                .into()
        });
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(certs)
            .unversioned_rustls_crypto_provider(Arc::new(ring::default_provider()))
            .build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        Self { agent, connection }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.connection.url.trim_end_matches('/'))
    }

    pub(super) fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, LinkError> {
        let mut request = self
            .agent
            .get(self.url(path))
            .header("x-api-key", &self.connection.key);
        for (k, v) in query {
            request = request.query(*k, *v);
        }
        answer(request.call())
    }

    pub(super) fn post(&self, path: &str, world: &World, body: &Value) -> Result<Value, LinkError> {
        answer(
            self.agent
                .post(self.url(path))
                .header("x-api-key", &self.connection.key)
                .header("content-type", "application/json")
                .query("clientId", &world.id)
                .send(body.to_string()),
        )
    }

    /// Writes `encoded` as `<path>/<name>` into the user data, replacing
    /// a file of that name.
    pub(super) fn upload(
        &self,
        world: &World,
        path: &str,
        name: &str,
        encoded: &Encoded,
    ) -> Result<Value, LinkError> {
        self.post(
            "/upload",
            world,
            &json!({
                "path": path,
                "filename": name,
                "source": "data",
                "mimeType": encoded.mime,
                "overwrite": true,
                "fileData": format!("data:{};base64,{}", encoded.mime, base64(&encoded.bytes)),
            }),
        )
    }

    /// A relay answer that is a file (`format=raw`), or why not: errors
    /// come as JSON.
    pub(super) fn bytes(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, LinkError> {
        let mut request = self
            .agent
            .get(self.url(path))
            .header("x-api-key", &self.connection.key);
        for (k, v) in query {
            request = request.query(*k, *v);
        }
        let mut response = request.call().map_err(|e| unreachable(&e))?;
        let status = response.status().as_u16();
        let json = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        let body = response
            .body_mut()
            .with_config()
            .limit(ANSWER_LIMIT)
            .read_to_vec()
            .map_err(|e| unreachable(&e))?;
        if (200..300).contains(&status) && !json {
            return Ok(body);
        }
        let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let message = value["error"]
            .as_str()
            .map_or_else(|| format!("HTTP {status}"), str::to_string);
        Err(match status {
            401 | 403 => LinkError::Refused(message),
            _ => LinkError::Remote(message),
        })
    }

    /// Changes fields of document `uuid` (`PUT /update`).
    pub(super) fn update(
        &self,
        world: &World,
        uuid: &str,
        data: &Value,
    ) -> Result<Value, LinkError> {
        answer(
            self.agent
                .put(self.url("/update"))
                .header("x-api-key", &self.connection.key)
                .header("content-type", "application/json")
                .query("clientId", &world.id)
                .query("uuid", uuid)
                .send(json!({ "data": data }).to_string()),
        )
    }

    pub(super) fn delete(&self, world: &World, uuid: &str) -> Result<Value, LinkError> {
        self.delete_from("/delete", world, ("uuid", uuid))
    }

    /// Deletes what `named` (a query) names through `path`.
    pub(super) fn delete_from(
        &self,
        path: &str,
        world: &World,
        named: (&str, &str),
    ) -> Result<Value, LinkError> {
        answer(
            self.agent
                .delete(self.url(path))
                .header("x-api-key", &self.connection.key)
                .query("clientId", &world.id)
                .query(named.0, named.1)
                .call(),
        )
    }

    /// Scene `id` in `world`, if it is there.
    pub(super) fn scene(&self, world: &World, id: &str) -> Result<Option<Value>, LinkError> {
        match self.get("/scene", &[("clientId", &world.id), ("sceneId", id)]) {
            Ok(answer) => Ok(match answer["data"].clone() {
                Value::Array(mut scenes) if !scenes.is_empty() => Some(scenes.swap_remove(0)),
                Value::Object(scene) => Some(Value::Object(scene)),
                _ => None,
            }),
            Err(LinkError::Remote(e)) if e.contains("not found") => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Why the relay can't be reached, in the user's words.
pub(super) fn unreachable(error: &ureq::Error) -> LinkError {
    let kind = match error {
        ureq::Error::Io(e) => Some(e.kind()),
        _ => None,
    };
    LinkError::Connect(match (error, kind) {
        (_, Some(ErrorKind::ConnectionRefused)) => {
            "nothing answers at this address. Is the relay running, and is the port right?".into()
        }
        (ureq::Error::HostNotFound, _) => {
            "there is no server with this name. Check the address and your network".into()
        }
        (ureq::Error::Timeout(_), _) | (_, Some(ErrorKind::TimedOut)) => {
            "it didn't answer in time".into()
        }
        (_, Some(ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable)) => {
            "there is no way to it from this network".into()
        }
        (_, Some(ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof)) => {
            "it broke off the connection. Does the address start with the right http:// or https://?"
                .into()
        }
        _ => error.to_string(),
    })
}

/// The JSON of a relay answer, or why it failed.
fn answer(result: Result<Response<Body>, ureq::Error>) -> Result<Value, LinkError> {
    let mut response = result.map_err(|e| unreachable(&e))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(ANSWER_LIMIT)
        .read_to_string()
        .map_err(|e| unreachable(&e))?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let error = value["error"]
        .as_str()
        .map(str::to_string)
        .or_else(|| (value["success"] == json!(false)).then(|| "it reported a failure".into()));
    match (status, error) {
        (401 | 403, e) => Err(LinkError::Refused(
            e.unwrap_or_else(|| format!("HTTP {status}")),
        )),
        (_, Some(e)) => Err(LinkError::Remote(e)),
        (200..=299, None) => Ok(value),
        (_, None) => Err(LinkError::Remote(format!(
            "HTTP {status}: {}",
            text.chars().take(200).collect::<String>()
        ))),
    }
}
