use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use windows::core::{w, BSTR, HSTRING, PCWSTR};
use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
    SAFEARRAY,
};
use windows::Win32::System::Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY,
};
use windows_sys::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows_sys::Win32::Security::Cryptography::{
    szOID_COMMON_NAME, CertGetNameStringW, CERT_NAME_ATTR_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA,
    WINTRUST_FILE_INFO, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

const PATIENCE: Duration = Duration::from_secs(60);
const VT_BSTR: u16 = 8;
const VT_ARRAY: u16 = 0x2000;

type Row = Map<String, Value>;
pub type Signer = (bool, Option<String>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePackage {
    pub name: String,
    pub full_name: String,
    pub family: String,
    pub location: Option<String>,
    pub signature: &'static str,
    pub framework: bool,
    pub resource: bool,
    pub version: String,
    pub publisher: String,
}

struct Com;

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: this value only exists after a successful CoInitializeEx on this same thread.
        unsafe { CoUninitialize() };
    }
}

// WHY: the caller's thread may already use COM in another mode, so each question gets a thread of its own.
fn with_com<T: Send>(work: impl FnOnce() -> Result<T, String> + Send) -> Result<T, String> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: a new thread, balanced by the drop of Com.
                unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                    .ok()
                    .map_err(said)?;
                let _com = Com;
                work()
            })
            .join()
            .unwrap_or_else(|_| Err("the question to Windows failed".into()))
    })
}

fn said(e: windows::core::Error) -> String {
    e.to_string()
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

unsafe fn array_of(list: *mut SAFEARRAY, kind: u16) -> Value {
    let (Ok(first), Ok(last)) = (SafeArrayGetLBound(list, 1), SafeArrayGetUBound(list, 1)) else {
        return Value::Null;
    };
    let mut out = Vec::new();
    for at in first..=last {
        if kind == VT_BSTR {
            let mut text = BSTR::new();
            if SafeArrayGetElement(list, &at, (&raw mut text).cast()).is_ok() {
                out.push(json!(text.to_string()));
            }
        } else {
            let mut number = 0i64;
            if SafeArrayGetElement(list, &at, (&raw mut number).cast()).is_ok() {
                out.push(json!(number));
            }
        }
    }
    Value::Array(out)
}

unsafe fn value_of(found: &VARIANT) -> Value {
    let inner = &found.Anonymous.Anonymous;
    let data = &inner.Anonymous;
    match inner.vt.0 {
        2 => json!(data.iVal),
        3 => json!(data.lVal),
        VT_BSTR => json!(data.bstrVal.to_string()),
        11 => json!(data.boolVal.as_bool()),
        17 => json!(data.bVal),
        18 => json!(data.uiVal),
        19 => json!(data.ulVal),
        kind if kind & VT_ARRAY != 0 && !data.parray.is_null() => {
            array_of(data.parray, kind & !VT_ARRAY)
        }
        _ => Value::Null,
    }
}

unsafe fn row_of(found: &IWbemClassObject, wanted: &[&str]) -> Row {
    wanted
        .iter()
        .map(|name| {
            let mut value = VARIANT::default();
            let got = found.Get(&HSTRING::from(*name), 0, &mut value, None, None);
            let value = got.map_or(Value::Null, |()| value_of(&value));
            ((*name).to_string(), value)
        })
        .collect()
}

fn ask(namespace: &str, question: &str, wanted: &[&str]) -> Result<Vec<Row>, String> {
    // SAFETY: COM is ready on this thread (see with_com) and every pointer outlives its call.
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).map_err(said)?;
        let empty = BSTR::new();
        let services = locator
            .ConnectServer(
                &BSTR::from(namespace),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )
            .map_err(said)?;
        CoSetProxyBlanket(
            &services,
            10,
            0,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .map_err(said)?;
        let answers = services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(question),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(said)?;
        let started = Instant::now();
        let mut rows = Vec::new();
        loop {
            let left = PATIENCE.saturating_sub(started.elapsed()).as_millis() as i32;
            let mut found = [None];
            let mut count = 0;
            let answer = answers.Next(left, &mut found, &mut count);
            answer.ok().map_err(said)?;
            match found[0].take() {
                Some(found) => rows.push(row_of(&found, wanted)),
                None if answer.0 == 1 => return Ok(rows),
                None => return Err("Windows took too long to answer".into()),
            }
        }
    }
}

