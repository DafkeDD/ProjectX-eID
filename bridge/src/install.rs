//! Installeren per gebruiker (geen administratorrechten), met autostart en een snelkoppeling naar de
//! testpagina. Zelfde mappen, bestanden en registersleutels als `packages/eid/src/node/install.ts`,
//! zodat het Rust-programma een Node-installatie gewoon bijwerkt (en omgekeerd).
//!
//! Alles wat het systeem aanraakt gaat via `System`, zodat het zonder echte installatie te testen is.

use crate::bridge::VERSION;
use crate::config::{merge_install, origin_key, union, Config, Resolved};
use crate::error::{EidError, Result};
use crate::origin::assert_pattern;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "DafkeDD eID";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\DafkeDD-eID";
const LAUNCH_AGENT: &str = "be.dafkedd.eid";
const SYSTEMD_UNIT: &str = "dafkedd-eid.service";
const SHORTCUT: &str = "DafkeDD eID testen";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

pub trait System {
    fn os(&self) -> Os;
    fn env(&self, name: &str) -> Option<String>;
    fn uid(&self) -> u32;
    fn pid(&self) -> u32;
    fn exe(&self) -> String;
    fn exists(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Option<String>;
    fn mkdir(&self, path: &str) -> std::io::Result<()>;
    fn copy(&self, from: &str, to: &str) -> std::io::Result<()>;
    fn write(&self, path: &str, content: &str) -> std::io::Result<()>;
    fn chmod(&self, path: &str, mode: u32);
    fn remove(&self, path: &str);
    /// Voert een commando uit en geeft de exitcode.
    fn run(&self, command: &str, args: &[&str]) -> i32;
    /// Start een proces los van dit proces, zonder venster.
    fn spawn(&self, command: &str, args: &[&str]);
    /// Antwoordt het programma op deze poort?
    fn is_running(&self, port: u16) -> bool;
    fn sleep(&self, ms: u64);
}

pub struct Paths {
    pub dir: String,
    pub exe: String,
    pub config: String,
    pub log: String,
    autostart: String,
    shortcut: String,
}

impl Paths {
    pub fn of(sys: &dyn System) -> Self {
        let get = |name: &str| sys.env(name).filter(|v| !v.is_empty());
        let (sep, dir, autostart, shortcut, exe) = match sys.os() {
            Os::Windows => {
                let home = get("USERPROFILE").unwrap_or_default();
                let local = get("LOCALAPPDATA").unwrap_or_else(|| format!(r"{home}\AppData\Local"));
                let roaming = get("APPDATA").unwrap_or_else(|| format!(r"{home}\AppData\Roaming"));
                let dir = format!(r"{local}\DafkeDD\eid");
                let shortcut = format!(r"{roaming}\Microsoft\Windows\Start Menu\Programs\{SHORTCUT}.url");
                ('\\', dir.clone(), format!(r"{dir}\start-hidden.js"), shortcut, "dafke-eid.exe")
            }
            Os::Mac => {
                let home = get("HOME").unwrap_or_default();
                let dir = format!("{home}/Library/Application Support/DafkeDD/eid");
                let agent = format!("{home}/Library/LaunchAgents/{LAUNCH_AGENT}.plist");
                ('/', dir, agent, format!("{home}/Applications/{SHORTCUT}.webloc"), "dafke-eid")
            }
            Os::Linux => {
                let home = get("HOME").unwrap_or_default();
                let data = get("XDG_DATA_HOME").unwrap_or_else(|| format!("{home}/.local/share"));
                let config = get("XDG_CONFIG_HOME").unwrap_or_else(|| format!("{home}/.config"));
                let unit = format!("{config}/systemd/user/{SYSTEMD_UNIT}");
                ('/', format!("{data}/dafkedd/eid"), unit, format!("{data}/applications/dafkedd-eid-testen.desktop"), "dafke-eid")
            }
        };
        let inside = |name: &str| format!("{dir}{sep}{name}");
        Self { exe: inside(exe), config: inside("config.json"), log: inside("dafke-eid.log"), dir, autostart, shortcut }
    }

