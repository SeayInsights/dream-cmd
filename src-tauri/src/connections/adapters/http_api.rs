//! `http-api`: a direct HTTP/REST API described by an OpenAPI JSON document.
//!
//! Fetches the OpenAPI spec on `list_tools`, maps each path+method operation to a [`Tool`], and executes
//! `call` via `reqwest` with no redirects and full secret-redaction checks (`text_of` / `value_holds`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Map, Value};
use url::{Host, Url};

use super::{resolve_all, run, text_of, value_holds, Adapter, AdapterError, Limits, ToolOutput};
use crate::connections::{SecretPlace, SecretProvider, SecretValue, Tool};

#[derive(Clone, Debug)]
struct Operation {
    method: String,
    path: String,
    path_params: Vec<String>,
    query_params: Vec<String>,
    has_body: bool,
}

#[derive(Clone, Debug)]
struct ApiSpec {
    base_url: Url,
    operations: HashMap<String, Operation>,
}

pub struct HttpApiAdapter {
    spec_url: Url,
    places: Vec<SecretPlace>,
    secrets: Arc<dyn SecretProvider>,
    limits: Limits,
    spec: Mutex<Option<ApiSpec>>,
}

fn on_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

impl HttpApiAdapter {
    pub fn new(address: &[String], places: &[SecretPlace], secrets: Arc<dyn SecretProvider>, limits: Limits) -> Result<Self, AdapterError> {
        let [address] = address else {
            return Err(AdapterError::Refused("a direct API connection has exactly one OpenAPI URL".to_string()));
        };
        let spec_url = Url::parse(address).map_err(|_| AdapterError::Refused("the address is not a URL".to_string()))?;
        if crate::connections::address_carries_credential(address) {
            return Err(AdapterError::Refused(super::http::ADDRESS_CREDENTIAL.to_string()));
        }
        match spec_url.scheme() {
            "https" => {}
            "http" if places.is_empty() || on_this_machine(&spec_url) => {}
            "http" => return Err(AdapterError::Refused("a credential would be sent without encryption: use an https address".to_string())),
            _ => return Err(AdapterError::Refused("the address is not an http or https address".to_string())),
        }
        Ok(Self {
            spec_url,
            places: places.to_vec(),
            secrets,
            limits,
            spec: Mutex::new(None),
        })
    }

    fn build_headers(&self, resolved: &[(String, SecretValue)]) -> Result<HeaderMap, AdapterError> {
        let mut headers = HeaderMap::new();
        for (name, secret) in resolved {
            let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| AdapterError::Refused(format!("invalid header name {name:?}")))?;
            let raw = secret.expose();
            let value_str = if name.eq_ignore_ascii_case("authorization") && !raw.contains(' ') {
                format!("Bearer {raw}")
            } else {
                raw.to_string()
            };
            let header_value = HeaderValue::from_str(&value_str).map_err(|_| AdapterError::Refused(format!("secret for {name:?} is not a valid HTTP header value")))?;
            headers.insert(header_name, header_value);
        }
        Ok(headers)
    }

    fn fetch_spec(&self) -> Result<(ApiSpec, Vec<Tool>), AdapterError> {
        let resolved = resolve_all(&self.secrets, &self.places)?;
        let headers = self.build_headers(&resolved)?;
        let secret_values: Vec<SecretValue> = resolved.into_iter().map(|(_, v)| v).collect();
        let spec_url = self.spec_url.clone();
        let timeout = self.limits.list;
        let body_text = run(async move {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(timeout)
                .build()
                .map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            let resp = client.get(spec_url).headers(headers).send().await.map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            if !status.is_success() {
                return Err(AdapterError::Server(format!("HTTP {status}")));
            }
            Ok(text)
        })??;
        let doc: Value = serde_json::from_str(&body_text).map_err(|e| AdapterError::Server(format!("OpenAPI document is not valid JSON: {e}")))?;
        parse_openapi(&self.spec_url, &doc, &secret_values)
    }
}

