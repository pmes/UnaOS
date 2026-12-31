//! Web Storage (HTML §12.2).
//!
//! - [`Area`] / [`with_area`] — the storage areas the page-facing `localStorage` and `sessionStorage` read
//!   and write (AETHERNET, SR70): `localStorage` is one area per origin shared by every document of the
//!   process (so a write in one document is seen — and announced by a `storage` event — in the others);
//!   `sessionStorage` is per origin per page thread (one top-level browsing context). Both live in memory
//!   for the life of the process; the quota is [`QUOTA`] UTF-16 code units of keys plus values per area.
//! - [`PRELUDE`] — the `Storage` interface over the `__storage` native (`js::net`), with named-property
//!   access through a Proxy, and the `storage` event's receiving half.
//! - [`LocalStorage`] — the persistent per-origin JSON file store (under the platform data directory), the
//!   persistence layer a later arc wires behind the areas.
//!
//! AETHERSTORAGE (SR94) adds the rest of the Storage Standard's buckets, every one keyed by the page's
//! [`storage_key`] (origin + top-level site) and laid out under [`root_dir`]`/<area>/<`[`key_dir`]`>/`:
//!
//! - [`idb`] — the Indexed Database API 3.0 engine: databases (one `kvstore_core` file each), object
//!   stores, indexes, key ranges, cursors' positioning, the key generator, and the process-wide connection
//!   and transaction registry whose scheduler orders transactions across every document of the process.
//! - [`cache`] — the Cache API's disk store (`caches.open/match/put/delete/keys`): an index file per storage
//!   key, one body file per cached response.
//! - [`quota`] — `navigator.storage`: `estimate()` (usage summed over the key's buckets, the UA quota) and
//!   `persist()/persisted()` (the bucket mode, kept in a kvstore file).
//! - [`locks`] — the Web Locks lock manager (per storage key, process-wide: exclusive/shared, `ifAvailable`,
//!   `steal`, the request queue, `query()`).
//!
//! CHARTER: Aether — the engine half; `kvstore_core` (unaos/libs/fs) is the shared core, `js::idb`,
//! `js::cache_api`, `js::locks`, `js::sw` and `js::broadcast` are the page-facing bindings.

