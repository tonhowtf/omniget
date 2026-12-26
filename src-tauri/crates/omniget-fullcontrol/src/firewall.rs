use std::path::Path;

use windows::core::{Interface, Result, BSTR};
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, INetFwRules, NetFwPolicy2, NetFwRule, NET_FW_ACTION_ALLOW,
    NET_FW_ACTION_BLOCK, NET_FW_IP_PROTOCOL_ANY, NET_FW_PROFILE2_ALL, NET_FW_RULE_DIR_IN,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;

const SERVICE_RULE: &str = "OmniGet Full Control";
const APP_RULE: &str = "OmniGet (local network)";

struct Com;

impl Com {
    fn enter() -> Result<Self> {
        // SAFETY: left on drop, in the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: matches the call that made this value.
        unsafe { CoUninitialize() };
    }
}

fn rules() -> Result<INetFwRules> {
    // SAFETY: COM is ready in this thread while the caller holds it.
    unsafe {
        CoCreateInstance::<_, INetFwPolicy2>(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?.Rules()
    }
}

fn allow(rules: &INetFwRules, name: &str, program: &Path) -> Result<()> {
    // SAFETY: plain calls on a rule that lives through them.
    unsafe {
        let _ = rules.Remove(&BSTR::from(name));
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        rule.SetName(&BSTR::from(name))?;
        rule.SetDescription(&BSTR::from("Remote control inside the local network."))?;
        rule.SetApplicationName(&BSTR::from(program.display().to_string()))?;
        rule.SetProtocol(NET_FW_IP_PROTOCOL_ANY.0)?;
        rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
        rule.SetDirection(NET_FW_RULE_DIR_IN)?;
        rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
        rule.SetAction(NET_FW_ACTION_ALLOW)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        rules.Add(&rule)
    }
}

// WHY: Windows blocks a program for good once someone closes its first firewall question.
fn unblock(rules: &INetFwRules, program: &Path) -> Result<()> {
    let program = program.display().to_string();
    // SAFETY: the list hands over one variant at a time and each is dropped here.
    unsafe {
        let all: IEnumVARIANT = rules._NewEnum()?.cast()?;
        loop {
            let mut next = [VARIANT::default()];
            let mut count = 0;
            if all.Next(&mut next, &mut count).is_err() || count == 0 {
                return Ok(());
            }
            let Ok(rule) = windows::Win32::System::Com::IDispatch::try_from(&next[0])
                .and_then(|found| found.cast::<INetFwRule>())
            else {
                continue;
            };
            let same = rule
                .ApplicationName()
                .is_ok_and(|path| path.to_string().eq_ignore_ascii_case(&program));
            if same
                && rule.Direction() == Ok(NET_FW_RULE_DIR_IN)
                && rule.Action() == Ok(NET_FW_ACTION_BLOCK)
            {
                rule.SetEnabled(VARIANT_FALSE)?;
            }
        }
    }
}

pub fn open(service: &Path, app: &Path) -> Result<()> {
    let _com = Com::enter()?;
    let rules = rules()?;
    allow(&rules, SERVICE_RULE, service)?;
    allow(&rules, APP_RULE, app)?;
    unblock(&rules, app)
}

pub fn close() -> Result<()> {
    let _com = Com::enter()?;
    let rules = rules()?;
    // SAFETY: plain calls on the list of rules.
    unsafe {
        let _ = rules.Remove(&BSTR::from(SERVICE_RULE));
        let _ = rules.Remove(&BSTR::from(APP_RULE));
    }
    Ok(())
}
