use std::process;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    pub mode: String,
    pub ipv6: bool,
    pub port: u16,
    pub user_agent: String,
    pub endpoint: String,
    pub http_codes: String,
    pub service: String,
    pub connect_timeout: Duration,
    pub rpc_timeout: Duration,
    pub rpc_headers: Vec<(String, String)>,
    pub tls: bool,
    pub tls_no_verify: bool,
    pub tls_ca_cert: String,
    pub tls_client_cert: String,
    pub tls_client_key: String,
    pub tls_server_name: String,
    pub verbose: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: "http".to_string(),
            ipv6: false,
            port: 8080,
            user_agent: "lprobe".to_string(),
            endpoint: "/".to_string(),
            http_codes: "200-299".to_string(),
            service: String::new(),
            connect_timeout: Duration::from_secs(1),
            rpc_timeout: Duration::from_secs(1),
            rpc_headers: Vec::new(),
            tls: false,
            tls_no_verify: false,
            tls_ca_cert: String::new(),
            tls_client_cert: String::new(),
            tls_client_key: String::new(),
            tls_server_name: String::new(),
            verbose: false,
        }
    }
}

pub fn parse_args<I, S>(args: I) -> Result<Config, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cfg = Config::default();

    for raw in args {
        let arg = raw.as_ref();
        if arg == "-h" || arg == "--help" {
            print_usage();
            process::exit(0);
        }

        // boolean flags without value
        match arg {
            "-v" | "-v=true" => {
                cfg.verbose = true;
                continue;
            }
            "-v=false" => {
                cfg.verbose = false;
                continue;
            }
            "-ipv6" | "-ipv6=true" => {
                cfg.ipv6 = true;
                continue;
            }
            "-ipv6=false" => {
                cfg.ipv6 = false;
                continue;
            }
            "-tls" | "-tls=true" => {
                cfg.tls = true;
                continue;
            }
            "-tls=false" => {
                cfg.tls = false;
                continue;
            }
            "-tls-no-verify" | "-tls-no-verify=true" => {
                cfg.tls_no_verify = true;
                continue;
            }
            "-tls-no-verify=false" => {
                cfg.tls_no_verify = false;
                continue;
            }
            _ => {}
        }

        // repeated -rpc-header without '=' split handled below
        if let Some(rest) = arg.strip_prefix("-rpc-header=") {
            cfg.rpc_headers.push(parse_rpc_header(rest)?);
            continue;
        }
        if arg == "-rpc-header" {
            return Err("-rpc-header requires -rpc-header='name: value'".into());
        }

        let (key, value) = split_flag(arg)?;
        match key {
            "mode" => cfg.mode = value.to_string(),
            "port" => {
                cfg.port = value
                    .parse()
                    .map_err(|_| format!("invalid -port: {value}"))?;
            }
            "user-agent" => cfg.user_agent = value.to_string(),
            "endpoint" => cfg.endpoint = value.to_string(),
            "http-codes" => cfg.http_codes = value.to_string(),
            "service" => cfg.service = value.to_string(),
            "connect-timeout" => cfg.connect_timeout = parse_duration(value)?,
            "rpc-timeout" => cfg.rpc_timeout = parse_duration(value)?,
            "tls" => cfg.tls = parse_bool(value)?,
            "tls-no-verify" => cfg.tls_no_verify = parse_bool(value)?,
            "tls-ca-cert" => cfg.tls_ca_cert = value.to_string(),
            "tls-client-cert" => cfg.tls_client_cert = value.to_string(),
            "tls-client-key" => cfg.tls_client_key = value.to_string(),
            "tls-server-name" => cfg.tls_server_name = value.to_string(),
            "ipv6" => cfg.ipv6 = parse_bool(value)?,
            "v" => cfg.verbose = parse_bool(value)?,
            "alts" | "spiffe" | "gzip" => {
                return Err(format!(
                    "-{key} is not supported in the Rust rewrite (use plaintext/TLS flags only)"
                ));
            }
            other => return Err(format!("unknown flag -{other}")),
        }
    }

    validate(&cfg)?;

    if cfg.verbose {
        eprintln!("parsed options:");
        eprintln!("> mode={}", cfg.mode);
        eprintln!(
            "> conn_timeout={:?} rpc_timeout={:?}",
            cfg.connect_timeout, cfg.rpc_timeout
        );
        if !cfg.rpc_headers.is_empty() {
            eprintln!("> headers: {:?}", cfg.rpc_headers);
        }
        eprintln!("> tls={}", cfg.tls);
        if cfg.tls {
            eprintln!("  > no-verify={} ", cfg.tls_no_verify);
            eprintln!("  > ca-cert={}", cfg.tls_ca_cert);
            eprintln!("  > client-cert={}", cfg.tls_client_cert);
            eprintln!("  > client-key={}", cfg.tls_client_key);
            eprintln!("  > server-name={}", cfg.tls_server_name);
        }
    }

    Ok(cfg)
}

