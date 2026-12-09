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