pub mod cache;
pub mod idb;
pub mod locks;
pub mod quota;
#[cfg(test)]
pub(crate) mod test_root;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Most UTF-16 code units (keys plus values) one storage area holds (HTML §12.2.1: "5 MiB per origin" is
/// what engines give).
pub const QUOTA: usize = 5 * 1024 * 1024;

/// One storage area: its key/value pairs in insertion order (what `key(n)` enumerates).
#[derive(Debug, Default)]
pub struct Area {
    keys: Vec<String>,
    map: HashMap<String, String>,
    units: usize,
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

impl Area {
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    pub fn key(&self, i: usize) -> Option<&str> {
        self.keys.get(i).map(String::as_str)
    }
    pub fn keys(&self) -> Vec<String> {
        self.keys.clone()
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(String::as_str)
    }
    /// Sets `k`; answers the previous value, or `Err` when the area would pass [`QUOTA`] (nothing changes).
    pub fn set(&mut self, k: &str, v: &str) -> Result<Option<String>, ()> {
        let old = self.map.get(k);
        let freed = old.map(|o| units(o) + units(k)).unwrap_or(0);
        let need = units(k) + units(v);
        if self.units - freed + need > QUOTA {
            return Err(());
        }
        self.units = self.units - freed + need;
        let prev = self.map.insert(k.to_string(), v.to_string());
        if prev.is_none() {
            self.keys.push(k.to_string());
        }
        Ok(prev)
    }
    pub fn remove(&mut self, k: &str) -> Option<String> {
        let old = self.map.remove(k)?;
        self.units -= units(k) + units(&old);
        self.keys.retain(|x| x != k);
        Some(old)
    }
    /// Empties the area; answers whether it held anything.
    pub fn clear(&mut self) -> bool {
        let had = !self.keys.is_empty();
        self.keys.clear();
        self.map.clear();
        self.units = 0;
        had
    }
}

fn local_areas() -> &'static Mutex<HashMap<String, Area>> {
    static LOCAL: OnceLock<Mutex<HashMap<String, Area>>> = OnceLock::new();
    LOCAL.get_or_init(|| Mutex::new(HashMap::new()))
}

thread_local! {
    static SESSION: RefCell<HashMap<String, Area>> = RefCell::new(HashMap::new());
}

/// Runs `f` on `origin`'s local area (`local`, process-wide) or session area (this page thread's).
pub fn with_area(local: bool, origin: &str, f: &mut dyn FnMut(&mut Area)) {
    if local {
        let mut m = local_areas().lock().unwrap_or_else(|e| e.into_inner());
        f(m.entry(origin.to_string()).or_default());
    } else {
        SESSION.with(|m| f(m.borrow_mut().entry(origin.to_string()).or_default()));
    }
}

/// The top-level site of a page (HTML §7.1.2, schemeful): the partition every storage key and every
/// partitioned cookie of the page's tree is keyed by (AETHERORIGIN, SR86).
pub fn top_level_site(top_level_url: &str) -> String {
    crate::security::origin::site_of(top_level_url)
}

/// Storage Partitioning (the storage key, HTML §12.2 / Storage §4): an area is keyed by its origin AND the
/// top-level site, so a document embedded under another site does not share `localStorage` with the same
/// origin at top level. A same-site (or top-level) document's key is its origin, which keeps every area
/// stored before partitioning addressable. (js/net.rs keys every area by it — AETHERDEBT SR93.)
pub fn storage_key(top_level_url: &str, origin: &str) -> String {
    if top_level_url.is_empty() {
        return origin.to_string();
    }
    let top = top_level_site(top_level_url);
    if origin == "null" || crate::security::origin::site_of(origin) == top {
        origin.to_string()
    } else {
        format!("{origin}^{top}")
    }
}

/// The cookie partition key (CHIPS) of a page: its top-level site (`None` for an opaque one).
pub fn cookie_partition_key(top_level_url: &str) -> Option<String> {
    let s = top_level_site(top_level_url);
    (s != "null").then_some(s)
}

/// The `Storage` interface (HTML §12.2.1) over `__storage`, and the `storage` event's receiving half.
pub const PRELUDE: &str = r#"
(function () {
    var AREA = typeof WeakMap === 'function' ? new WeakMap() : null;
    var areaOf = function (st) {
        var a = AREA.get(st);
        if (a === undefined) { throw new TypeError('Illegal invocation'); }
        return a;
    };
    function Storage() { throw new TypeError('Illegal constructor'); }
    var P = Storage.prototype;
    var def = function (name, len, f) {
        Object.defineProperty(f, 'length', { value: len });
        Object.defineProperty(P, name, { value: f, writable: true, enumerable: true, configurable: true });
    };
    var need = function (n, have, m) {
        if (have < n) {
            throw new TypeError("Failed to execute '" + m + "' on 'Storage': " + n + " argument" + (n > 1 ? 's' : '') +
                ' required, but only ' + have + ' present.');
        }
    };
    def('key', 1, function key(i) { need(1, arguments.length, 'key'); return __storage(areaOf(this), 'key', (Number(i) >>> 0)); });
    def('getItem', 1, function getItem(k) { need(1, arguments.length, 'getItem'); return __storage(areaOf(this), 'get', String(k)); });
    def('setItem', 2, function setItem(k, v) { need(2, arguments.length, 'setItem'); __storage(areaOf(this), 'set', String(k), String(v)); });
    def('removeItem', 1, function removeItem(k) { need(1, arguments.length, 'removeItem'); __storage(areaOf(this), 'remove', String(k)); });
    def('clear', 0, function clear() { __storage(areaOf(this), 'clear'); });
    Object.defineProperty(P, 'length', {
        get: function () { return __storage(areaOf(this), 'length'); }, enumerable: true, configurable: true,
    });
    Object.defineProperty(P, Symbol.toStringTag, { value: 'Storage', configurable: true });
    Object.defineProperty(globalThis, 'Storage', { value: Storage, writable: true, configurable: true, enumerable: false });

    // Named properties (WebIDL §3.9, no [LegacyOverrideBuiltIns]: a name on the prototype chain wins).
    var mk = function (area) {
        var target = Object.create(P);
        var proxy = new Proxy(target, {
            get: function (t, p, r) {
                if (typeof p === 'symbol' || p in t) { return Reflect.get(t, p, proxy); }
                var v = __storage(area, 'get', p);
                return v === null ? undefined : v;
            },
            set: function (t, p, v, r) {
                if (typeof p === 'symbol' || p in t) { return Reflect.set(t, p, v, proxy); }
                __storage(area, 'set', p, String(v));
                return true;
            },
            has: function (t, p) {
                if (typeof p === 'symbol' || p in t) { return true; }
                return __storage(area, 'get', p) !== null;
            },
            deleteProperty: function (t, p) {
                if (typeof p === 'symbol' || Object.prototype.hasOwnProperty.call(t, p)) { return Reflect.deleteProperty(t, p); }
                __storage(area, 'remove', p);
                return true;
            },
            ownKeys: function (t) { return __storage(area, 'keys').concat(Reflect.ownKeys(t)); },
            getOwnPropertyDescriptor: function (t, p) {
                if (typeof p !== 'symbol') {
                    var v = __storage(area, 'get', p);
                    if (v !== null && !(p in P)) { return { value: v, writable: true, enumerable: true, configurable: true }; }
                }
                return Reflect.getOwnPropertyDescriptor(t, p);
            },
            defineProperty: function (t, p, d) {
                if (typeof p === 'symbol' || p in P) { return Reflect.defineProperty(t, p, d); }
                __storage(area, 'set', p, String(d.value));
                return true;
            },
        });
        AREA.set(proxy, area);
        AREA.set(target, area);
        return proxy;
    };
    var ls = mk('local'), ss = mk('session');
    Object.defineProperty(globalThis, 'localStorage', { get: function () { return ls; }, configurable: true, enumerable: true });
    Object.defineProperty(globalThis, 'sessionStorage', { get: function () { return ss; }, configurable: true, enumerable: true });

    // HTML §12.2.1 "broadcast": a write in another document of this origin arrives as a task here.
    Object.defineProperty(globalThis, '__storage_event', {
        value: function (origin, key, oldValue, newValue, url) {
            // Only documents whose storage key is the writer's hear it (AETHERDEBT SR93).
            if (origin !== __storage('local', 'id')) { return; }
            __net_fire(globalThis, 'StorageEvent', 'storage',
                { key: key, oldValue: oldValue, newValue: newValue, url: url, storageArea: ls });
        },
        writable: true, configurable: true, enumerable: false,
    });
})();
"#;

/// Where a test points every storage bucket instead of the platform data directory.
fn root_override() -> &'static Mutex<Option<PathBuf>> {
    static R: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

/// Points the storage buckets ([`root_dir`]) at `dir` (KATs; `None` restores the platform directory).
pub fn set_root_dir(dir: Option<PathBuf>) {
    *root_override().lock().unwrap_or_else(|e| e.into_inner()) = dir;
}

/// The directory every AETHERSTORAGE bucket lives under: the platform data directory (the one the
/// localStorage files and the HTTP cache use), unless a test pointed it elsewhere.
pub fn root_dir() -> PathBuf {
    if let Some(d) = root_override().lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return d;
    }
    data_dir()
}

