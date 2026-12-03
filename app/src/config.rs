use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt,
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Credential(String);
impl Credential {
    pub fn expose_to_database_adapter(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseCredential {
    pub username: String,
    #[serde(rename = "token")]
    pub secret: Credential,
    pub expires_at: u64,
}
#[derive(Debug, Clone)]
pub struct Config {
    pub generation: String,
    pub file_sha256: String,
    pub expires_at: u64,
    pub database_host: String,
    pub database_name: String,
    pub workspace: DatabaseCredential,
    pub control: DatabaseCredential,
    pub data: DatabaseCredential,
    pub worker: DatabaseCredential,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: u32,
    generation: String,
    issued_at: u64,
    expires_at: u64,
    database: Database,
    storage: serde_json::Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Database {
    host: String,
    name: String,
    port: u16,
    roles: BTreeMap<String, DatabaseCredential>,
}

/// Production credentials live at most 600 s (the sidecar rewrites them).
const MAX_LIFETIME: u64 = 600;
/// ADR-012 D12.1: the local dev binary (feature `dev-stand`, never in a
/// release build) writes its own credentials for its loopback Compose
/// database with a long expiry instead of rewriting a 600 s file.
#[cfg(feature = "dev-stand")]
pub const DEV_LIFETIME: u64 = 30 * 86_400;

fn max_lifetime(host: &str) -> u64 {
    #[cfg(feature = "dev-stand")]
    if host == "localhost" {
        return DEV_LIFETIME;
    }
    let _ = host;
    MAX_LIFETIME
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Config {
    pub fn load(path: &Path) -> Result<Self, &'static str> {
        let parent = path
            .parent()
            .ok_or("credential path refused")?
            .symlink_metadata()
            .map_err(|_| "credential directory unavailable")?;
        // geteuid has no arguments or memory access; compare against opened file metadata.
        let uid = unsafe { libc::geteuid() };
        if !parent.is_dir() || parent.mode() & 0o077 != 0 || parent.uid() != uid {
            return Err("credential directory permissions refused");
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|_| "credential file unavailable")?;
        let metadata = file
            .metadata()
            .map_err(|_| "credential metadata unavailable")?;
        if !metadata.is_file()
            || metadata.mode() & 0o077 != 0
            || metadata.uid() != uid
            || metadata.len() > 65536
        {
            return Err("credential file permissions or size refused");
        }
        let mut bytes = Vec::new();
        file.take(65537)
            .read_to_end(&mut bytes)
            .map_err(|_| "credential read refused")?;
        if bytes.len() > 65536 {
            return Err("credential size refused");
        }
        Self::decode(&bytes, now())
    }
    fn decode(bytes: &[u8], current: u64) -> Result<Self, &'static str> {
        let mut document: Document =
            serde_json::from_slice(bytes).map_err(|_| "credential document refused")?;
        if document.schema_version != 1
            || document.generation.len() != 36
            || !document
                .generation
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-')
            || document.issued_at > current.saturating_add(5)
            || document.expires_at <= current
            || document.expires_at
                > document
                    .issued_at
                    .saturating_add(max_lifetime(&document.database.host))
        {
            return Err("credential generation or expiry refused");
        }
        let db = &mut document.database;
        if db.port != 5432
            || db.name != "genui"
            || db.host.is_empty()
            || !db
                .host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            || db.roles.len() != 4
        {
            return Err("database configuration refused");
        }
        let roles = ["workspace", "control", "data", "worker"];
        for name in roles {
            let role = db.roles.get(name).ok_or("missing database role")?;
            if role.username != format!("genui_{name}")
                || role.secret.0.is_empty()
                || role.secret.0 == "REPLACE_ME"
                || role.expires_at < document.expires_at
            {
                return Err("database role credential refused");
            }
        }
        for (i, name) in roles.iter().enumerate() {
            if roles
                .iter()
                .skip(i + 1)
                .any(|other| db.roles[*name].secret.0 == db.roles[*other].secret.0)
            {
                return Err("logical roles share credentials");
            }
        }
        // Storage credentials remain in the private file and are consumed only by
        // the fixed helper; they are never rendered or included in Debug output.
        if !document.storage.is_object() {
            return Err("storage configuration refused");
        }
        Ok(Self {
            generation: document.generation,
            file_sha256: Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            expires_at: document.expires_at,
            database_host: db.host.clone(),
            database_name: db.name.clone(),
            workspace: db.roles.remove("workspace").unwrap(),
            control: db.roles.remove("control").unwrap(),
            data: db.roles.remove("data").unwrap(),
            worker: db.roles.remove("worker").unwrap(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn file_reader_rejects_fifo_symlink_and_oversized_input() {
        let path = std::env::temp_dir().join(format!(
            "genui-reader-unit-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = path.join("credentials.json");
        std::fs::write(&file, vec![b'x'; 65537]).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Config::load(&file).is_err());
        let link = path.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(Config::load(&link).is_err());
        let fifo = path.join("fifo");
        let c_path = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            sender.send(Config::load(&fifo).is_err()).unwrap();
        });
        assert!(receiver
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("FIFO reader blocked"));
        std::fs::remove_dir_all(path).unwrap();
    }
    pub(crate) fn fixture() -> serde_json::Value {
        serde_json::json!({"schema_version":1,"generation":"00000000-0000-4000-8000-000000000001","issued_at":100,"expires_at":200,
            "database":{"host":"synthetic.invalid","port":5432,"name":"genui","roles":{
                "workspace":{"username":"genui_workspace","token":"unit-workspace","expires_at":200},
                "control":{"username":"genui_control","token":"unit-control","expires_at":200},
                "data":{"username":"genui_data","token":"unit-data","expires_at":200},
                "worker":{"username":"genui_worker","token":"unit-worker","expires_at":200}}},"storage":{}})
    }
    #[test]
    fn refuse_expiry_shared_credentials_and_role_interchange_without_disclosure() {
        let mut value = fixture();
        let good = Config::decode(&serde_json::to_vec(&value).unwrap(), 150).unwrap();
        assert!(!format!("{good:?}").contains("unit-workspace"));
        assert!(Config::decode(&serde_json::to_vec(&value).unwrap(), 200).is_err());
        value["database"]["roles"]["workspace"]["token"] = "unit-data".into();
        assert!(Config::decode(&serde_json::to_vec(&value).unwrap(), 150).is_err());
        value = fixture();
        value["database"]["roles"]["data"]["username"] = "genui_migration".into();
        assert!(Config::decode(&serde_json::to_vec(&value).unwrap(), 150).is_err());
    }
}

/// APP-219: the process's logs. Production writes one JSON object per line,
/// `timestamp`, `level`, `target` and the event's own fields flattened beside
/// them (`event` is the stable name of an app event, such as `model.call`),
/// and never an ANSI escape. `GENUI_LOG_FORMAT=pretty` (the dev stand sets
/// it) keeps the human text, also without colour. The filter is `RUST_LOG`
/// when set (target directives, such as `info,genui=debug`), else
/// [`logs::DEFAULT_FILTER`], which keeps tokio_postgres's per-connection
/// notices out of the log. Both settings are read once, at startup, and a
/// value they do not describe stops the process.
///
/// What a line may carry is unchanged: identities (principal and
/// organization ids), codes, counts and durations; never a name, a note, a
/// prompt, record content, an email address or a raw request path.
pub mod logs {
    use tracing_subscriber::{
        filter::Targets, fmt::MakeWriter, layer::SubscriberExt, util::SubscriberInitExt,
    };

    pub const FORMAT_ENV: &str = "GENUI_LOG_FORMAT";
    pub const FILTER_ENV: &str = "RUST_LOG";
    pub const DEFAULT_FILTER: &str = "info,tokio_postgres=warn";

    /// How each line is written.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Format {
        /// One JSON object per line (production, and the default).
        Json,
        /// The human text, for a developer's terminal or the dev stand's files.
        Pretty,
    }
    impl Format {
        /// The format [`FORMAT_ENV`]'s `value` names; unset or empty is `json`.
        pub fn from_setting(value: Option<&str>) -> Result<Self, String> {
            match value.map(str::trim) {
                None | Some("" | "json") => Ok(Self::Json),
                Some("pretty") => Ok(Self::Pretty),
                Some(_) => Err(format!("{FORMAT_ENV} must be json or pretty")),
            }
        }
    }

    /// The filter [`FILTER_ENV`]'s `value` names; unset or empty is
    /// [`DEFAULT_FILTER`].
    pub fn filter(value: Option<&str>) -> Result<Targets, String> {
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        value
            .unwrap_or(DEFAULT_FILTER)
            .parse()
            .map_err(|_| format!("{FILTER_ENV} must be target directives such as {DEFAULT_FILTER}"))
    }

    /// The process's subscriber: `format` lines through `filter` to `writer`
    /// (stdout in the binaries, a buffer in tests).
    pub fn subscriber<W>(
        format: Format,
        filter: Targets,
        writer: W,
    ) -> Box<dyn tracing::Subscriber + Send + Sync>
    where
        W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
    {
        let registry = tracing_subscriber::registry().with(filter);
        match format {
            Format::Json => Box::new(
                registry.with(
                    tracing_subscriber::fmt::layer()
                        .fmt_fields(tracing_subscriber::fmt::format::JsonFields::new())
                        .event_format(WithRequestId(
                            tracing_subscriber::fmt::format()
                                .json()
                                .flatten_event(true)
                                .with_current_span(false)
                                .with_span_list(false),
                        ))
                        .with_ansi(false)
                        .with_writer(writer),
                ),
            ),
            Format::Pretty => Box::new(
                registry.with(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_writer(writer),
                ),
            ),
        }
    }

    tokio::task_local! {
        static REQUEST_ID: String;
    }

    /// APP-219 item 4: runs `future` as the request `id`, so every line it
    /// logs (on its own task) carries `request_id` beside the fixed keys.
    /// `http::request_id` gives each request its id and sends it back as
    /// the `x-request-id` header, so the id a user reports finds the request's
    /// lines, its `http.server_error` included. A line logged outside any
    /// request (startup, readiness, the sweeper) has no `request_id`.
    ///
    /// The id lives in a task-local, so it does not follow work that leaves
    /// the request's task. Work spawned off a request keeps the id only when
    /// it is spawned under [`in_current_request`], as the composer's
    /// background transform is. Known gaps, whose lines carry no
    /// `request_id`: the events pump (`events::routes`, one task for the
    /// whole life of a stream), and anything logged while a streaming body
    /// is polled after `http::request_id` has returned the answer.
    pub async fn in_request<F: std::future::Future>(id: String, future: F) -> F::Output {
        REQUEST_ID.scope(id, future).await
    }

    /// `future`, to run as the request the caller is serving now: the id is
    /// read here, on the request's task, and scoped again wherever the
    /// future runs. For work a handler spawns (`tokio::spawn`) that should
    /// log under the request that started it. Outside any request it is
    /// `future` unchanged.
    pub fn in_current_request<F: std::future::Future>(
        future: F,
    ) -> impl std::future::Future<Output = F::Output> {
        let id = request_id();
        async move {
            match id {
                Some(id) => in_request(id, future).await,
                None => future.await,
            }
        }
    }

    /// The id of the request the current task is serving, if any.
    pub fn request_id() -> Option<String> {
        REQUEST_ID.try_with(Clone::clone).ok()
    }

    /// The JSON line of `F`, with `request_id` added last when the line is
    /// logged under [`in_request`]. The id is written as a JSON string
    /// (escaped), so the line stays one object whatever the id holds.
    struct WithRequestId<F>(F);
    impl<S, N, F> tracing_subscriber::fmt::FormatEvent<S, N> for WithRequestId<F>
    where
        F: tracing_subscriber::fmt::FormatEvent<S, N>,
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
        N: for<'a> tracing_subscriber::fmt::FormatFields<'a> + 'static,
    {
        fn format_event(
            &self,
            ctx: &tracing_subscriber::fmt::FmtContext<'_, S, N>,
            mut writer: tracing_subscriber::fmt::format::Writer<'_>,
            event: &tracing::Event<'_>,
        ) -> std::fmt::Result {
            let Some(id) = request_id() else {
                return self.0.format_event(ctx, writer, event);
            };
            let mut line = String::new();
            self.0.format_event(
                ctx,
                tracing_subscriber::fmt::format::Writer::new(&mut line),
                event,
            )?;
            let encoded = serde_json::to_string(&id).map_err(|_| std::fmt::Error)?;
            match line.rfind('}') {
                Some(end) if line.starts_with('{') && end > 1 => {
                    let (head, tail) = line.split_at(end);
                    write!(writer, "{head},\"request_id\":{encoded}{tail}")
                }
                // Not the object the JSON formatter writes: left as it is.
                _ => writer.write_str(&line),
            }
        }
    }

    fn setting(name: &str) -> Result<Option<String>, String> {
        match std::env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(format!("{name} must be text")),
        }
    }

    /// Reads both settings and installs the subscriber for the process, with
    /// `log` records (tokio_postgres's) routed through it. A subscriber
    /// already installed (a test, the dev stand's second start) is kept.
    pub fn init() -> Result<(), String> {
        let format = Format::from_setting(setting(FORMAT_ENV)?.as_deref())?;
        let filter = filter(setting(FILTER_ENV)?.as_deref())?;
        let _ = subscriber(format, filter, std::io::stdout).try_init();
        Ok(())
    }

    /// Tests: the production JSON subscriber writing into a buffer, and the
    /// lines it wrote.
    #[cfg(test)]
    pub(crate) mod testing {
        use std::sync::{Arc, Mutex, OnceLock};

        /// Keeps a second, inert dispatcher registered for the whole test
        /// process. With one dispatcher registered, tracing-core judges a new
        /// callsite by the registering thread's own default alone, so a
        /// callsite another test thread hits first would be cached as
        /// "never" and a scoped capture here would miss its lines.
        fn shared_interest() {
            static KEEP: OnceLock<tracing::Dispatch> = OnceLock::new();
            KEEP.get_or_init(|| {
                tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default())
            });
        }

        #[derive(Clone, Default)]
        pub(crate) struct Lines(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Lines {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Lines {
            type Writer = Lines;
            fn make_writer(&'a self) -> Self::Writer {
                self.clone()
            }
        }
        impl Lines {
            /// The production subscriber (JSON, the default filter) over this buffer.
            pub(crate) fn subscriber(&self) -> Box<dyn tracing::Subscriber + Send + Sync> {
                shared_interest();
                super::subscriber(
                    super::Format::Json,
                    super::filter(None).unwrap(),
                    self.clone(),
                )
            }
            /// A dispatcher of [`Self::subscriber`], for threads.
            pub(crate) fn dispatch(&self) -> tracing::Dispatch {
                tracing::Dispatch::new(self.subscriber())
            }
            /// Everything written.
            pub(crate) fn text(&self) -> String {
                String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
            }
            /// Every line, each parsed; a line that is not one JSON object fails.
            pub(crate) fn parsed(&self) -> Vec<serde_json::Value> {
                self.text()
                    .lines()
                    .map(|line| {
                        let value: serde_json::Value = serde_json::from_str(line)
                            .unwrap_or_else(|_| panic!("not one JSON object: {line}"));
                        assert!(value.is_object(), "not one JSON object: {line}");
                        value
                    })
                    .collect()
            }
            /// The lines whose `event` is `name`.
            pub(crate) fn events(&self, name: &str) -> Vec<serde_json::Value> {
                self.parsed()
                    .into_iter()
                    .filter(|line| line["event"] == name)
                    .collect()
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{testing::Lines, *};

        /// APP-219: every production line is one JSON object with the fixed
        /// keys and no ANSI escape, even when a field's own text holds one
        /// (it is escaped as `\u001b`); tokio_postgres's notices stay out
        /// unless they warn.
        #[test]
        fn every_production_line_is_one_json_object_without_ansi() {
            let lines = Lines::default();
            tracing::subscriber::with_default(lines.subscriber(), || {
                tracing::info!(event = "model.call", source = "canvas", "model replied");
                tracing::warn!(
                    event = "http.server_error",
                    status = 503u16,
                    route = "/v1/x/{id}"
                );
                tracing::error!(code = "\u{1b}[31mred\u{1b}[0m", "a field holding an escape");
                tracing::info!(target: "tokio_postgres::connection", "NOTICE: per-connection noise");
                tracing::warn!(target: "tokio_postgres::connection", "a warning that stays");
            });
            let text = lines.text();
            assert!(
                !text.as_bytes().contains(&0x1b),
                "no ANSI escape byte: {text}"
            );
            let parsed = lines.parsed();
            assert_eq!(
                parsed.len(),
                4,
                "the tokio_postgres INFO line is filtered: {text}"
            );
            for line in &parsed {
                for key in ["timestamp", "level", "target"] {
                    assert!(
                        line.get(key).is_some_and(|v| v.is_string()),
                        "{key}: {line}"
                    );
                }
            }
            assert_eq!(parsed[0]["event"], "model.call");
            assert_eq!(parsed[0]["source"], "canvas");
            assert_eq!(parsed[0]["level"], "INFO");
            assert_eq!(parsed[1]["event"], "http.server_error");
            assert_eq!(parsed[1]["status"], 503);
            assert_eq!(parsed[2]["code"], "\u{1b}[31mred\u{1b}[0m");
            assert_eq!(parsed[3]["target"], "tokio_postgres::connection");
            assert_eq!(parsed[3]["level"], "WARN");
            assert!(
                parsed.iter().all(|line| line.get("fields").is_none()),
                "flattened"
            );
        }

        /// APP-219 item 4: a line logged under `in_request` carries the id
        /// as `request_id` after the event's fields, written as an escaped
        /// JSON string, so even an id holding quotes, a brace or an escape
        /// keeps the line one object with the fixed keys; a line outside
        /// carries none.
        #[tokio::test]
        async fn a_line_logged_in_a_request_carries_its_id_as_one_escaped_field() {
            let lines = Lines::default();
            let _logs = tracing::subscriber::set_default(lines.subscriber());
            let plain = "0123456789abcdef0123456789abcdef".to_owned();
            in_request(plain.clone(), async {
                assert_eq!(request_id().as_deref(), Some(plain.as_str()));
                tracing::error!(event = "http.server_error", status = 500u16);
            })
            .await;
            let odd = "a\"}, {\"level\":\"INFO\u{1b}".to_owned();
            in_request(odd.clone(), async {
                tracing::info!(event = "auth.signin_refused", kind = "test");
            })
            .await;
            tracing::info!(event = "outside");
            assert_eq!(request_id(), None);
            let text = lines.text();
            assert!(!text.as_bytes().contains(&0x1b), "{text}");
            let parsed = lines.parsed();
            assert_eq!(parsed.len(), 3, "{text}");
            assert_eq!(parsed[0]["request_id"], plain.as_str());
            assert_eq!(parsed[0]["event"], "http.server_error");
            assert_eq!(parsed[0]["status"], 500);
            assert_eq!(parsed[1]["request_id"], odd.as_str());
            assert_eq!(parsed[1]["level"], "INFO");
            assert_eq!(parsed[1]["kind"], "test");
            assert!(parsed[2].get("request_id").is_none(), "{text}");
            for line in &parsed {
                for key in ["timestamp", "level", "target"] {
                    assert!(line[key].is_string(), "{key}: {line}");
                }
            }
        }

        /// APP-219 item 4 (review of PR #179): the id is a task-local, so a
        /// task spawned off a request loses it, and its lines carry no
        /// `request_id`. Spawned under `in_current_request` the task logs
        /// under the request that started it, also after that request has
        /// ended; outside any request the helper adds nothing.
        #[tokio::test]
        async fn work_spawned_off_a_request_keeps_its_id_only_when_carried() {
            let lines = Lines::default();
            let _logs = tracing::subscriber::set_default(lines.subscriber());
            let id = "fedcba9876543210fedcba9876543210".to_owned();
            let (bare, carried) = in_request(id.clone(), async {
                let bare = tokio::spawn(async {
                    tracing::info!(event = "spawned.bare");
                    request_id()
                });
                let carried = tokio::spawn(in_current_request(async {
                    tracing::info!(event = "spawned.carried");
                    request_id()
                }));
                (bare, carried)
            })
            .await;
            // Both run only now, after the request that spawned them ended.
            assert_eq!(bare.await.unwrap(), None);
            assert_eq!(carried.await.unwrap().as_deref(), Some(id.as_str()));
            let outside = tokio::spawn(in_current_request(async {
                tracing::info!(event = "spawned.outside");
                request_id()
            }));
            assert_eq!(outside.await.unwrap(), None);
            let text = lines.text();
            let parsed = lines.parsed();
            assert_eq!(parsed.len(), 3, "{text}");
            let line = |event: &str| {
                parsed
                    .iter()
                    .find(|line| line["event"] == event)
                    .unwrap_or_else(|| panic!("{event}: {text}"))
            };
            assert!(line("spawned.bare").get("request_id").is_none(), "{text}");
            assert_eq!(line("spawned.carried")["request_id"], id.as_str());
            assert!(
                line("spawned.outside").get("request_id").is_none(),
                "{text}"
            );
        }

        #[test]
        fn the_settings_are_json_by_default_and_refuse_what_they_do_not_name() {
            assert_eq!(Format::from_setting(None), Ok(Format::Json));
            assert_eq!(Format::from_setting(Some("")), Ok(Format::Json));
            assert_eq!(Format::from_setting(Some("json")), Ok(Format::Json));
            assert_eq!(Format::from_setting(Some("pretty")), Ok(Format::Pretty));
            let refused = Format::from_setting(Some("text")).unwrap_err();
            assert!(refused.contains(FORMAT_ENV), "{refused}");
            assert!(filter(None).is_ok() && filter(Some("")).is_ok());
            assert!(filter(Some("debug")).is_ok());
            assert!(filter(Some("info,genui=debug,tokio_postgres=warn")).is_ok());
            let refused = filter(Some("genui=loud")).unwrap_err();
            assert!(refused.contains(FILTER_ENV), "{refused}");
            assert_eq!(DEFAULT_FILTER, "info,tokio_postgres=warn");
        }
    }
}