fn text(row: &Row, name: &str) -> String {
    row.get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn scheduled_tasks() -> Result<Vec<(String, String, bool)>, String> {
    const DISABLED: i64 = 1;
    let rows = with_com(|| {
        ask(
            r"root\Microsoft\Windows\TaskScheduler",
            "SELECT TaskPath, TaskName, State FROM MSFT_ScheduledTask",
            &["TaskPath", "TaskName", "State"],
        )
    })?;
    Ok(rows
        .iter()
        .map(|row| {
            let on = row.get("State").and_then(Value::as_i64) != Some(DISABLED);
            (text(row, "TaskPath"), text(row, "TaskName"), on)
        })
        .collect())
}

pub fn optional_feature(name: &str) -> Result<Option<i64>, String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    if name.is_empty() || !name.chars().all(plain) {
        return Err("invalid feature name".into());
    }
    let question = format!("SELECT InstallState FROM Win32_OptionalFeature WHERE Name='{name}'");
    let rows = with_com(|| ask(r"root\cimv2", &question, &["InstallState"]))?;
    Ok(rows
        .first()
        .and_then(|row| row.get("InstallState"))
        .and_then(Value::as_i64))
}

pub fn graphics_and_model() -> Result<(Vec<(String, String)>, String), String> {
    with_com(|| {
        let cards = ask(
            r"root\cimv2",
            "SELECT Name, AdapterCompatibility FROM Win32_VideoController",
            &["Name", "AdapterCompatibility"],
        )?;
        let system = ask(
            r"root\cimv2",
            "SELECT Manufacturer, Model FROM Win32_ComputerSystem",
            &["Manufacturer", "Model"],
        )?;
        let model = system.first().map_or(String::new(), |row| {
            format!("{} {}", text(row, "Manufacturer"), text(row, "Model"))
        });
        let cards = cards
            .iter()
            .map(|row| (text(row, "Name"), text(row, "AdapterCompatibility")))
            .collect();
        Ok((cards, model.trim().to_string()))
    })
}

const WEAR: [&str; 7] = [
    "Temperature",
    "TemperatureMax",
    "Wear",
    "PowerOnHours",
    "ReadErrorsTotal",
    "WriteErrorsTotal",
    "StartStopCycleCount",
];

pub fn physical_disks() -> Result<Vec<Value>, String> {
    const STORAGE: &str = r"root\Microsoft\Windows\Storage";
    with_com(|| {
        let disks = ask(
            STORAGE,
            "SELECT * FROM MSFT_PhysicalDisk",
            &[
                "DeviceId",
                "FriendlyName",
                "MediaType",
                "BusType",
                "HealthStatus",
                "OperationalStatus",
                "Size",
                "__RELPATH",
            ],
        )?;
        Ok(disks
            .into_iter()
            .map(|mut disk| {
                let question = format!(
                    "ASSOCIATORS OF {{{}}} WHERE AssocClass=MSFT_PhysicalDiskToStorageReliabilityCounter",
                    text(&disk, "__RELPATH")
                );
                let wear = ask(STORAGE, &question, &WEAR)
                    .ok()
                    .and_then(|rows| rows.into_iter().next())
                    .unwrap_or_default();
                disk.remove("__RELPATH");
                disk.extend(wear);
                named(&mut disk);
                whole_numbers(&mut disk);
                Value::Object(disk)
            })
            .collect())
    })
}

fn media(kind: i64) -> &'static str {
    match kind {
        3 => "HDD",
        4 => "SSD",
        5 => "SCM",
        _ => "Unspecified",
    }
}

fn bus(kind: i64) -> &'static str {
    const NAMES: [&str; 20] = [
        "Unknown",
        "SCSI",
        "ATAPI",
        "ATA",
        "1394",
        "SSA",
        "Fibre Channel",
        "USB",
        "RAID",
        "iSCSI",
        "SAS",
        "SATA",
        "SD",
        "MMC",
        "Virtual",
        "File Backed Virtual",
        "Spaces",
        "NVMe",
        "SCM",
        "UFS",
    ];
    usize::try_from(kind)
        .ok()
        .and_then(|at| NAMES.get(at).copied())
        .unwrap_or("Unknown")
}