/// A storage key as one path component: `[A-Za-z0-9.-]` kept, every other byte `_XX` (hex), so two keys
/// never share a directory and none escapes its parent.
pub fn key_dir(storage_key: &str) -> String {
    let mut out = String::with_capacity(storage_key.len());
    for b in storage_key.bytes() {
        if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' {
            out.push(b as char);
        } else {
            out.push_str(&format!("_{b:02x}"));
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        out = format!("_{out}");
    }
    out
}

/// The directory of one bucket area (`idb`, `caches`, …) for one storage key.
pub fn bucket_dir(area: &str, storage_key: &str) -> PathBuf {
    root_dir().join(area).join(key_dir(storage_key))
}

/// The storage key of the running page (its origin + top-level site), or `None` for an opaque origin (no
/// storage bucket: IndexedDB, the Cache API and Web Locks throw "SecurityError"). Nested documents share the
/// top document's key for now (the incumbent realm's origin does not reach the natives — the same rule
/// `localStorage` follows in `js::net`).
pub fn page_storage_key() -> Option<String> {
    if let Some(key) = WORKER_CLIENT.with(|w| w.borrow().as_ref().map(|c| c.key.clone())) {
        return key;
    }
    let origin = crate::js::net::page_origin();
    if origin.starts_with("null") {
        return None;
    }
    Some(storage_key(&crate::js::page_url(), &origin))
}

