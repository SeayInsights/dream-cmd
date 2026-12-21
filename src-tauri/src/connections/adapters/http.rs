//! `mcp-http`: MCP's streamable HTTP transport. A session is opened for each call and closed when it is done, so a secret
//! is held only for the call that needs it (ADR 0023 decision 9) and nothing of a session is kept between calls.
//!
//! The places a secret goes are headers. A header named `Authorization` takes `Bearer <token>`; any other is sent as it is.
//! A credential is never sent in the clear: a plain `http://` address is refused when the connection has a secret, unless it
//! is the owner's own machine. Redirects are not followed, because a header that is a secret would go with them to whatever
//! address the server named.

use std::sync::Arc;

use http::{HeaderName, HeaderValue};
use rmcp::transport::streamable_http_client::{StreamableHttpClientTransport, StreamableHttpClientTransportConfig};
use rmcp::ServiceExt;
use serde_json::{Map, Value};
use url::{Host, Url};

use super::{call_tool, list_tools, resolve_all, run, text_of, Adapter, AdapterError, Client, DreamClient, Limits, ToolOutput};
use crate::connections::{SecretPlace, SecretProvider, SecretValue, Tool};

pub struct HttpAdapter {
    url: Url,
    places: Vec<SecretPlace>,
    secrets: Arc<dyn SecretProvider>,
    limits: Limits,
}

fn on_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Said when an address holds a credential: the places for a secret are the connection's secret places, and an address is shown and kept in clear.
pub(crate) const ADDRESS_CREDENTIAL: &str = "the address carries a credential (a user name or password, or a key or token in the query): put it in a secret place, not in the address";

impl HttpAdapter {
    pub fn new(address: &[String], places: &[SecretPlace], secrets: Arc<dyn SecretProvider>, limits: Limits) -> Result<Self, AdapterError> {
        let [address] = address else {
            return Err(AdapterError::Refused("an HTTP connection has exactly one address".to_string()));
        };
        let url = Url::parse(address).map_err(|_| AdapterError::Refused("the address is not a URL".to_string()))?;
        if crate::connections::address_carries_credential(address) {
            return Err(AdapterError::Refused(ADDRESS_CREDENTIAL.to_string()));
        }
        match url.scheme() {
            "https" => {}
            "http" if places.is_empty() || on_this_machine(&url) => {}
            "http" => return Err(AdapterError::Refused("a credential would be sent without encryption: use an https address".to_string())),
            _ => return Err(AdapterError::Refused("the address is not an http or https address".to_string())),
        }
        Ok(Self { url, places: places.to_vec(), secrets, limits })
    }

    /// Open a session: the headers of the connection's secrets, and the secrets themselves for searching what comes back.
    async fn open(&self) -> Result<(Client, Vec<SecretValue>), AdapterError> {
        let resolved = resolve_all(&self.secrets, &self.places)?;
        let mut config = StreamableHttpClientTransportConfig::with_uri(self.url.as_str());
        // what goes on the wire as well as what is stored: a server may repeat the token without its `Bearer ` (review of work order B)
        let mut sent_alone: Vec<SecretValue> = Vec::new();
        for (name, value) in &resolved {
            if name.eq_ignore_ascii_case("authorization") {
                let token = value.expose().strip_prefix("Bearer ").ok_or_else(|| AdapterError::Refused("an Authorization header is sent as `Bearer <token>`".to_string()))?;
                config.auth_header = Some(token.to_string());
                sent_alone.push(SecretValue::part_of(token));
            } else {
                let header = HeaderName::from_bytes(name.as_bytes()).map_err(|_| AdapterError::Refused("a secret place is not a header name".to_string()))?;
                let mut content = HeaderValue::from_str(value.expose()).map_err(|_| AdapterError::Refused(format!("the value for the header {name} cannot be sent as a header")))?;
                content.set_sensitive(true);
                config.custom_headers.insert(header, content);
            }
        }
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(self.limits.list)
            .build()
            .map_err(|_| AdapterError::Unavailable("the HTTP client could not be made".to_string()))?;
        let transport = StreamableHttpClientTransport::with_client(http, config);
        let mut secrets: Vec<SecretValue> = resolved.into_iter().map(|(_, v)| v).collect();
        secrets.extend(sent_alone);
        match tokio::time::timeout(self.limits.list, DreamClient.serve(transport)).await {
            Err(_) => Err(AdapterError::Unavailable(format!("the server did not answer within {} seconds", self.limits.list.as_secs()))),
            Ok(Err(e)) => Err(AdapterError::Unavailable(text_of(format!("a session could not be opened: {e}"), &secrets)?)),
            Ok(Ok(client)) => Ok((client, secrets)),
        }
    }
}

async fn close(client: Client) {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), client.cancel()).await;
}

impl Adapter for HttpAdapter {
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError> {
        run(async {
            let (client, secrets) = self.open().await?;
            let listed = list_tools(&client, self.limits.list, &secrets).await;
            close(client).await;
            listed
        })?
    }

    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError> {
        run(async {
            let (client, secrets) = self.open().await?;
            let called = call_tool(&client, tool, arguments, self.limits.call, &secrets).await;
            close(client).await;
            called
        })?
    }
}