fn parse_openapi(spec_url: &Url, doc: &Value, secrets: &[SecretValue]) -> Result<(ApiSpec, Vec<Tool>), AdapterError> {
    if value_holds(doc, secrets) {
        return Err(AdapterError::Withheld);
    }
    let base_url = doc
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|s| s.get("url"))
        .and_then(Value::as_str)
        .and_then(|u| spec_url.join(u).ok().or_else(|| Url::parse(u).ok()))
        .unwrap_or_else(|| {
            let mut origin = spec_url.clone();
            origin.set_path("");
            origin.set_query(None);
            origin.set_fragment(None);
            origin
        });

    let paths = doc.get("paths").and_then(Value::as_object).ok_or_else(|| AdapterError::Server("OpenAPI document has no paths object".to_string()))?;
    let mut operations = HashMap::new();
    let mut tools = Vec::new();
    let methods = ["get", "post", "put", "patch", "delete"];

    for (path, item) in paths {
        let Some(item_obj) = item.as_object() else { continue };
        for method in methods {
            let Some(op) = item_obj.get(method).and_then(Value::as_object) else { continue };
            let op_name = op
                .get("operationId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let clean_path = path.trim_matches('/').replace(['/', '{', '}'], "_");
                    if clean_path.is_empty() { method.to_string() } else { format!("{method}_{clean_path}") }
                });
            let description = op
                .get("summary")
                .or_else(|| op.get("description"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();

            let mut props = Map::new();
            let mut required = Vec::new();
            let mut path_params = Vec::new();
            let mut query_params = Vec::new();

            if let Some(params) = op.get("parameters").and_then(Value::as_array) {
                for p in params {
                    let Some(p_name) = p.get("name").and_then(Value::as_str) else { continue };
                    let location = p.get("in").and_then(Value::as_str).unwrap_or("query");
                    if location == "path" {
                        path_params.push(p_name.to_string());
                    } else if location == "query" {
                        query_params.push(p_name.to_string());
                    } else {
                        continue;
                    }
                    let schema = p.get("schema").cloned().unwrap_or_else(|| json!({ "type": "string" }));
                    props.insert(p_name.to_string(), schema);
                    if p.get("required").and_then(Value::as_bool).unwrap_or(location == "path") {
                        required.push(Value::String(p_name.to_string()));
                    }
                }
            }

            let has_body = op.contains_key("requestBody");
            if has_body {
                let rb = op.get("requestBody");
                let body_schema = rb
                    .and_then(|v| v.pointer("/content/application~1json/schema"))
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object" }));
                props.insert("body".to_string(), body_schema);
                if rb.and_then(|v| v.get("required")).and_then(Value::as_bool).unwrap_or(false) {
                    required.push(Value::String("body".to_string()));
                }
            }

            let mut input_schema = Map::new();
            input_schema.insert("type".to_string(), Value::String("object".to_string()));
            input_schema.insert("properties".to_string(), Value::Object(props));
            if !required.is_empty() {
                input_schema.insert("required".to_string(), Value::Array(required));
            }

            operations.insert(
                op_name.clone(),
                Operation {
                    method: method.to_uppercase(),
                    path: path.clone(),
                    path_params,
                    query_params,
                    has_body,
                },
            );
            tools.push(Tool {
                name: op_name,
                description,
                input_schema: Value::Object(input_schema),
            });
        }
    }

    Ok((ApiSpec { base_url, operations }, tools))
}

