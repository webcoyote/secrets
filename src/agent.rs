//! `secrets agent`: keeps the 1Password methods' values in memory for a
//! while (see cache.rs), like ssh-agent keeps keys, so nothing is written to
//! disk. Unix only.
//!
//! The agent listens on a Unix socket in a directory only you can use, and
//! accepts connections only from your user. `secrets` starts it the first
//! time it has values to keep, and it exits once it holds nothing. Each
//! connection carries one request and one reply, a line of JSON each.
//!
//! Each protocol version has its own agent and socket (agent-vN.sock), so
//! builds of secrets that speak the same protocol share one agent, and
//! others run their own beside it instead of replacing it. The `drop`,
//! `stop` and `status` requests never change, so any version can clear a
//! copy from every agent after `set`, and stop or show them all.
//!
//! Values are encrypted in memory, with a key that's never swapped or
//! (on Linux) included in a core dump: see Key.
//!
//! Anything running as you can ask the agent for the values, as it could
//! read a file of yours: the agent keeps them off the disk and out of other
//! users' reach, not away from your own programs.

#[cfg(unix)]
pub use unix::*;

#[cfg(not(unix))]
pub use other::*;

#[cfg(not(unix))]
mod other {
    use std::path::Path;
    use std::time::Duration;

    use anyhow::Result;

    use crate::exit;
    use crate::store::Values;

    fn unsupported() -> anyhow::Error {
        exit(2, "secrets agent (SECRETS_CACHE) needs a Unix system")
    }

    pub fn check_supported() -> Result<()> {
        Err(unsupported())
    }
    pub fn get(_key: &str) -> Option<Values> {
        None
    }
    pub fn put(_key: &str, _values: &Values, _idle: Duration, _max: Duration, _stamp: &Path) {}
    pub fn forget(_key: &str) {}
    pub fn status() -> Result<()> {
        Err(unsupported())
    }
    pub fn stop() -> Result<()> {
        Err(unsupported())
    }
    pub fn serve() -> Result<()> {
        Err(unsupported())
    }
}