fn validate(cfg: &Config) -> Result<(), String> {
    match cfg.mode.as_str() {
        "http" | "grpc" => {}
        _ => {
            return Err(format!(
                "Unsupported -mode. Please use one of {:?}",
                ["http", "grpc"]
            ));
        }
    }
    if cfg.connect_timeout.is_zero() {
        return Err(format!(
            "-connect-timeout must be greater than zero (specified: {:?})",
            cfg.connect_timeout
        ));
    }
    if cfg.rpc_timeout.is_zero() {
        return Err(format!(
            "-rpc-timeout must be greater than zero (specified: {:?})",
            cfg.rpc_timeout
        ));
    }
    if !cfg.tls && cfg.tls_no_verify {
        return Err("specified -tls-no-verify without specifying -tls".into());
    }
    if !cfg.tls && !cfg.tls_ca_cert.is_empty() {
        return Err("specified -tls-ca-cert without specifying -tls".into());
    }
    if !cfg.tls && !cfg.tls_client_cert.is_empty() {
        return Err("specified -tls-client-cert without specifying -tls".into());
    }
    if !cfg.tls && !cfg.tls_server_name.is_empty() {
        return Err("specified -tls-server-name without specifying -tls".into());
    }
    if !cfg.tls_client_cert.is_empty() && cfg.tls_client_key.is_empty() {
        return Err("specified -tls-client-cert without specifying -tls-client-key".into());
    }
    if cfg.tls_client_cert.is_empty() && !cfg.tls_client_key.is_empty() {
        return Err("specified -tls-client-key without specifying -tls-client-cert".into());
    }
    if cfg.tls_no_verify && !cfg.tls_ca_cert.is_empty() {
        return Err(
            "cannot specify -tls-ca-cert with -tls-no-verify (CA cert would not be used)".into(),
        );
    }
    if cfg.tls_no_verify && !cfg.tls_server_name.is_empty() {
        return Err(
            "cannot specify -tls-server-name with -tls-no-verify (server name would not be used)"
                .into(),
        );
    }
    Ok(())
}

fn parse_rpc_header(value: &str) -> Result<(String, String), String> {
    let Some((k, v)) = value.split_once(':') else {
        return Err(format!(
            "invalid RPC header, expected 'key: value', got {value:?}"
        ));
    };
    Ok((k.to_string(), v.trim_start().to_string()))
}

fn split_flag(arg: &str) -> Result<(&str, &str), String> {
    let body = arg
        .strip_prefix("--")
        .or_else(|| arg.strip_prefix('-'))
        .ok_or_else(|| format!("invalid argument: {arg}"))?;

    if let Some((k, v)) = body.split_once('=') {
        Ok((k, v))
    } else {
        Err(format!(
            "flag -{body} requires a value (use -{body}=VALUE)"
        ))
    }
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("invalid bool: {v}")),
    }
}

pub fn parse_duration(v: &str) -> Result<Duration, String> {
    if let Ok(secs) = v.parse::<u64>() {
        return Ok(Duration::from_secs(secs));
    }
    if let Some(num) = v.strip_suffix("ms") {
        let n: u64 = num
            .parse()
            .map_err(|_| format!("invalid duration: {v}"))?;
        return Ok(Duration::from_millis(n));
    }
    if let Some(num) = v.strip_suffix('s') {
        if let Ok(n) = num.parse::<u64>() {
            return Ok(Duration::from_secs(n));
        }
        if let Ok(f) = num.parse::<f64>() {
            return Ok(Duration::from_secs_f64(f));
        }
    }
    if let Some(num) = v.strip_suffix('m') {
        let n: u64 = num
            .parse()
            .map_err(|_| format!("invalid duration: {v}"))?;
        return Ok(Duration::from_secs(n.saturating_mul(60)));
    }
    Err(format!("invalid duration: {v}"))
}

fn print_usage() {
    eprintln!(
        "\
lprobe — local HTTP/gRPC health check probe

Usage:
  lprobe -mode=http -port=80 -endpoint=/
  lprobe -mode=grpc -port=50051
  lprobe -mode=http -port=443 -endpoint=/healthz -tls -tls-no-verify

Flags:
  -mode=http|grpc         probe mode (default: http)
  -port=8080              loopback port
  -endpoint=/             HTTP path
  -http-codes=200-299     accepted HTTP status codes / ranges
  -service=               gRPC health service name
  -user-agent=lprobe      User-Agent / gRPC user-agent
  -connect-timeout=1s     dial timeout
  -rpc-timeout=1s         gRPC RPC timeout
  -rpc-header='k: v'      extra gRPC metadata (repeatable)
  -tls                    enable TLS
  -tls-no-verify          skip cert verify (INSECURE)
  -tls-ca-cert=PATH       custom CA bundle
  -tls-client-cert=PATH   client cert (mTLS)
  -tls-client-key=PATH    client key (mTLS)
  -tls-server-name=NAME   override TLS server name
  -ipv6                   use ::1
  -v                      verbose
"
    );
}