impl Adapter for HttpApiAdapter {
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError> {
        let (spec, tools) = self.fetch_spec()?;
        *self.spec.lock().unwrap_or_else(|e| e.into_inner()) = Some(spec);
        Ok(tools)
    }

    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError> {
        let spec = {
            let guard = self.spec.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };
        let spec = match spec {
            Some(s) => s,
            None => {
                let (fetched, _) = self.fetch_spec()?;
                *self.spec.lock().unwrap_or_else(|e| e.into_inner()) = Some(fetched.clone());
                fetched
            }
        };
        let op = spec.operations.get(tool).ok_or_else(|| AdapterError::Refused(format!("unknown API operation {tool:?}")))?;
        let args = arguments.unwrap_or_default();

        let mut path = op.path.clone();
        for param in &op.path_params {
            let val = args.get(param).ok_or_else(|| AdapterError::Refused(format!("missing required path parameter {param:?}")))?;
            let text = match val {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            path = path.replace(&format!("{{{param}}}"), &text);
        }

        let mut target = spec.base_url.join(path.trim_start_matches('/')).map_err(|e| AdapterError::Unavailable(e.to_string()))?;
        {
            let mut pairs = target.query_pairs_mut();
            for param in &op.query_params {
                if let Some(val) = args.get(param) {
                    let text = match val {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    pairs.append_pair(param, &text);
                }
            }
        }

        let json_body = if op.has_body { args.get("body").cloned() } else { None };
        let resolved = resolve_all(&self.secrets, &self.places)?;
        let headers = self.build_headers(&resolved)?;
        let secret_values: Vec<SecretValue> = resolved.into_iter().map(|(_, v)| v).collect();
        let method = reqwest::Method::from_bytes(op.method.as_bytes()).map_err(|e| AdapterError::Refused(e.to_string()))?;
        let timeout = self.limits.call;

        let (is_error, raw_text) = run(async move {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(timeout)
                .build()
                .map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            let mut req = client.request(method, target).headers(headers);
            if let Some(body) = json_body {
                req = req.json(&body);
            }
            let resp = req.send().await.map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| AdapterError::Unavailable(e.to_string()))?;
            Ok((!status.is_success(), text))
        })??;

        let structured = serde_json::from_str::<Value>(&raw_text).ok().filter(|v| !value_holds(v, &secret_values));
        let safe_text = text_of(raw_text, &secret_values)?;
        Ok(ToolOutput {
            content: vec![json!({ "type": "text", "text": safe_text })],
            structured,
            is_error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openapi_operations_into_tools() {
        let spec_url = Url::parse("https://api.example.com/openapi.json").unwrap();
        let doc = json!({
            "openapi": "3.0.0",
            "servers": [{ "url": "https://api.example.com/v1/" }],
            "paths": {
                "/issues/{id}": {
                    "get": {
                        "operationId": "getIssue",
                        "summary": "Read one issue",
                        "parameters": [
                            { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                            { "name": "verbose", "in": "query", "schema": { "type": "boolean" } }
                        ]
                    }
                },
                "/issues": {
                    "post": {
                        "operationId": "createIssue",
                        "requestBody": {
                            "required": true,
                            "content": { "application/json": { "schema": { "type": "object" } } }
                        }
                    }
                }
            }
        });
        let (spec, tools) = parse_openapi(&spec_url, &doc, &[]).unwrap();
        assert_eq!(spec.base_url.as_str(), "https://api.example.com/v1/");
        assert_eq!(tools.len(), 2);
        let get_op = spec.operations.get("getIssue").unwrap();
        assert_eq!(get_op.method, "GET");
        assert_eq!(get_op.path_params, vec!["id"]);
        assert_eq!(get_op.query_params, vec!["verbose"]);
        let post_op = spec.operations.get("createIssue").unwrap();
        assert!(post_op.has_body);
    }

    #[test]
    fn refuses_plain_http_with_secret_on_remote_host() {
        let secrets: Arc<dyn SecretProvider> = Arc::new(crate::connections::Secrets::empty());
        let err = HttpApiAdapter::new(
            &["http://api.example.com/openapi.json".to_string()],
            &[SecretPlace { name: "Authorization".to_string(), reference: "keychain:tok".to_string() }],
            secrets,
            Limits::default(),
        )
        .err()
        .expect("must refuse unencrypted secret");
        assert!(err.to_string().contains("https"), "{err}");
    }
}