fn health(kind: i64) -> &'static str {
    match kind {
        0 => "Healthy",
        1 => "Warning",
        2 => "Unhealthy",
        _ => "Unknown",
    }
}

fn operation(kind: i64) -> &'static str {
    match kind {
        1 => "Other",
        2 => "OK",
        3 => "Degraded",
        4 => "Stressed",
        5 => "Predictive Failure",
        6 => "Error",
        7 => "Non-Recoverable Error",
        8 => "Starting",
        9 => "Stopping",
        10 => "Stopped",
        11 => "In Service",
        12 => "No Contact",
        13 => "Lost Communication",
        14 => "Aborted",
        15 => "Dormant",
        16 => "Supporting Entity in Error",
        17 => "Completed",
        18 => "Power Mode",
        19 => "Relocating",
        53252 => "Failed Media",
        53253 => "Split",
        53254 => "Stale Metadata",
        53255 => "IO Error",
        53256 => "Unrecognized Metadata",
        53269 => "Removing From Pool",
        53270 => "In Maintenance Mode",
        53271 => "Updating Firmware",
        53272 => "Device Hardware Error",
        53273 => "Not Usable",
        53274 => "Transient Error",
        53276 => "Starting Maintenance Mode",
        53277 => "Stopping Maintenance Mode",
        53285 => "Threshold Exceeded",
        53286 => "Abnormal Latency",
        _ => "Unknown",
    }
}

fn named(disk: &mut Row) {
    let number = |disk: &Row, name: &str| disk.get(name).and_then(Value::as_i64).unwrap_or(-1);
    let state = disk
        .get("OperationalStatus")
        .and_then(Value::as_array)
        .map(|list| {
            let names: Vec<&str> = list
                .iter()
                .filter_map(Value::as_i64)
                .map(operation)
                .collect();
            names.join(",")
        });
    let (media, bus, health) = (
        media(number(disk, "MediaType")),
        bus(number(disk, "BusType")),
        health(number(disk, "HealthStatus")),
    );
    disk.insert("MediaType".into(), json!(media));
    disk.insert("BusType".into(), json!(bus));
    disk.insert("HealthStatus".into(), json!(health));
    disk.insert("OperationalStatus".into(), json!(state.unwrap_or_default()));
}

// WHY: WMI hands 64-bit numbers over as text.
fn whole_numbers(row: &mut Row) {
    for (name, value) in row.iter_mut() {
        if matches!(name.as_str(), "DeviceId" | "FriendlyName") {
            continue;
        }
        if let Some(number) = value.as_str().and_then(|t| t.parse::<u64>().ok()) {
            *value = json!(number);
        }
    }
}

fn package_of(package: &Package) -> windows::core::Result<StorePackage> {
    let id = package.Id()?;
    let version = id.Version()?;
    Ok(StorePackage {
        name: id.Name()?.to_string(),
        full_name: id.FullName()?.to_string(),
        family: id.FamilyName()?.to_string(),
        location: package
            .InstalledPath()
            .ok()
            .map(|path| path.to_string())
            .filter(|path| !path.is_empty()),
        signature: match package.SignatureKind()? {
            PackageSignatureKind::Developer => "Developer",
            PackageSignatureKind::Enterprise => "Enterprise",
            PackageSignatureKind::Store => "Store",
            PackageSignatureKind::System => "System",
            _ => "None",
        },
        framework: package.IsFramework()?,
        resource: package.IsResourcePackage()?,
        version: format!(
            "{}.{}.{}.{}",
            version.Major, version.Minor, version.Build, version.Revision
        ),
        publisher: id.Publisher()?.to_string(),
    })
}

pub fn store_packages() -> Result<Vec<StorePackage>, String> {
    with_com(|| {
        let mine = PackageManager::new()
            .and_then(|manager| manager.FindPackagesByUserSecurityId(&HSTRING::new()))
            .map_err(said)?;
        Ok(mine
            .into_iter()
            .filter_map(|package| package_of(&package).ok())
            .collect())
    })
}

pub fn store_app_names() -> Result<Vec<String>, String> {
    Ok(store_packages()?.into_iter().map(|p| p.name).collect())
}

