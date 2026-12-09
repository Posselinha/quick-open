use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Localiza o executável de linha de comando do VS Code.
fn code_command() -> PathBuf {
    #[cfg(windows)]
    {
        // Instalação padrão por usuário, caso `code` não esteja no PATH.
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local).join(r"Programs\Microsoft VS Code\bin\code.cmd");
            if p.exists() {
                return p;
            }
        }
        PathBuf::from("code.cmd")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("code")
    }
}


/// Com o que abrir uma pasta: clique normal, Shift+clique ou Ctrl+clique.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Opener {
    VsCode,
    Explorer,
    Terminal,
}

impl Opener {
    /// Ctrl ganha de Shift quando os dois estão pressionados.
    pub fn from_modifiers(shift: bool, ctrl: bool) -> Self {
        match (shift, ctrl) {
            (_, true) => Opener::Terminal,
            (true, false) => Opener::Explorer,
            (false, false) => Opener::VsCode,
        }
    }

    pub fn open(self, folder: &Path) -> Result<(), String> {
        match self {
            Opener::VsCode => open_in_vscode(folder),
            Opener::Explorer => open_in_explorer(folder),
            Opener::Terminal => open_terminal(folder),
        }
    }
}

fn check_dir(folder: &Path) -> Result<(), String> {
    if folder.is_dir() { Ok(()) } else { Err("A pasta não existe mais".into()) }
}

/// Abre a pasta numa janela do Explorer.
pub fn open_in_explorer(folder: &Path) -> Result<(), String> {
    check_dir(folder)?;
    Command::new("explorer.exe")
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Não foi possível abrir o Explorer: {e}"))
}

/// Abre um terminal na pasta: o Windows Terminal (`wt -d .`), se estiver instalado,
/// ou o PowerShell numa janela própria.
///
/// Vai pelo `ShellExecuteW` com a pasta como diretório inicial, e não pelo `Command`:
/// assim o terminal ganha um console próprio em vez de herdar os handles do processo
/// pai, e o caminho não passa por regras de aspas.
pub fn open_terminal(folder: &Path) -> Result<(), String> {
    check_dir(folder)?;
    if shell_execute("wt.exe", "-d .", folder).is_ok() {
        return Ok(());
    }
    shell_execute("powershell.exe", "-NoExit", folder)
        .map_err(|code| format!("Não foi possível abrir o terminal (erro {code})"))
}

/// Abre `file` com `params`, começando em `dir`, sem caixa de erro do Windows
/// (`SEE_MASK_FLAG_NO_UI`). Erro: o código do sistema, como 2 para não encontrado.
fn shell_execute(file: &str, params: &str, dir: &Path) -> Result<(), u32> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, params) = (wide("open"), wide(file), wide(params));
    let dir = wide(&dir.to_string_lossy());
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.lpDirectory = dir.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) != 0 { Ok(()) } else { Err(GetLastError()) }
    }
}

/// Abre a pasta em uma nova janela do VS Code.
pub fn open_in_vscode(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err("A pasta não existe mais".into());
    }
    let mut cmd = Command::new(code_command());
    cmd.arg("-n").arg(folder);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Não foi possível iniciar o VS Code: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modificadores_escolhem_o_programa() {
        assert_eq!(Opener::from_modifiers(false, false), Opener::VsCode);
        assert_eq!(Opener::from_modifiers(true, false), Opener::Explorer);
        assert_eq!(Opener::from_modifiers(false, true), Opener::Terminal);
        assert_eq!(Opener::from_modifiers(true, true), Opener::Terminal);
    }

    #[test]
    fn pasta_inexistente_da_erro_sem_abrir_nada() {
        let p = Path::new(r"C:\nao\existe\quick-open-teste");
        for o in [Opener::VsCode, Opener::Explorer, Opener::Terminal] {
            assert_eq!(o.open(p), Err("A pasta não existe mais".into()));
        }
    }

    /// Abre uma janela de terminal de verdade: `cargo test -- --ignored abre_terminal`.
    #[test]
    #[ignore]
    fn abre_terminal() {
        open_terminal(&std::env::temp_dir()).unwrap();
    }
}