/// Secure Contexts §3.1 for the running page (the Cache API, service workers and Web Locks need one).
pub fn page_is_secure() -> bool {
    if let Some(secure) = WORKER_CLIENT.with(|w| w.borrow().as_ref().map(|c| c.secure)) {
        return secure;
    }
    crate::security::origin::is_potentially_trustworthy_url(&crate::js::page_url())
}

/// AETHERWORKERS2 (SR125): a dedicated worker thread's storage client. A worker's storage key is its owner
/// document's (HTML §10.2.4: the worker's environment settings share the owner's storage key), so IndexedDB,
/// Web Locks and BroadcastChannel inside the worker (`js::idb`, `js::locks`, `js::broadcast`, installed in the
/// worker realm) reach the same process-wide stores the document does, taking each store's lock directly
/// (`storage::idb`'s registry and `storage::locks`' manager are `Mutex`es callable from any thread); their
/// notices come back to the worker's own inbox serial.
pub struct WorkerClient {
    /// The owner document's storage key (None: an opaque origin, storage refused).
    pub key: Option<String>,
    /// The owner document is a secure context.
    pub secure: bool,
    /// The worker's origin, serialized (what `js::net::page_origin` answers on the worker thread).
    pub origin: String,
}

thread_local! {
    static WORKER_CLIENT: RefCell<Option<WorkerClient>> = const { RefCell::new(None) };
}

/// Sets (Some, at a worker thread's start) or clears (None, at its end) this thread's [`WorkerClient`]:
/// [`page_storage_key`] and [`page_is_secure`] answer it first.
pub fn enter_worker_client(client: Option<WorkerClient>) {
    WORKER_CLIENT.with(|w| *w.borrow_mut() = client);
}

/// The worker's origin on a dedicated worker thread ([`enter_worker_client`]); None elsewhere.
pub fn worker_client_origin() -> Option<String> {
    WORKER_CLIENT.with(|w| w.borrow().as_ref().map(|c| c.origin.clone()))
}

/// AETHERWORKERS3 (SR129): the owner document's secure-context flag on a dedicated or shared worker thread
/// ([`enter_worker_client`]); None elsewhere (a service worker's realm decides from its script URL). A `data:`
/// worker's own URL is never potentially trustworthy, but its settings object's secure-context flag is its
/// creator's (HTML §10.2.4 "set up a worker environment settings object"): `caches` stays defined there and
/// refuses with SecurityError for want of a storage key, as HTML says.
pub fn worker_client_secure() -> Option<bool> {
    WORKER_CLIENT.with(|w| w.borrow().as_ref().map(|c| c.secure))
}

/// AETHERCACHE (SR88): the HTTP cache's disk tier — `http-cache/` under the same platform data directory the
/// localStorage files live in (one file per cached response, written and bounded by gneiss_pal's HttpCache).
/// AETHER-TESTROOT (SR355): under [`root_dir`], so a process that re-roots its storage re-roots this too.
pub fn http_cache_dir() -> PathBuf {
    root_dir().join("http-cache")
}