unsafe fn signer_of(trust: &WINTRUST_DATA) -> Option<String> {
    let provider = WTHelperProvDataFromStateData(trust.hWVTStateData);
    if provider.is_null() {
        return None;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if signer.is_null() {
        return None;
    }
    let link = WTHelperGetProvCertFromChain(signer, 0);
    if link.is_null() || (*link).pCert.is_null() {
        return None;
    }
    let mut name = [0u16; 512];
    let length = CertGetNameStringW(
        (*link).pCert,
        CERT_NAME_ATTR_TYPE,
        0,
        szOID_COMMON_NAME.cast(),
        name.as_mut_ptr(),
        name.len() as u32,
    );
    let name = String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]);
    (!name.is_empty()).then_some(name)
}

unsafe fn judge(mut trust: WINTRUST_DATA) -> Signer {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    trust.cbStruct = size_of::<WINTRUST_DATA>() as u32;
    trust.dwUIChoice = WTD_UI_NONE;
    trust.fdwRevocationChecks = WTD_REVOKE_NONE;
    trust.dwStateAction = WTD_STATEACTION_VERIFY;
    let verdict = WinVerifyTrust(null_mut(), &mut action, (&raw mut trust).cast::<c_void>());
    let signer = signer_of(&trust);
    trust.dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(null_mut(), &mut action, (&raw mut trust).cast::<c_void>());
    (verdict == 0, signer)
}

unsafe fn signed_inside(path: &[u16]) -> Signer {
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        ..Default::default()
    };
    let mut trust = WINTRUST_DATA {
        dwUnionChoice: WTD_CHOICE_FILE,
        ..Default::default()
    };
    trust.Anonymous.pFile = &mut file;
    judge(trust)
}

unsafe fn signed_by_catalog(
    path: &[u16],
    file: &std::fs::File,
    algorithm: PCWSTR,
) -> Option<Signer> {
    let mut admin = 0isize;
    if CryptCATAdminAcquireContext2(&mut admin, null(), algorithm.0, null(), 0) == 0 {
        return None;
    }
    let mut hash = [0u8; 64];
    let mut length = hash.len() as u32;
    let mut verdict = None;
    let hashed = CryptCATAdminCalcHashFromFileHandle2(
        admin,
        file.as_raw_handle(),
        &mut length,
        hash.as_mut_ptr(),
        0,
    );
    if hashed != 0 {
        let catalog = CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), length, 0, null_mut());
        if catalog != 0 {
            let mut place = CATALOG_INFO {
                cbStruct: size_of::<CATALOG_INFO>() as u32,
                ..Default::default()
            };
            if CryptCATCatalogInfoFromContext(catalog, &mut place, 0) != 0 {
                let tag: Vec<u16> = hash[..length as usize]
                    .iter()
                    .flat_map(|byte| format!("{byte:02X}").encode_utf16().collect::<Vec<_>>())
                    .chain([0])
                    .collect();
                let mut member = WINTRUST_CATALOG_INFO {
                    cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                    pcwszCatalogFilePath: place.wszCatalogFile.as_ptr(),
                    pcwszMemberTag: tag.as_ptr(),
                    pcwszMemberFilePath: path.as_ptr(),
                    hMemberFile: file.as_raw_handle(),
                    pbCalculatedFileHash: hash.as_mut_ptr(),
                    cbCalculatedFileHash: length,
                    hCatAdmin: admin,
                    ..Default::default()
                };
                let mut trust = WINTRUST_DATA {
                    dwUnionChoice: WTD_CHOICE_CATALOG,
                    ..Default::default()
                };
                trust.Anonymous.pCatalog = &mut member;
                verdict = Some(judge(trust));
            }
            CryptCATAdminReleaseCatalogContext(admin, catalog, 0);
        }
    }
    CryptCATAdminReleaseContext(admin, 0);
    verdict
}

fn signature(path: &Path) -> Signer {
    let name = wide(path.as_os_str());
    // SAFETY: every structure and buffer lives until the calls that read it return.
    unsafe {
        let inside = signed_inside(&name);
        if inside.1.is_some() {
            return inside;
        }
        let Ok(file) = std::fs::File::open(path) else {
            return inside;
        };
        [w!("SHA256"), w!("SHA1")]
            .into_iter()
            .find_map(|algorithm| signed_by_catalog(&name, &file, algorithm))
            .unwrap_or(inside)
    }
}