    fn setup_uninstaller(&self) -> String {
        format!(r"{}\unins000.exe", self.dir)
    }
}

fn parent(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or("", |i| &path[..i])
}

/// Draait dit programma vanuit de installatiemap?
pub fn running_installed(sys: &dyn System) -> bool {
    let (dir, exe) = (Paths::of(sys).dir, sys.exe());
    match sys.os() {
        Os::Windows => parent(&exe).eq_ignore_ascii_case(&dir),
        _ => parent(&exe) == dir,
    }
}

fn from_setup(sys: &dyn System, paths: &Paths) -> bool {
    sys.os() == Os::Windows && sys.exists(&paths.setup_uninstaller())
}

// --- bestanden die we schrijven ---

/// JScript (geen VBScript: dat wordt uitgefaseerd) dat het programma zonder venster start.
fn windows_launcher(exe: &str) -> String {
    // Alleen ASCII: zo maakt het niet uit in welke tekenset Windows het bestand leest (bv. C:\Users\Zoë).
    let mut quoted = String::new();
    for unit in format!("\"{exe}\" serve").encode_utf16() {
        match char::from_u32(unit.into()) {
            Some(c @ ('"' | '\\')) => quoted.extend(['\\', c]),
            Some(c) if c == ' ' || c.is_ascii_graphic() => quoted.push(c),
            _ => quoted += &format!("\\u{unit:04x}"),
        }
    }
    format!(
        "// Start DafkeDD eID zonder consolevenster. Gemaakt door dafke-eid install.\r\n\
         var shell = new ActiveXObject(\"WScript.Shell\");\r\nshell.Run(\"{quoted}\", 0, false);\r\n"
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plist(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{body}</dict>\n</plist>\n"
    )
}

fn mac_launch_agent(exe: &str) -> String {
    plist(&format!(
        "  <key>Label</key>\n  <string>{LAUNCH_AGENT}</string>\n\
         \x20 <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>\n    <string>serve</string>\n  </array>\n\
         \x20 <key>RunAtLoad</key>\n  <true/>\n\
         \x20 <key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n\
         \x20 <key>ProcessType</key>\n  <string>Background</string>\n\
         \x20 <key>StandardOutPath</key>\n  <string>/dev/null</string>\n\
         \x20 <key>StandardErrorPath</key>\n  <string>/dev/null</string>\n",
        xml(exe)
    ))
}

fn linux_unit(exe: &str) -> String {
    format!(
        "[Unit]\nDescription=DafkeDD eID (eID-lezer voor websites)\n\n\
         [Service]\nExecStart=\"{exe}\" serve\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n"
    )
}

fn shortcut(os: Os, url: &str) -> String {
    match os {
        Os::Windows => format!("[InternetShortcut]\r\nURL={url}\r\n"),
        Os::Mac => plist(&format!("  <key>URL</key>\n  <string>{}</string>\n", xml(url))),
        Os::Linux => format!("[Desktop Entry]\nType=Link\nName={SHORTCUT}\nURL={url}\nIcon=web-browser\n"),
    }
}

// --- installeren ---

pub struct Installed {
    pub paths: Paths,
    pub url: String,
    pub running: bool,
    pub upgraded: bool,
}

fn stop_running(sys: &dyn System) {
    match sys.os() {
        Os::Windows => {
            let not_me = format!("PID ne {}", sys.pid());
            sys.run("taskkill", &["/F", "/FI", "IMAGENAME eq dafke-eid.exe", "/FI", &not_me]);
        }
        Os::Mac => {
            sys.run("launchctl", &["bootout", &format!("gui/{}/{LAUNCH_AGENT}", sys.uid())]);
        }
        Os::Linux => {
            sys.run("systemctl", &["--user", "stop", SYSTEMD_UNIT]);
        }
    }
}

fn wait_until_running(sys: &dyn System, port: u16) -> bool {
    (0..20).any(|_| {
        let running = sys.is_running(port);
        if !running {
            sys.sleep(500);
        }
        running
    })
}

fn write(sys: &dyn System, path: &str, content: &str) -> Result<()> {
    let result = sys.mkdir(parent(path)).and_then(|()| sys.write(path, content));
    result.map_err(|e| EidError::internal(format!("Kan {path} niet schrijven: {e}")))
}

fn start_hidden(sys: &dyn System, paths: &Paths) {
    sys.spawn("wscript.exe", &["//E:jscript", "//B", &paths.autostart]);
}

pub fn install(sys: &dyn System, given: Config, embedded: Config, setup_flag: bool) -> Result<Installed> {
    let paths = Paths::of(sys);
    let os = sys.os();
    let upgraded = sys.exists(&paths.exe);
    let via_setup = os == Os::Windows && (setup_flag || from_setup(sys, &paths));

    // Een kapotte config.json: opnieuw beginnen met de nieuwe of ingebakken instellingen.
    let existing = sys.read(&paths.config).filter(|_| upgraded).and_then(|text| Config::parse(&text, &paths.config).ok());
    let merged = merge_install(embedded, existing, given);
    let port = merged.clone().resolve().port;
    let url = format!("http://127.0.0.1:{port}/");

    stop_running(sys);
    let me = sys.exe();
    let same = if os == Os::Windows { me.eq_ignore_ascii_case(&paths.exe) } else { me == paths.exe };
    if !same {
        // Bij een update kan het oude programma nog even vastzitten: een paar keer proberen.
        let mut attempts = 0;
        while let Err(e) = sys.mkdir(&paths.dir).and_then(|()| sys.copy(&me, &paths.exe)) {
            attempts += 1;
            if attempts > 10 {
                return Err(EidError::internal(format!("Kan {} niet schrijven. Draait het programma nog? ({e})", paths.exe)));
            }
            sys.sleep(300);
        }
    }
    sys.chmod(&paths.exe, 0o755);
    write(sys, &paths.config, &merged.to_file())?;
    sys.chmod(&paths.config, 0o600);

    let autostart = match os {
        Os::Windows => windows_launcher(&paths.exe),
        Os::Mac => mac_launch_agent(&paths.exe),
        Os::Linux => linux_unit(&paths.exe),
    };
    write(sys, &paths.autostart, &autostart)?;
    write(sys, &paths.shortcut, &shortcut(os, &url))?;

    match os {
        Os::Windows => {
            let value = format!("wscript.exe //E:jscript //B \"{}\"", paths.autostart);
            let code = sys.run("reg", &["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &value, "/f"]);
            if code != 0 {
                return Err(EidError::internal(format!("Autostart registreren mislukt (reg.exe, code {code})")));
            }
            if via_setup {
                // De setup heeft een eigen vermelding; een oude van het losse programma opruimen.
                sys.run("reg", &["delete", UNINSTALL_KEY, "/f"]);
            } else {
                register_app(sys, &paths);
            }
            start_hidden(sys, &paths);
        }
        Os::Mac => {
            sys.run("xattr", &["-d", "com.apple.quarantine", &paths.exe]);
            let code = sys.run("launchctl", &["bootstrap", &format!("gui/{}", sys.uid()), &paths.autostart]);
            if code != 0 {
                return Err(EidError::internal(format!("LaunchAgent laden mislukt (launchctl, code {code})")));
            }
        }
        Os::Linux => {
            sys.run("systemctl", &["--user", "daemon-reload"]);
            let code = sys.run("systemctl", &["--user", "enable", "--now", SYSTEMD_UNIT]);
            if code != 0 {
                return Err(EidError::internal(format!("systemd-dienst starten mislukt (systemctl, code {code})")));
            }
        }
    }
    Ok(Installed { running: wait_until_running(sys, port), paths, url, upgraded })
}

/// Vermelding in Instellingen → Apps, met een knop Verwijderen.
fn register_app(sys: &dyn System, paths: &Paths) {
    let uninstall = format!("\"{}\" uninstall", paths.exe);
    let quiet = format!("{uninstall} --silent");
    for (name, kind, data) in [
        ("DisplayName", "REG_SZ", "DafkeDD eID"),
        ("DisplayVersion", "REG_SZ", VERSION),
        ("Publisher", "REG_SZ", "DafkeDD"),
        ("InstallLocation", "REG_SZ", &paths.dir),
        ("DisplayIcon", "REG_SZ", &paths.exe),
        ("UninstallString", "REG_SZ", &uninstall),
        ("QuietUninstallString", "REG_SZ", &quiet),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ] {
        sys.run("reg", &["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", data, "/f"]);
    }
}

// --- verwijderen ---

pub enum Uninstalled {
    /// Doorgegeven aan het verwijderprogramma van de Windows-setup.
    ViaSetup,
    Done {
        dir: String,
        deferred: bool,
    },
}

/// `keep_files`: alleen autostart, snelkoppeling en registersleutels weghalen. Zo roept de setup het
/// aan; die verwijdert de map daarna zelf.
pub fn uninstall(sys: &dyn System, keep_files: bool) -> Uninstalled {
    let paths = Paths::of(sys);
    if !keep_files && from_setup(sys, &paths) {
        sys.spawn(&paths.setup_uninstaller(), &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
        return Uninstalled::ViaSetup;
    }
    stop_running(sys);
    match sys.os() {
        Os::Windows => {
            sys.run("reg", &["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
            sys.run("reg", &["delete", UNINSTALL_KEY, "/f"]);
        }
        Os::Mac => {}
        Os::Linux => {
            sys.run("systemctl", &["--user", "disable", "--now", SYSTEMD_UNIT]);
        }
    }
    sys.remove(&paths.autostart);
    sys.remove(&paths.shortcut);
    if sys.os() == Os::Linux {
        sys.run("systemctl", &["--user", "daemon-reload"]);
    }
    // Een draaiend programma kan zichzelf op Windows niet verwijderen: even wachten en dan de map wissen.
    let deferred = !keep_files && sys.os() == Os::Windows && sys.exe().eq_ignore_ascii_case(&paths.exe);
    if deferred {
        let command = format!("\"ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"\"", paths.dir);
        sys.spawn("cmd.exe", &["/d", "/s", "/c", &command]);
    } else if !keep_files {
        sys.remove(&paths.dir);
    }
    Uninstalled::Done { dir: paths.dir, deferred }
}

// --- instellingen aanpassen zonder opnieuw te installeren (`dafke-eid config`) ---

#[derive(Debug, Default)]
pub struct ConfigChange {
    pub add_origins: Vec<String>,
    pub remove_origins: Vec<String>,
    pub add_auth_origins: Vec<String>,
    pub remove_auth_origins: Vec<String>,
}

impl ConfigChange {
    pub fn is_empty(&self) -> bool {
        [&self.add_origins, &self.remove_origins, &self.add_auth_origins, &self.remove_auth_origins].iter().all(|l| l.is_empty())
    }
}

pub struct Configured {
    pub paths: Paths,
    pub installed: bool,
    /// Wat het programma gebruikt: config.json, aangevuld met ingebakken en standaardwaarden.
    pub effective: Resolved,
    pub changed: bool,
    pub running: bool,
}

fn change_list(current: &[String], add: &[String], remove: &[String]) -> Result<Vec<String>> {
    add.iter().try_for_each(|p| assert_pattern(p))?;
    let removed: Vec<String> = remove.iter().map(|o| origin_key(o)).collect();
    Ok(union(current, add).into_iter().filter(|o| !removed.contains(&origin_key(o))).collect())
}

pub fn configure(sys: &dyn System, change: &ConfigChange, embedded: Config) -> Result<Configured> {
    let paths = Paths::of(sys);
    let installed = sys.exists(&paths.exe);
    let mut file = sys.read(&paths.config).map(|text| Config::parse(&text, &paths.config)).transpose()?.unwrap_or_default();
    let mut effective = file.clone().or(embedded.clone()).resolve();
    let changed = !change.is_empty();
    if changed {
        let origins = change_list(&effective.origins, &change.add_origins, &change.remove_origins)?;
        if origins.is_empty() {
            return Err(EidError::internal("Er moet minstens één toegelaten website overblijven"));
        }
        file.origins = Some(origins);
        file.auth_origins = Some(change_list(&effective.auth_origins, &change.add_auth_origins, &change.remove_auth_origins)?);
        write(sys, &paths.config, &file.to_file())?;
        sys.chmod(&paths.config, 0o600);
        effective = file.or(embedded).resolve();
    }
    let running = if changed && installed {
        restart(sys, &paths);
        wait_until_running(sys, effective.port)
    } else {
        sys.is_running(effective.port)
    };
    Ok(Configured { paths, installed, effective, changed, running })
}

fn restart(sys: &dyn System, paths: &Paths) {
    match sys.os() {
        Os::Windows => {
            stop_running(sys);
            start_hidden(sys, paths);
        }
        Os::Mac => {
            sys.run("launchctl", &["kickstart", "-k", &format!("gui/{}/{LAUNCH_AGENT}", sys.uid())]);
        }
        Os::Linux => {
            sys.run("systemctl", &["--user", "restart", SYSTEMD_UNIT]);
        }
    }
}

/// Opent een adres in de standaardbrowser.
pub fn open_url(sys: &dyn System, url: &str) {
    match sys.os() {
        Os::Windows => sys.spawn("rundll32.exe", &["url.dll,FileProtocolHandler", url]),
        Os::Mac => sys.spawn("open", &[url]),
        Os::Linux => sys.spawn("xdg-open", &[url]),
    }
}

// --- het echte systeem ---

pub struct RealSystem;

fn command(name: &str, args: &[&str]) -> Command {
    let mut command = Command::new(name);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if name == "cmd.exe" {
            // cmd leest zijn opdracht letterlijk; de gewone aanhalingstekens-regels gelden daar niet.
            for arg in args {
                command.raw_arg(arg);
            }
            return command;
        }
    }
    command.args(args);
    command
}

/// Vraagt de status op. Met een ingesteld token antwoordt het programma `unauthorized`: dan draait het ook.
fn probe(port: u16) -> std::io::Result<bool> {
    let limit = Duration::from_secs(1);
    let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), limit)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    write!(stream, "GET /v1/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
    let mut answer = String::new();
    stream.take(64 * 1024).read_to_string(&mut answer)?;
    Ok(answer.contains("\"name\":\"dafke-eid\"") || answer.contains("\"code\":\"unauthorized\""))
}

impl System for RealSystem {
    fn os(&self) -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
    fn uid(&self) -> u32 {
        #[cfg(unix)]
        // SAFETY: getuid heeft geen voorwaarden en kan niet mislukken.
        return unsafe { libc::getuid() };
        #[cfg(not(unix))]
        0
    }
    fn pid(&self) -> u32 {
        std::process::id()
    }
    fn exe(&self) -> String {
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
    }
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }
    fn mkdir(&self, path: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(path)
    }
    fn copy(&self, from: &str, to: &str) -> std::io::Result<()> {
        std::fs::copy(from, to).map(drop)
    }
    fn write(&self, path: &str, content: &str) -> std::io::Result<()> {
        std::fs::write(path, content)
    }
    #[allow(unused_variables)]
    fn chmod(&self, path: &str, mode: u32) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        }
    }
    fn remove(&self, path: &str) {
        let _ = if Path::new(path).is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    }
    fn run(&self, name: &str, args: &[&str]) -> i32 {
        command(name, args).status().ok().and_then(|s| s.code()).unwrap_or(1)
    }
    fn spawn(&self, name: &str, args: &[&str]) {
        // Niet vanuit de installatiemap: anders kan die map niet verwijderd worden.
        let _ = command(name, args).current_dir(std::env::temp_dir()).spawn();
    }
    fn is_running(&self, port: u16) -> bool {
        probe(port).unwrap_or(false)
    }
    fn sleep(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// Neppe omgeving: bestanden in het geheugen, commando's worden alleen opgeschreven.
    struct Fake {
        os: Os,
        exe: String,
        files: RefCell<BTreeMap<String, String>>,
        runs: RefCell<Vec<String>>,
        running: bool,
        fail: &'static str,
    }

    fn fake(os: Os) -> Fake {
        let exe = if os == Os::Windows { r"C:\Downloads\dafke-eid-windows-x64.exe" } else { "/dl/dafke-eid" };
        Fake { os, exe: exe.into(), files: RefCell::default(), runs: RefCell::default(), running: true, fail: "nooit" }
    }

    impl Fake {
        fn file(&self, path: &str) -> String {
            self.files.borrow().get(path).cloned().unwrap_or_else(|| panic!("{path} ontbreekt"))
        }
        fn log(&self) -> String {
            self.runs.borrow().join("\n")
        }
    }

    impl System for Fake {
        fn os(&self) -> Os {
            self.os
        }
        fn env(&self, name: &str) -> Option<String> {
            let value = match name {
                "LOCALAPPDATA" => r"C:\Users\Zoë\AppData\Local",
                "APPDATA" => r"C:\Users\Zoë\AppData\Roaming",
                "HOME" => "/home/x",
                _ => return None,
            };
            Some(value.into())
        }
        fn uid(&self) -> u32 {
            501
        }
        fn pid(&self) -> u32 {
            4242
        }
        fn exe(&self) -> String {
            self.exe.clone()
        }
        fn exists(&self, path: &str) -> bool {
            self.files.borrow().contains_key(path)
        }
        fn read(&self, path: &str) -> Option<String> {
            self.files.borrow().get(path).cloned()
        }
        fn mkdir(&self, _: &str) -> std::io::Result<()> {
            Ok(())
        }
        fn copy(&self, from: &str, to: &str) -> std::io::Result<()> {
            self.write(to, &format!("kopie van {from}"))
        }
        fn write(&self, path: &str, content: &str) -> std::io::Result<()> {
            self.files.borrow_mut().insert(path.into(), content.into());
            Ok(())
        }
        fn chmod(&self, _: &str, _: u32) {}
        fn remove(&self, path: &str) {
            self.files.borrow_mut().retain(|k, _| !k.starts_with(path));
        }
        fn run(&self, command: &str, args: &[&str]) -> i32 {
            let line = format!("{command} {}", args.join(" "));
            let code = i32::from(line.contains(self.fail));
            self.runs.borrow_mut().push(line);
            code
        }
        fn spawn(&self, command: &str, args: &[&str]) {
            self.runs.borrow_mut().push(format!("los: {command} {}", args.join(" ")));
        }
        fn is_running(&self, _: u16) -> bool {
            self.running
        }
        fn sleep(&self, _: u64) {}
    }

    const DIR: &str = r"C:\Users\Zoë\AppData\Local\DafkeDD\eid";

    fn config(text: &str) -> Config {
        Config::parse(text, "test").unwrap()
    }

    #[test]
    fn installeert_op_windows_en_werkt_een_node_installatie_bij() {
        let sys = fake(Os::Windows);
        let exe = format!(r"{DIR}\dafke-eid.exe");
        // Wat het Node-programma achterliet.
        sys.write(&exe, "node").unwrap();
        sys.write(&format!(r"{DIR}\config.json"), "{\"port\": 48000, \"origins\": [\"https://a.be\"], \"token\": \"t\"}").unwrap();
        let result = install(&sys, Config::default(), config("{\"origins\": [\"https://nieuw.be\"]}"), false).unwrap();
        assert!(result.upgraded && result.running);
        assert_eq!(result.url, "http://127.0.0.1:48000/");
        assert_eq!(sys.file(&exe), r"kopie van C:\Downloads\dafke-eid-windows-x64.exe");
        let saved = config(&sys.file(&result.paths.config));
        assert_eq!(saved, config("{\"port\": 48000, \"origins\": [\"https://a.be\", \"https://nieuw.be\"], \"token\": \"t\"}"));
        let launcher = sys.file(&format!(r"{DIR}\start-hidden.js"));
        assert!(launcher.is_ascii());
        assert!(launcher.contains(r#"shell.Run("\"C:\\Users\\Zo\u00eb\\AppData\\Local\\DafkeDD\\eid\\dafke-eid.exe\" serve", 0, false);"#));
        assert!(sys
            .file(r"C:\Users\Zoë\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\DafkeDD eID testen.url")
            .contains("URL=http://127.0.0.1:48000/"));
        let log = sys.log();
        assert!(log.starts_with("taskkill /F /FI IMAGENAME eq dafke-eid.exe /FI PID ne 4242"));
        assert!(log
            .contains(&format!("reg add {RUN_KEY} /v DafkeDD eID /t REG_SZ /d wscript.exe //E:jscript //B \"{DIR}\\start-hidden.js\" /f")));
        assert!(log.contains(&format!("/v UninstallString /t REG_SZ /d \"{exe}\" uninstall /f")));
        assert!(log.ends_with(&format!("los: wscript.exe //E:jscript //B {DIR}\\start-hidden.js")));
    }

    #[test]
    fn via_de_setup_geen_eigen_vermelding_en_verwijderen_via_de_setup() {
        let mut sys = fake(Os::Windows);
        sys.exe = format!(r"{DIR}\dafke-eid.exe");
        sys.write(&sys.exe, "van de setup").unwrap();
        install(&sys, Config::default(), Config::default(), true).unwrap();
        assert_eq!(sys.file(&sys.exe), "van de setup"); // zichzelf niet kopiëren
        assert!(!sys.log().contains("UninstallString"));
        assert!(running_installed(&sys));

        sys.write(&format!(r"{DIR}\unins000.exe"), "").unwrap();
        assert!(matches!(uninstall(&sys, false), Uninstalled::ViaSetup));
        assert!(sys.log().ends_with(r"unins000.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"));
        assert!(matches!(uninstall(&sys, true), Uninstalled::Done { deferred: false, .. }));
        assert!(sys.exists(&sys.exe));
        assert!(!sys.exists(&format!(r"{DIR}\start-hidden.js")));
    }

    #[test]
    fn los_programma_verwijdert_zijn_map_na_het_afsluiten() {
        let mut sys = fake(Os::Windows);
        sys.exe = format!(r"{DIR}\DAFKE-EID.exe");
        assert!(matches!(uninstall(&sys, false), Uninstalled::Done { deferred: true, .. }));
        assert!(sys.log().ends_with(&format!("los: cmd.exe /d /s /c \"ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{DIR}\"\"")));
    }

    #[test]
    fn fouten_en_een_programma_dat_niet_antwoordt() {
        let mut sys = fake(Os::Windows);
        sys.running = false;
        assert!(!install(&sys, Config::default(), Config::default(), false).unwrap().running);
        sys.fail = r"CurrentVersion\Run ";
        let error = install(&sys, Config::default(), Config::default(), false).err().unwrap();
        assert!(error.message.contains("Autostart registreren mislukt"));
    }

    #[test]
    fn mac_en_linux() {
        let sys = fake(Os::Mac);
        let result = install(&sys, Config::default(), Config::default(), false).unwrap();
        assert_eq!(result.paths.exe, "/home/x/Library/Application Support/DafkeDD/eid/dafke-eid");
        assert!(sys.file("/home/x/Library/LaunchAgents/be.dafkedd.eid.plist").contains("<string>serve</string>"));
        assert!(sys.log().contains("launchctl bootstrap gui/501"));
        uninstall(&sys, false);
        assert!(sys.files.borrow().is_empty());

        let sys = fake(Os::Linux);
        install(&sys, Config::default(), Config::default(), false).unwrap();
        assert!(sys
            .file("/home/x/.config/systemd/user/dafkedd-eid.service")
            .contains("ExecStart=\"/home/x/.local/share/dafkedd/eid/dafke-eid\" serve"));
        uninstall(&sys, false);
        assert!(sys.files.borrow().is_empty());
    }

    #[test]
    fn config_past_websites_aan_en_herstart() {
        let sys = fake(Os::Windows);
        install(&sys, config("{\"origins\": [\"https://a.be\"]}"), Config::default(), false).unwrap();
        sys.runs.borrow_mut().clear();
        let change = |add: &str, remove: &str| ConfigChange {
            add_auth_origins: crate::config::split_list(add),
            remove_origins: crate::config::split_list(remove),
            ..Default::default()
        };
        let result = configure(&sys, &change("http://localhost:4000", ""), Config::default()).unwrap();
        assert_eq!(result.effective.auth_origins, ["http://localhost:4000"]);
        assert_eq!(result.effective.origins, ["https://a.be"]);
        assert!(result.changed && result.running && sys.log().contains("los: wscript.exe"));

        sys.runs.borrow_mut().clear();
        assert!(!configure(&sys, &ConfigChange::default(), Config::default()).unwrap().changed);
        assert!(sys.log().is_empty());
        assert!(configure(&sys, &change("", "https://A.be/"), Config::default()).is_err()); // laatste website
        assert!(configure(&sys, &change("*", ""), Config::default()).is_err());
    }
}