#[cfg(unix)]
mod unix {
    use std::collections::HashMap;
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};
    use chacha20poly1305::aead::rand_core::RngCore;
    use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};
    use serde_json::{Value, json};
    use zeroize::{Zeroize, Zeroizing};

    use crate::settings::create_private_dir;
    use crate::store::Values;

    /// The protocol `get` and `put` speak. A change gets its own agent
    /// (agent-vN.sock); `drop`, `stop` and `status` must never change.
    const PROTOCOL: u32 = 1;
    /// The version of secrets, shown by `secrets agent status`.
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    /// How long the agent waits for a client to send or read its line.
    const IO_TIMEOUT: Duration = Duration::from_secs(5);
    /// How long the agent stays up holding nothing, so a start-up isn't
    /// followed by an immediate exit.
    const LINGER: Duration = Duration::from_secs(10);
    /// The largest request accepted: values are small, but not tiny.
    const MAX_REQUEST: u64 = 16 << 20;

    pub fn check_supported() -> Result<()> {
        Ok(())
    }

    /// The agents' directory: $XDG_RUNTIME_DIR/secrets-agent-UID, else in
    /// $TMPDIR (per user on macOS), else /tmp. The UID keeps users apart in
    /// a shared /tmp.
    fn dir() -> PathBuf {
        let base = ["XDG_RUNTIME_DIR", "TMPDIR"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .find(|d| d.is_absolute())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        // SAFETY: getuid has no preconditions and can't fail
        base.join(format!("secrets-agent-{}", unsafe { libc::getuid() }))
    }

    /// This protocol's socket.
    fn socket() -> PathBuf {
        dir().join(format!("agent-v{PROTOCOL}.sock"))
    }

    /// DIR, if it's a directory (not a link) of this user's that nobody else
    /// can use: another user could make one in a shared /tmp to collect
    /// values. Err says why it isn't safe; Ok(false), that it doesn't exist.
    fn check_dir(dir: &Path) -> Result<bool> {
        let meta = match fs::symlink_metadata(dir) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        // SAFETY: as in dir()
        let uid = unsafe { libc::getuid() };
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            bail!(
                "{} isn't a private directory of yours: delete it",
                dir.display()
            );
        }
        Ok(true)
    }

    /// Whether the agents' directory is safe to use, reporting why not.
    fn dir_usable() -> bool {
        match check_dir(&dir()) {
            Ok(exists) => exists,
            Err(e) => {
                eprintln!("secrets agent: {e:#}");
                false
            }
        }
    }

    /// A connection to the agent at SOCKET, if it's running.
    fn connect_to(socket: &Path) -> Option<UnixStream> {
        let stream = UnixStream::connect(socket).ok()?;
        stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
        stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
        Some(stream)
    }

    /// A connection to this protocol's agent, if it's running.
    fn connect() -> Option<UnixStream> {
        if !dir_usable() {
            return None;
        }
        connect_to(&socket())
    }

    /// Every agent's socket, whatever its protocol.
    fn sockets() -> Vec<PathBuf> {
        if !dir_usable() {
            return Vec::new();
        }
        let mut sockets: Vec<PathBuf> = fs::read_dir(dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("agent-v") && n.ends_with(".sock"))
            })
            .collect();
        sockets.sort();
        sockets
    }

    /// Send REQUEST (adding the protocol and version) and read the reply.
    fn call(mut stream: UnixStream, mut request: Value) -> Result<Value> {
        request["protocol"] = PROTOCOL.into();
        request["version"] = VERSION.into();
        let mut line = Zeroizing::new(serde_json::to_vec(&request)?);
        wipe(&mut request);
        line.push(b'\n');
        stream.write_all(&line)?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply)?;
        let reply: Value = serde_json::from_str(&reply).context("no reply from secrets agent")?;
        if reply["ok"] != true {
            bail!(
                "secrets agent: {}",
                reply["error"].as_str().unwrap_or("failed")
            );
        }
        Ok(reply)
    }

    /// KEY's values, if this protocol's agent has them.
    pub fn get(key: &str) -> Option<Values> {
        let reply = call(connect()?, json!({ "op": "get", "key": key })).ok()?;
        parse_values(&reply["values"])
    }

    fn parse_values(values: &Value) -> Option<Values> {
        values
            .as_array()?
            .iter()
            .map(|pair| {
                Some((
                    pair.get(0)?.as_str()?.to_string(),
                    pair.get(1)?.as_str()?.to_string(),
                ))
            })
            .collect()
    }

    /// Give the agent VALUES as KEY, starting it if needed. A failure is
    /// reported, but doesn't stop the values from loading.
    pub fn put(key: &str, values: &Values, idle: Duration, max: Duration, stamp: &Path) {
        let request = json!({
            "op": "put",
            "key": key,
            "values": values,
            "idle": idle.as_secs(),
            "max": max.as_secs(),
            "stamp": stamp,
        });
        let result = match connect() {
            Some(stream) => Ok(stream),
            None => start(),
        }
        .and_then(|stream| call(stream, request));
        if let Err(e) = result {
            eprintln!("secrets: couldn't keep the settings in secrets agent: {e:#}");
        }
    }

    /// Start this protocol's agent and connect to it.
    fn start() -> Result<UnixStream> {
        let dir = dir();
        create_private_dir(&dir)?;
        check_dir(&dir)?;
        let exe = std::env::current_exe()?;
        let mut cmd = Command::new(exe);
        cmd.args(["agent", "serve"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Not the shell's settings, nor a 1Password session
            .env_clear();
        for var in ["XDG_RUNTIME_DIR", "TMPDIR", "HOME"] {
            if let Some(value) = std::env::var_os(var) {
                cmd.env(var, value);
            }
        }
        // `agent serve` forks and returns at once; its child is the agent
        let status = cmd.status().context("can't start secrets agent")?;
        if !status.success() {
            bail!("secrets agent failed to start");
        }
        for _ in 0..100 {
            if let Some(stream) = connect() {
                return Ok(stream);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        bail!("secrets agent didn't start")
    }

    /// Tell every agent to drop KEY (after set and import): another
    /// version's agent would otherwise keep the old values.
    pub fn forget(key: &str) {
        for socket in sockets() {
            if let Some(stream) = connect_to(&socket) {
                let _ = call(stream, json!({ "op": "drop", "key": key }));
            }
        }
    }

    /// `secrets agent status`: what every agent holds, never values.
    pub fn status() -> Result<()> {
        let running: Vec<(PathBuf, Value)> = sockets()
            .into_iter()
            .filter_map(|socket| {
                let reply = call(connect_to(&socket)?, json!({ "op": "status" })).ok()?;
                Some((socket, reply))
            })
            .collect();
        if running.is_empty() {
            println!("secrets agent isn't running");
        }
        for (socket, reply) in running {
            println!(
                "secrets agent {} (pid {}), {}",
                reply["agent"].as_str().unwrap_or("?"),
                reply["pid"],
                socket.display()
            );
            let entries = reply["entries"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if entries.is_empty() {
                println!("Holding nothing");
            }
            for e in entries {
                let secs = |k: &str| Duration::from_secs(e[k].as_u64().unwrap_or(0));
                println!(
                    "{}: {} settings, fetched {} ago, expires in {} unless used (at most {})",
                    e["key"].as_str().unwrap_or("?"),
                    e["count"],
                    show(secs("age")),
                    show(secs("idle_left")),
                    show(secs("max_left")),
                );
            }
        }
        Ok(())
    }

    /// `secrets agent stop`: drop every value and stop every agent.
    pub fn stop() -> Result<()> {
        let running: Vec<PathBuf> = sockets()
            .into_iter()
            .filter(|s| connect_to(s).is_some())
            .collect();
        if running.is_empty() {
            println!("secrets agent isn't running");
            return Ok(());
        }
        for socket in &running {
            if let Some(stream) = connect_to(socket) {
                let _ = call(stream, json!({ "op": "stop" }));
            }
        }
        for _ in 0..100 {
            if running.iter().all(|s| connect_to(s).is_none()) {
                println!("Stopped secrets agent");
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        bail!("secrets agent didn't stop")
    }

    /// 1h05m, 12m, 45s.
    fn show(d: Duration) -> String {
        let s = d.as_secs();
        match (s / 3600, s / 60 % 60, s % 60) {
            (0, 0, s) => format!("{s}s"),
            (0, m, _) => format!("{m}m"),
            (h, m, _) => format!("{h}h{m:02}m"),
        }
    }

    /// Overwrite every string in VALUE: requests and replies carry values.
    /// (serde_json's own buffers, while parsing, aren't reachable.)
    fn wipe(value: &mut Value) {
        match value {
            Value::String(s) => s.zeroize(),
            Value::Array(items) => items.iter_mut().for_each(wipe),
            Value::Object(map) => map.values_mut().for_each(wipe),
            _ => {}
        }
    }

    /// The agent's encryption key: random, made at start-up, never written
    /// out. It lives in a page of its own that's locked in memory, so it's
    /// never swapped, and on Linux left out of core dumps (MADV_DONTDUMP),
    /// which can be written by a crash handler (systemd-coredump, apport)
    /// whatever the core size limit. Values are encrypted with it, so a
    /// dump or swap holds only ciphertext.
    struct Key {
        page: *mut u8,
        len: usize,
    }

    // SAFETY: the page is only read after creation, and freed once, in drop
    unsafe impl Send for Key {}
    unsafe impl Sync for Key {}

    const KEY_LEN: usize = 32;

    impl Key {
        fn new() -> Result<Self> {
            // SAFETY: sysconf has no preconditions
            let len = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })
                .unwrap_or(4096)
                .max(KEY_LEN);
            // SAFETY: an anonymous private mapping, checked below
            let page = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANON,
                    -1,
                    0,
                )
            };
            if page == libc::MAP_FAILED {
                bail!("can't map memory: {}", std::io::Error::last_os_error());
            }
            let key = Key {
                page: page.cast(),
                len,
            };
            // SAFETY: page is a mapping of len bytes
            if unsafe { libc::mlock(page, len) } != 0 {
                bail!("can't lock memory: {}", std::io::Error::last_os_error());
            }
            #[cfg(any(target_os = "linux", target_os = "android"))]
            // SAFETY: as above
            if unsafe { libc::madvise(page, len, libc::MADV_DONTDUMP) } != 0 {
                bail!(
                    "can't keep the key out of core dumps: {}",
                    std::io::Error::last_os_error()
                );
            }
            let mut key = key;
            OsRng.fill_bytes(key.bytes_mut());
            Ok(key)
        }

        fn bytes(&self) -> &[u8] {
            // SAFETY: page is a mapping of len >= KEY_LEN bytes
            unsafe { std::slice::from_raw_parts(self.page, KEY_LEN) }
        }

        fn bytes_mut(&mut self) -> &mut [u8] {
            // SAFETY: as in bytes, and &mut self is exclusive
            unsafe { std::slice::from_raw_parts_mut(self.page, KEY_LEN) }
        }

        /// A cipher with the key; it overwrites its copy when dropped.
        fn cipher(&self) -> XChaCha20Poly1305 {
            XChaCha20Poly1305::new_from_slice(self.bytes()).expect("32-byte key")
        }

        /// PLAINTEXT encrypted, under a random nonce.
        fn seal(&self, plaintext: &[u8]) -> Result<Sealed> {
            let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
            let ciphertext = self
                .cipher()
                .encrypt(&nonce, plaintext)
                .map_err(|_| anyhow::anyhow!("can't encrypt"))?;
            Ok(Sealed { nonce, ciphertext })
        }

        /// SEALED decrypted, overwritten when dropped.
        fn open(&self, sealed: &Sealed) -> Result<Zeroizing<Vec<u8>>> {
            let plaintext = self
                .cipher()
                .decrypt(&sealed.nonce, sealed.ciphertext.as_slice())
                .map_err(|_| anyhow::anyhow!("can't decrypt"))?;
            Ok(Zeroizing::new(plaintext))
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            self.bytes_mut().zeroize();
            // SAFETY: page is a mapping of len bytes, unmapped only here
            unsafe {
                libc::munlock(self.page.cast(), self.len);
                libc::munmap(self.page.cast(), self.len);
            }
        }
    }

    struct Sealed {
        nonce: XNonce,
        ciphertext: Vec<u8>,
    }

    /// A project's values in the agent, encrypted.
    struct Entry {
        values: Sealed,
        count: usize,
        fetched: Instant,
        used: Instant,
        idle: Duration,
        max: Duration,
        /// Rewritten when the maximum is reached, so direnv reloads
        stamp: PathBuf,
    }

    struct State {
        key: Key,
        entries: HashMap<String, Entry>,
        /// The last request, or when the agent started
        active: Instant,
    }

    impl State {
        /// Drop expired entries. Those at their maximum also rewrite their
        /// stamp, so every shell that loaded them reloads.
        fn expire(&mut self) {
            let now = Instant::now();
            self.entries.retain(|_, e| {
                if now.duration_since(e.fetched) >= e.max {
                    touch(&e.stamp);
                    false
                } else {
                    now.duration_since(e.used) < e.idle
                }
            });
        }
    }

    /// What Project::touch_stamp writes.
    fn touch(stamp: &Path) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        if let Some(parent) = stamp.parent() {
            let _ = create_private_dir(parent);
        }
        let _ = fs::write(stamp, format!("{now}\n"));
    }

    /// `secrets agent serve`, which `secrets` runs: become this protocol's
    /// agent in the background, unless it's already running.
    pub fn serve() -> Result<()> {
        // Fork, so the agent isn't a child of the shell or of the command
        // `secrets run` became: the parent returns at once.
        // SAFETY: no other threads exist yet
        match unsafe { libc::fork() } {
            -1 => bail!("can't fork: {}", std::io::Error::last_os_error()),
            0 => {}
            _ => return Ok(()),
        }
        // SAFETY: setsid has no preconditions; failure is harmless
        unsafe { libc::setsid() };
        harden();

        let dir = dir();
        create_private_dir(&dir)?;
        check_dir(&dir)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(dir.join(format!("agent-v{PROTOCOL}.lock")))?;
        // One agent per protocol: whoever holds the lock. Another may be
        // starting, or stopping (it holds the lock until it exits).
        let mut locked = false;
        for _ in 0..100 {
            // SAFETY: the file descriptor is open
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                locked = true;
                break;
            }
            if connect().is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !locked {
            bail!("another secrets agent holds its lock");
        }

        let socket = socket();
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;

        let state = Arc::new(Mutex::new(State {
            key: Key::new()?,
            entries: HashMap::new(),
            active: Instant::now(),
        }));
        {
            let state = Arc::clone(&state);
            let socket = socket.clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                    state.expire();
                    if state.entries.is_empty() && state.active.elapsed() >= LINGER {
                        quit(&socket);
                    }
                }
            });
        }
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            // SAFETY: as in dir()
            if peer_uid(&stream) != Some(unsafe { libc::getuid() }) {
                continue;
            }
            let stop = handle(stream, &state).unwrap_or(false);
            if stop {
                quit(&socket);
            }
        }
        Ok(())
    }

    /// Remove the socket and exit, dropping every value with the process.
    fn quit(socket: &Path) -> ! {
        let _ = fs::remove_file(socket);
        std::process::exit(0)
    }

    /// Answer one request. True when it asks the agent to stop.
    fn handle(stream: UnixStream, state: &Mutex<State>) -> Result<bool> {
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        let mut line = Zeroizing::new(String::new());
        BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line)?;
        let mut request: Value = serde_json::from_str(&line)?;
        let op = request["op"].as_str().unwrap_or("").to_string();
        let mut reply = {
            let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
            state.active = Instant::now();
            state.expire();
            answer(&op, &request, &mut state)
        };
        wipe(&mut request);
        let mut bytes = Zeroizing::new(serde_json::to_vec(&reply)?);
        wipe(&mut reply);
        bytes.push(b'\n');
        (&stream).write_all(&bytes)?;
        Ok(op == "stop")
    }

    fn answer(op: &str, request: &Value, state: &mut State) -> Value {
        let key = request["key"].as_str().unwrap_or("").to_string();
        // drop, stop and status never change (see the module comment)
        match op {
            "stop" => return json!({ "ok": true }),
            "drop" => {
                state.entries.remove(&key);
                return json!({ "ok": true });
            }
            "status" => return status_reply(state),
            _ => {}
        }
        if request["protocol"] != PROTOCOL {
            return json!({ "ok": false, "error": format!("{op} needs protocol {PROTOCOL}") });
        }
        match op {
            "get" => {
                let Some(e) = state.entries.get_mut(&key) else {
                    return json!({ "ok": true, "values": null });
                };
                e.used = Instant::now();
                let values = state
                    .key
                    .open(&e.values)
                    .ok()
                    .and_then(|plain| serde_json::from_slice::<Value>(&plain).ok());
                match values {
                    Some(values) => json!({ "ok": true, "values": values }),
                    None => json!({ "ok": false, "error": "can't read the values" }),
                }
            }
            "put" => {
                let (Some(count), Some(idle), Some(max), Some(stamp)) = (
                    request["values"].as_array().map(Vec::len),
                    request["idle"].as_u64(),
                    request["max"].as_u64(),
                    request["stamp"].as_str(),
                ) else {
                    return json!({ "ok": false, "error": "bad put request" });
                };
                if parse_values(&request["values"]).is_none() {
                    return json!({ "ok": false, "error": "bad values" });
                }
                let sealed = serde_json::to_vec(&request["values"])
                    .map(Zeroizing::new)
                    .map_err(anyhow::Error::from)
                    .and_then(|plain| state.key.seal(&plain));
                let Ok(values) = sealed else {
                    return json!({ "ok": false, "error": "can't keep the values" });
                };
                let now = Instant::now();
                state.entries.insert(
                    key,
                    Entry {
                        values,
                        count,
                        fetched: now,
                        used: now,
                        idle: Duration::from_secs(idle),
                        max: Duration::from_secs(max),
                        stamp: PathBuf::from(stamp),
                    },
                );
                json!({ "ok": true })
            }
            _ => json!({ "ok": false, "error": format!("unknown request {op:?}") }),
        }
    }

    fn status_reply(state: &State) -> Value {
        let now = Instant::now();
        let mut entries: Vec<Value> = state
            .entries
            .iter()
            .map(|(key, e)| {
                let age = now.duration_since(e.fetched);
                let idle = now.duration_since(e.used);
                json!({
                    "key": key,
                    "count": e.count,
                    "age": age.as_secs(),
                    "idle_left": e.idle.saturating_sub(idle).as_secs(),
                    "max_left": e.max.saturating_sub(age).as_secs(),
                })
            })
            .collect();
        entries.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
        json!({
            "ok": true,
            "agent": format!("{VERSION}, protocol {PROTOCOL}"),
            "pid": std::process::id(),
            "entries": entries,
        })
    }

    /// The user ID of the process at the other end of STREAM.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn peer_uid(stream: &UnixStream) -> Option<u32> {
        // SAFETY: ucred is plain data; all zeros is valid
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: cred and len are valid for getsockopt to fill
        let r = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        (r == 0).then_some(cred.uid)
    }

    /// The user ID of the process at the other end of STREAM.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn peer_uid(stream: &UnixStream) -> Option<u32> {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: uid and gid are valid for getpeereid to fill
        let r = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
        (r == 0).then_some(uid)
    }

    /// Keep the agent out of core dumps and debuggers, where the system
    /// allows. Linux crash handlers can still dump it, which is why values
    /// are encrypted with a key that dumps leave out (see Key).
    fn harden() {
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: plain system calls with valid arguments; failures are
        // ignored, as each is a precaution
        unsafe {
            libc::setrlimit(libc::RLIMIT_CORE, &none);
            #[cfg(any(target_os = "linux", target_os = "android"))]
            libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
            #[cfg(target_os = "macos")]
            libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn durations_shown() {
            assert_eq!(show(Duration::from_secs(45)), "45s");
            assert_eq!(show(Duration::from_secs(12 * 60 + 5)), "12m");
            assert_eq!(show(Duration::from_secs(3600 + 5 * 60)), "1h05m");
        }

        #[test]
        fn values_round_trip() {
            let values: Values = vec![("A".into(), "x y".into()), ("B".into(), String::new())];
            assert_eq!(parse_values(&json!(values)), Some(values));
            assert_eq!(parse_values(&json!(null)), None);
            assert_eq!(parse_values(&json!([["A"]])), None);
        }

        #[test]
        fn sealed_values_are_encrypted() {
            let key = Key::new().unwrap();
            let secret = b"hunter2-very-secret-token";
            let a = key.seal(secret).unwrap();
            let b = key.seal(secret).unwrap();
            assert!(!a.ciphertext.windows(secret.len()).any(|w| w == secret));
            // A fresh nonce each time
            assert_ne!(a.nonce, b.nonce);
            assert_eq!(key.open(&a).unwrap().as_slice(), secret);
            // Another key can't read it, nor can anyone change it
            assert!(Key::new().unwrap().open(&a).is_err());
            let mut tampered = Sealed {
                nonce: a.nonce,
                ciphertext: a.ciphertext.clone(),
            };
            tampered.ciphertext[0] ^= 1;
            assert!(key.open(&tampered).is_err());
        }

        #[test]
        fn wipe_clears_strings() {
            let mut v = json!({ "values": [["A", "secret"]], "n": 1 });
            wipe(&mut v);
            assert_eq!(v["values"][0][1], json!(""));
            assert_eq!(v["n"], json!(1));
        }
    }
}
