//! "Iniciar com o Windows": valor `Quick Open` em `HKCU\...\CurrentVersion\Run`.
//!
//! Instalações antigas usavam o atalho `Quick Open.lnk` na pasta Inicializar. Ele
//! ainda conta como ligado, e desligar remove os dois. O Gerenciador de Tarefas
//! desativa sem apagar, marcando o item em `StartupApproved`; isso também é lido.

use std::path::PathBuf;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_ANY, RegCloseKey, RegDeleteKeyValueW,
    RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const NAME: &str = "Quick Open";
const LNK: &str = "Quick Open.lnk";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Atalho da instalação antiga, na pasta Inicializar do usuário.
fn startup_lnk() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup").join(LNK))
}

/// Bytes de um valor em HKCU, ou `None` se ele não existe.
fn read_value(subkey: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (wide(subkey), wide(name));
    unsafe {
        let mut size = 0u32;
        let r = RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_ANY, null_mut(), null_mut(), &mut size);
        if r != ERROR_SUCCESS {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        );
        (r == ERROR_SUCCESS).then(|| {
            data.truncate(size as usize);
            data
        })
    }
}

/// Desativado no Gerenciador de Tarefas? O primeiro byte ímpar (0x03, 0x07) marca.
fn disabled_by_user(approved_key: &str, name: &str) -> bool {
    read_value(approved_key, name).is_some_and(|v| v.first().is_some_and(|b| b & 1 == 1))
}

fn delete_value(subkey: &str, name: &str) {
    let (key, name) = (wide(subkey), wide(name));
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
}

pub fn is_enabled() -> bool {
    let by_run = read_value(RUN, NAME).is_some() && !disabled_by_user(APPROVED_RUN, NAME);
    let by_lnk = startup_lnk().is_some_and(|p| p.exists()) && !disabled_by_user(APPROVED_FOLDER, LNK);
    by_run || by_lnk
}

/// Liga (apontando para este executável) ou desliga o início com o Windows.
pub fn set(enable: bool) -> Result<(), String> {
    if !enable {
        delete_value(RUN, NAME);
        delete_value(APPROVED_RUN, NAME);
        if let Some(lnk) = startup_lnk().filter(|p| p.exists()) {
            std::fs::remove_file(&lnk).map_err(|e| format!("Não foi possível remover {}: {e}", lnk.display()))?;
        }
        return Ok(());
    }

    let exe = std::env::current_exe().map_err(|e| format!("Executável não encontrado: {e}"))?;
    let command: Vec<u16> = wide(&format!("\"{}\"", exe.display()));
    let (key_name, name) = (wide(RUN), wide(NAME));
    unsafe {
        let mut key: HKEY = null_mut();
        let r = RegOpenKeyExW(HKEY_CURRENT_USER, key_name.as_ptr(), 0, KEY_SET_VALUE, &mut key);
        if r != ERROR_SUCCESS {
            return Err(format!("Não foi possível abrir a chave Run (erro {r})"));
        }
        let r = RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            command.as_ptr().cast(),
            (command.len() * 2) as u32,
        );
        RegCloseKey(key);
        if r != ERROR_SUCCESS {
            return Err(format!("Não foi possível gravar na chave Run (erro {r})"));
        }
    }
    // Uma desativação antiga pelo Gerenciador de Tarefas anularia a nova entrada.
    delete_value(APPROVED_RUN, NAME);
    Ok(())
}