#[derive(Debug)]
pub struct LocalStorage {
    data: HashMap<String, String>,
    path: PathBuf,
}

impl LocalStorage {
    /// Opens (or creates empty) the store at `path`.
    pub fn new(path: PathBuf) -> Self {
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default();
        Self { data, path }
    }

    /// The store file for `origin` (sanitized to a file name) under the platform data directory.
    pub fn for_origin(origin: &str) -> Self {
        let sanitized = origin.replace(|c: char| !c.is_alphanumeric(), "_");
        let dir = data_dir();
        let _ = fs::create_dir_all(&dir);
        Self::new(dir.join(format!("{sanitized}.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get_item(&self, key: &str) -> Option<&str> {
        self.data.get(key).map(String::as_str)
    }

    pub fn set_item(&mut self, key: &str, value: &str) {
        self.data.insert(key.to_string(), value.to_string());
        self.save();
    }

    pub fn remove_item(&mut self, key: &str) {
        self.data.remove(key);
        self.save();
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.save();
    }

    fn save(&self) {
        if let Ok(content) = serde_json::to_string(&self.data) {
            if let Err(e) = gneiss_pal::fs::save_bytes(&self.path, content.as_bytes()) {
                eprintln!("aether: {} was not saved ({e}); it is as it was", self.path.display());
            }
        }
    }
}

/// AETHER-TESTROOT (LEDGER SR355): the platform data directory (`ProjectDirs` "UnaOS"/"Aether") — the ONE
/// lookup the storage buckets, the HTTP cache and the localStorage files resolve through (via [`data_dir`]).
pub fn platform_data_dir() -> PathBuf {
    directories::ProjectDirs::from("", "UnaOS", "Aether")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("/tmp/aether_storage"))
}

/// Where storage lives when no test re-rooted it: the platform data directory.
#[cfg(not(test))]
fn data_dir() -> PathBuf {
    platform_data_dir()
}

/// A lib-test build's default storage directory: the test process's own ([`test_root::process_dir`]), so no
/// `cargo test -p aether --lib` reaches the person's data directory, guard held or not.
#[cfg(test)]
fn data_dir() -> PathBuf {
    test_root::process_dir()
}

/// AETHER-TESTROOT: empties the process-wide `localStorage` areas (`test_root::TestRoot` on acquire and drop).
#[cfg(test)]
pub(crate) fn reset_local_areas_for_test() {
    local_areas().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// ---- AETHERTESTROOTS (LEDGER SR696): one process-wide storage root for the integration binaries (named tail block) ----

/// AETHER-TESTROOT-INTEG: re-roots this process's storage once, at `<tmp>/aether-<name>-<pid>` (an integration
/// binary passes `env!("CARGO_TARGET_TMPDIR")`), and returns the root. ONE root per process: the first call wins
/// and every later call, under any name, returns that same root (cargo runs a binary's tests on parallel threads).
/// Order: call it before the binary's first `AetherEngine::new` and its first fetch — text_host's font index dir is
/// set once (`db::set_cache_dir`) and the HTTP cache binds [`http_cache_dir`] at its first request — so it registers
/// the font index dir ([`crate::fonts::register_db_cache`]) itself, right after re-rooting.
pub fn init_root(tmp: impl AsRef<Path>, name: &str) -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = tmp.as_ref().join(format!("aether-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        set_root_dir(Some(dir.clone()));
        crate::fonts::register_db_cache();
        dir
    })
    .clone()
}

// ---- AETHERFONTDBCACHEONEDIR (LEDGER SR746): the platform root test (named tail block) ----

/// True when [`root_dir`] is the PLATFORM data directory: no root override is set ([`set_root_dir`]: a lib
/// `TestRoot`, an integration binary's [`init_root`]) and this is not a lib-test build (whose default root is
/// `test_root::process_dir`). `fonts::db_cache_dir` hands text_host its shared default dir only then.
pub fn root_is_platform() -> bool {
    !cfg!(test) && root_override().lock().unwrap_or_else(|e| e.into_inner()).is_none()
}