pub fn signatures(paths: &[String]) -> HashMap<String, Signer> {
    paths
        .iter()
        .map(|path| (path.to_ascii_lowercase(), signature(Path::new(path))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers_without_a_script() {
        let tasks = scheduled_tasks().unwrap();
        assert!(tasks
            .iter()
            .any(|(path, ..)| path.starts_with(r"\Microsoft\Windows\")));
        assert!(tasks.iter().any(|(.., on)| *on));
        assert_eq!(optional_feature("Not-A-Real-Feature").unwrap(), None);
        assert!(optional_feature("x' OR '1'='1").is_err());
        assert!(!graphics_and_model().unwrap().1.is_empty());
        for disk in physical_disks().unwrap() {
            assert!(
                disk["DeviceId"].is_string() && disk["Size"].is_u64(),
                "{disk}"
            );
        }
    }

    #[test]
    fn a_signature_is_told_from_no_signature() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.exe");
        std::fs::write(&plain, b"MZ nothing here").unwrap();
        let root = std::env::var("SystemRoot").unwrap();
        let inside = format!(r"{root}\explorer.exe");
        let listed = format!(r"{root}\System32\cmd.exe");
        let plain = plain.display().to_string();
        let found = signatures(&[inside.clone(), listed.clone(), plain.clone()]);
        for path in [inside, listed] {
            let (valid, signer) = &found[&path.to_ascii_lowercase()];
            assert!(*valid, "{path}");
            assert!(
                signer.as_deref().unwrap().starts_with("Microsoft"),
                "{path}"
            );
        }
        assert_eq!(found[&plain.to_ascii_lowercase()], (false, None));
    }

    fn powershell(script: &str, paths: &str) -> String {
        let script = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {script}");
        let out = omniget_core::core::process::std_command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .env("PATHS", paths)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn lines(text: &str) -> Vec<String> {
        let mut lines: Vec<String> = text
            .lines()
            .map(|l| l.trim_end().to_lowercase())
            .filter(|l| !l.is_empty())
            .collect();
        lines.sort();
        lines
    }

    fn same(what: &str, script: Vec<String>, native: Vec<String>, took: Duration) -> bool {
        let native = lines(&native.join("\n"));
        let missing: Vec<_> = script.iter().filter(|l| !native.contains(l)).collect();
        let extra: Vec<_> = native.iter().filter(|l| !script.contains(l)).collect();
        println!(
            "{what}: PowerShell {} linhas, nativo {} linhas em {} ms, diferentes {}",
            script.len(),
            native.len(),
            took.as_millis(),
            missing.len() + extra.len()
        );
        if !missing.is_empty() || !extra.is_empty() {
            println!("{missing:#?} {extra:#?}");
        }
        missing.is_empty() && extra.is_empty()
    }

    #[test]
    #[ignore = "compares every answer with PowerShell, which takes a minute"]
    fn every_answer_matches_powershell() {
        let mut all = true;
        let clock = Instant::now();
        let native = scheduled_tasks().unwrap();
        all &= same(
            "tarefas",
            lines(&powershell("Get-ScheduledTask | % { $_.TaskPath + '|' + $_.TaskName + '|' + ($_.State -ne 'Disabled') }", "")),
            native.iter().map(|(p, n, on)| format!("{p}|{n}|{}", if *on { "True" } else { "False" })).collect(),
            clock.elapsed(),
        );
        let clock = Instant::now();
        let native = store_packages().unwrap();
        all &= same(
            "apps da loja",
            lines(&powershell("Get-AppxPackage | % { $_.Name + '|' + $_.PackageFullName + '|' + $_.PackageFamilyName + '|' + $_.InstallLocation + '|' + $_.SignatureKind + '|' + $_.IsFramework + '|' + $_.IsResourcePackage + '|' + $_.Version + '|' + $_.Publisher }", "")),
            native.iter().map(|p| {
                let yes = |b: bool| if b { "True" } else { "False" };
                format!("{}|{}|{}|{}|{}|{}|{}|{}|{}", p.name, p.full_name, p.family, p.location.as_deref().unwrap_or(""), p.signature, yes(p.framework), yes(p.resource), p.version, p.publisher)
            }).collect(),
            clock.elapsed(),
        );
        let clock = Instant::now();
        let native = physical_disks().unwrap();
        all &= same(
            "discos",
            lines(&powershell("Get-PhysicalDisk | % { $r = $_ | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue; $_.DeviceId + '|' + $_.FriendlyName + '|' + $_.MediaType + '|' + $_.BusType + '|' + $_.HealthStatus + '|' + ($_.OperationalStatus -join ',') + '|' + $_.Size + '|' + $r.Temperature + '|' + $r.Wear + '|' + $r.PowerOnHours + '|' + $r.ReadErrorsTotal }", "")),
            native.iter().map(|d| {
                let shown = |k: &str| match &d[k] { Value::String(t) => t.clone(), Value::Null => String::new(), other => other.to_string() };
                ["DeviceId", "FriendlyName", "MediaType", "BusType", "HealthStatus", "OperationalStatus", "Size", "Temperature", "Wear", "PowerOnHours", "ReadErrorsTotal"].map(shown).join("|")
            }).collect(),
            clock.elapsed(),
        );
        let clock = Instant::now();
        let native = graphics_and_model().unwrap();
        let mut found: Vec<String> = native.0.iter().map(|(n, v)| format!("{n}|{v}")).collect();
        found.push(native.1);
        all &= same(
            "placa de video e modelo",
            lines(&powershell("Get-CimInstance Win32_VideoController | % { $_.Name + '|' + $_.AdapterCompatibility }; $c = Get-CimInstance Win32_ComputerSystem; ($c.Manufacturer + ' ' + $c.Model).Trim()", "")),
            found,
            clock.elapsed(),
        );
        let clock = Instant::now();
        let features = crate::tweaks::catalog::FEATURES;
        let native = features
            .iter()
            .map(|f| {
                format!(
                    "{f}|{}",
                    optional_feature(f)
                        .unwrap()
                        .map_or(String::new(), |n| n.to_string())
                )
            })
            .collect();
        all &= same(
            "recursos do Windows",
            lines(&powershell("foreach ($n in $env:PATHS -split \"`n\") { $f = Get-CimInstance Win32_OptionalFeature -Filter (\"Name='\" + $n + \"'\"); $n + '|' + $f.InstallState }", &features.join("\n"))),
            native,
            clock.elapsed(),
        );
        let root = std::env::var("SystemRoot").unwrap();
        let programs = std::env::var("ProgramFiles").unwrap();
        let exe = |folder: &str, depth: usize, most: usize| -> Vec<String> {
            walkdir::WalkDir::new(folder)
                .max_depth(depth)
                .into_iter()
                .flatten()
                .filter(|e| {
                    e.path().extension().is_some_and(|x| x == "exe") && e.file_type().is_file()
                })
                .take(most)
                .map(|e| e.path().display().to_string())
                .collect()
        };
        let mut paths = exe(&format!(r"{root}\System32"), 1, 80);
        paths.extend(exe(&programs, 3, 80));
        paths.extend(exe(
            &format!(r"{}\Programs", std::env::var("LOCALAPPDATA").unwrap()),
            3,
            40,
        ));
        let clock = Instant::now();
        let native = signatures(&paths);
        let took = clock.elapsed();
        let clock = Instant::now();
        let script = powershell("foreach ($p in $env:PATHS -split \"`n\") { $s = Get-AuthenticodeSignature -LiteralPath $p; $cn = if ($s.SignerCertificate) { $s.SignerCertificate.GetNameInfo('SimpleName', $false) }; $p + '|' + ($s.Status -eq 'Valid') + '|' + $cn }", &paths.join("\n"));
        println!(
            "assinaturas: o PowerShell levou {} ms",
            clock.elapsed().as_millis()
        );
        let mut twice = 0;
        let script = lines(&script)
            .into_iter()
            .map(|line| {
                let (rest, who) = line.rsplit_once('|').unwrap();
                let ours = native[rest.split('|').next().unwrap()]
                    .1
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase();
                // WHY: a program signed by its maker and by Windows shows its maker here and Windows in PowerShell.
                let by_windows =
                    who.starts_with("microsoft windows") && !ours.is_empty() && ours != who;
                twice += usize::from(by_windows);
                format!("{rest}|{}", if by_windows { ours.as_str() } else { who })
            })
            .collect();
        println!("assinaturas: {twice} programas assinados duas vezes");
        all &= same(
            "assinaturas",
            script,
            native
                .iter()
                .map(|(p, (ok, who))| format!("{p}|{ok}|{}", who.as_deref().unwrap_or("")))
                .collect(),
            took,
        );
        assert!(all);
    }
}
