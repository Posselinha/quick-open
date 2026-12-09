//! Janela Win32 "layered" com transparência real por pixel (`UpdateLayeredWindow`).
//!
//! Pixels transparentes não aparecem e deixam o clique passar para o que está atrás.
//! O desenho vem de `App::draw` em software; aqui ficam a janela, o mouse e o arrasto.

use std::ffi::OsString;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, ReleaseDC,
    SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey,
    GetKeyState, VK_CONTROL, VK_ESCAPE, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MB_ICONWARNING, MB_OK, MF_CHECKED, MF_POPUP,
    MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MessageBoxW, SW_SHOWNORMAL, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL, DestroyIcon, HICON,
    RegisterWindowMessageW, SM_CXSMICON, SW_HIDE,
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, IDC_HAND, LoadCursorW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::app::{App, BubbleKind, ICON_SIZE, TRAY_ICON, Target, choose_layout, display_name, draw_tray_icon};
use crate::config::{self, Config, Loaded, is_workspace};
use crate::autostart;
use crate::launcher::Opener;
use crate::render::{Canvas, Fonts};
use crate::tray;

// Constantes que o windows-sys espalha por outros módulos.
const WM_MOUSELEAVE: u32 = 0x02A3;
const MK_LBUTTON: usize = 0x0001;
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;
const WM_APP_BLUR: u32 = WM_APP + 1;
const WM_APP_PICKED: u32 = WM_APP + 2;
const WM_APP_DPI: u32 = WM_APP + 3;
const WM_APP_MENU: u32 = WM_APP + 4;
const WM_APP_WARN: u32 = WM_APP + 5;
/// Comandos do menu do botão direito.
const MENU_AUTOSTART: u32 = 1;
const MENU_CONFIG: u32 = 2;
const MENU_QUIT: u32 = 3;
const MENU_REUSE: u32 = 4;
const MENU_VISIBLE: u32 = 5;
/// Comandos do menu do "…": abrir e remover a pasta `i` da lista do menu.
const MENU_OPEN: u32 = 100;
const MENU_REMOVE: u32 = 200;
const WM_APP_MORE: u32 = WM_APP + 6;
const WM_APP_ADD_MENU: u32 = WM_APP + 7;
/// Comandos do menu do botão direito no "+".
const MENU_ADD_FOLDER: u32 = 1;
const MENU_ADD_WORKSPACE: u32 = 2;
/// Cliques no ícone da bandeja (o evento do mouse vem no `lParam`).
const WM_APP_TRAY: u32 = WM_APP + 8;
/// Mensagem `TaskbarCreated`: o Explorer reiniciou e o ícone da bandeja sumiu.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// O que o seletor do "+" escolhe.
#[derive(Clone, Copy, PartialEq)]
enum PickKind {
    Folder,
    Workspace,
}
/// Atalhos globais: Ctrl+Alt+Shift. Sem o Shift, Ctrl+Alt é o AltGr nos teclados
/// ABNT2 e roubaria o "/" (AltGr+Q) e o ¹²³£¢ (AltGr+1…5) de todos os programas.
const HOTKEY_MODS: HOT_KEY_MODIFIERS = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
/// Id do atalho que abre e fecha o arco.
const HOTKEY_ARC: i32 = 10;
/// Id do atalho da primeira pasta; as outras seguem em sequência.
const HOTKEY_FOLDER: i32 = 1;
/// Pastas com atalho (Ctrl+Alt+Shift+1…9), na ordem do config.
const HOTKEY_FOLDERS: i32 = 9;
/// (id, tecla virtual): Ctrl+Alt+Shift+1…9 para as pastas e +Q para o arco.
const HOTKEYS: &[(i32, u32)] = &[
    (HOTKEY_FOLDER, b'1' as u32),
    (HOTKEY_FOLDER + 1, b'2' as u32),
    (HOTKEY_FOLDER + 2, b'3' as u32),
    (HOTKEY_FOLDER + 3, b'4' as u32),
    (HOTKEY_FOLDER + 4, b'5' as u32),
    (HOTKEY_FOLDER + 5, b'6' as u32),
    (HOTKEY_FOLDER + 6, b'7' as u32),
    (HOTKEY_FOLDER + 7, b'8' as u32),
    (HOTKEY_FOLDER + 8, b'9' as u32),
    (HOTKEY_ARC, b'Q' as u32),
];
/// Movimento mínimo (em pontos) para um clique virar arrasto.
const DRAG_THRESHOLD: f32 = 4.0;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Já existe outra cópia do widget rodando? Duas cópias sobrescreveriam o config.json
/// uma da outra (cada uma salva a própria lista de pastas).
pub fn already_running() -> bool {
    let name = wide("quick-open-single-instance");
    unsafe {
        // O handle fica aberto até o processo terminar, de propósito.
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    }
}

/// Arrasto em andamento: onde o cursor "pegou" a janela, em pontos lógicos a partir
/// do canto dela. Em pontos (e não pixels) para o cursor continuar no mesmo ponto do
/// círculo quando o arrasto passa para um monitor de outra escala.
struct Drag {
    grab: (f32, f32),
}

/// Canto da janela para o cursor ficar no ponto de pega, na escala atual.
fn drag_window_pos(cursor: (i32, i32), grab: (f32, f32), scale: f32) -> (i32, i32) {
    (
        cursor.0 - (grab.0 * scale).round() as i32,
        cursor.1 - (grab.1 * scale).round() as i32,
    )
}

fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

struct State {
    app: App,
    fonts: Fonts,
    hwnd: HWND,
    /// Pixels por ponto lógico (DPI / 96).
    scale: f32,
    /// Canto superior esquerdo da janela, em pixels de tela.
    pos: (i32, i32),
    /// Botão esquerdo pressionado: onde e sobre o quê.
    press: Option<((f32, f32), Option<Target>)>,
    drag: Option<Drag>,
    tracking_leave: bool,
    last_key: (Option<Target>, Option<usize>),
    picker: Option<Receiver<Option<PathBuf>>>,
    /// Data do config.json no último salvamento ou leitura. Outra data = edição à mão.
    config_mtime: Option<SystemTime>,
    /// Aviso para mostrar numa caixa de mensagem, fora de qualquer handler.
    pending_warning: Option<String>,
    /// Modo de teste (`QUICK_OPEN_EXPANDED`): o arco não recolhe ao perder o foco.
    keep_open: bool,
    /// Ícone da bandeja (destruído ao sair).
    tray_icon: HICON,
}

impl State {
    fn to_logical(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp & 0xFFFF) as u16 as i16 as f32;
        let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as f32;
        (x / self.scale, y / self.scale)
    }

    /// Desenha o estado atual e entrega à janela (tamanho e posição juntos).
    fn present(&mut self) {
        self.last_key = self.app.visual_key();
        let (lw, lh) = self.app.size();
        let w = (lw * self.scale).ceil() as i32;
        let h = (lh * self.scale).ceil() as i32;
        let Some(mut canvas) = Canvas::new(w as u32, h as u32, self.scale) else { return };
        self.app.draw(&mut canvas, &self.fonts);
        let (cw, ch) = canvas.size();
        let (w, h) = (cw as i32, ch as i32);
        let bgra = canvas.to_bgra();

        unsafe {
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // de cima para baixo
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let dib = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !dib.is_null() && !bits.is_null() {
                copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
                let old = SelectObject(mem, dib);
                let dst = POINT { x: self.pos.0, y: self.pos.1 };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(self.hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
                DeleteObject(dib);
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
        }
    }

    fn redraw_if_changed(&mut self) {
        if self.app.visual_key() != self.last_key {
            self.present();
        }
    }

    /// Deslocamento, em pixels, do canto do ícone dentro da janela atual.
    fn icon_offset_px(&self) -> (i32, i32) {
        let (x, y) = self.app.icon_offset();
        ((x * self.scale).round() as i32, (y * self.scale).round() as i32)
    }

    /// Canto superior esquerdo do ícone (o círculo grande) na tela, em pixels.
    fn icon_pos(&self) -> (i32, i32) {
        let off = self.icon_offset_px();
        (self.pos.0 + off.0, self.pos.1 + off.1)
    }

    fn set_icon_pos(&mut self, icon: (i32, i32)) {
        let off = self.icon_offset_px();
        self.pos = (icon.0 - off.0, icon.1 - off.1);
    }

    /// Área de trabalho (sem a barra de tarefas) do monitor mais próximo do ícone.
    fn work_area(&self, icon: (i32, i32)) -> Option<RECT> {
        let size = (ICON_SIZE * self.scale).ceil() as i32;
        let rect = RECT { left: icon.0, top: icon.1, right: icon.0 + size, bottom: icon.1 + size };
        unsafe {
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
            (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcWork)
        }
    }

    /// Escolhe o lado e o giro do arco para o espaço disponível e reposiciona a
    /// janela expandida de modo que o círculo grande fique onde o ícone está.
    fn relayout(&mut self, icon: (i32, i32)) {
        let s = self.scale;
        if let Some(work) = self.work_area(icon) {
            let center = (
                icon.0 as f32 / s + ICON_SIZE / 2.0,
                icon.1 as f32 / s + ICON_SIZE / 2.0,
            );
            let work_l = (
                work.left as f32 / s,
                work.top as f32 / s,
                work.right as f32 / s,
                work.bottom as f32 / s,
            );
            self.app.layout = choose_layout(self.app.bubble_count(), center, work_l);
            self.set_icon_pos(icon);
            self.app.layout.visible_x = (
                (work.left - self.pos.0) as f32 / s,
                (work.right - self.pos.0) as f32 / s,
            );
        } else {
            self.set_icon_pos(icon);
        }
    }

    fn set_expanded(&mut self, expanded: bool) {
        if self.app.expanded == expanded {
            return;
        }
        if expanded {
            // Pega cores, ícones e pastas editados à mão desde a última vez.
            self.reload_config_if_changed();
        }
        let icon = self.icon_pos();
        self.app.expanded = expanded;
        if expanded {
            self.relayout(icon);
        } else {
            self.set_icon_pos(icon);
        }
        self.present();
        self.sync_visibility();
        if expanded {
            unsafe { SetForegroundWindow(self.hwnd) };
        }
    }

    /// Mostra a janela, a não ser que o widget esteja escondido pela bandeja. Escondido,
    /// ele ainda aparece enquanto o arco está aberto (por um atalho ou um erro).
    fn sync_visibility(&self) {
        let show = !self.app.config.hidden || self.app.expanded;
        unsafe { ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
    }

    /// Esconde ou mostra o widget (ícone da bandeja ou menu) e grava a escolha.
    fn set_hidden(&mut self, hidden: bool) {
        // Uma edição à mão no config.json não pode ser apagada.
        self.reload_config_if_changed();
        if hidden {
            self.app.reorder = None;
            self.set_expanded(false);
        }
        self.app.config.hidden = hidden;
        self.save_config();
        self.sync_visibility();
    }

    /// Põe o ícone na bandeja (ao abrir e quando o Explorer reinicia).
    fn add_tray_icon(&self) {
        if !tray::add(self.hwnd, self.tray_icon, WM_APP_TRAY, "Quick Open") {
            eprintln!("não foi possível pôr o ícone na bandeja");
        }
    }

    /// Recalcula o arco depois de adicionar ou remover uma pasta (muda a quantidade).
    fn refresh_arc(&mut self) {
        if self.app.expanded {
            let icon = self.icon_pos();
            self.relayout(icon);
        }
        self.present();
    }

    /// Traz o ícone de volta para a tela se a posição o deixou fora dela, total ou
    /// parcialmente (monitor desconectado, resolução ou escala alterada).
    /// O ícone vai para a borda mais próxima da área de trabalho do monitor mais perto.
    fn ensure_visible(&mut self) {
        let icon = self.icon_pos();
        let Some(work) = self.work_area(icon) else { return };
        let size = (ICON_SIZE * self.scale).ceil() as i32;
        let fixed = clamp_into(icon, (size, size), (work.left, work.top, work.right, work.bottom));
        if fixed != icon {
            if self.app.expanded {
                self.relayout(fixed);
            } else {
                self.set_icon_pos(fixed);
            }
            self.present();
            self.save_position();
        }
    }

    /// Grava o config.json e anota a data dele, para reconhecer o próprio salvamento.
    fn save_config(&mut self) {
        self.app.config.save();
        self.config_mtime = config::modified();
    }

    /// Lê o config.json de novo se ele mudou desde o último salvamento, ou seja, se
    /// alguém o editou à mão. Inválido: mantém o que está em memória e avisa.
    fn reload_config_if_changed(&mut self) {
        let now = config::modified();
        if now.is_none() || now == self.config_mtime {
            return;
        }
        self.config_mtime = now;
        match Config::read() {
            Loaded::Ok(cfg) => {
                self.app.config = cfg;
                let folders = &self.app.config.folders;
                self.app.errors.retain(|p, _| folders.iter().any(|f| &f.path == p));
            }
            Loaded::Invalid { backup } => {
                self.pending_warning = Some(config::invalid_message(backup.as_deref(), true));
                unsafe { PostMessageW(self.hwnd, WM_APP_WARN, 0, 0) };
            }
            Loaded::Missing => {}
        }
    }

    /// Salva a posição do ícone (sempre a do modo mínimo), em pixels da tela.
    fn save_position(&mut self) {
        // Uma edição à mão no config.json não pode ser apagada por este salvamento.
        self.reload_config_if_changed();
        let icon = self.icon_pos();
        self.app.config.set_icon_pos_px(icon);
        self.save_config();
    }

    fn on_mouse_move(&mut self, p: (f32, f32), left_down: bool) {
        if !self.tracking_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe { TrackMouseEvent(&mut tme) };
            self.tracking_leave = true;
        }

        if let Some(drag) = &self.drag {
            if !left_down {
                self.end_drag();
                return;
            }
            self.pos = drag_window_pos(cursor_pos(), drag.grab, self.scale);
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    self.pos.0,
                    self.pos.1,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            return;
        }

        self.app.hover = Some(p);

        if self.app.reorder.is_some() {
            if left_down {
                self.app.move_reorder(p);
                self.present();
            } else {
                // O "soltar" se perdeu: termina como se tivesse soltado aqui.
                self.end_reorder(true);
            }
            return;
        }

        if let Some((start, Some(target))) = self.press
            && left_down
            && ((p.0 - start.0).powi(2) + (p.1 - start.1).powi(2)).sqrt() > DRAG_THRESHOLD
        {
            match target {
                Target::Big => {
                    let cursor = cursor_pos();
                    let grab = (
                        (cursor.0 - self.pos.0) as f32 / self.scale,
                        (cursor.1 - self.pos.1) as f32 / self.scale,
                    );
                    self.drag = Some(Drag { grab });
                    self.press = None;
                }
                Target::Bubble(i) => {
                    if self.app.start_reorder(i, start) {
                        self.press = None;
                        self.app.move_reorder(p);
                        self.present();
                        return;
                    }
                }
                Target::Badge(_) => {}
            }
        }
        self.redraw_if_changed();
    }

    /// Termina a reordenação: grava a nova ordem (`commit`) ou volta como estava.
    fn end_reorder(&mut self, commit: bool) {
        if commit {
            if self.app.finish_reorder() {
                self.save_config();
            }
        } else {
            self.app.reorder = None;
        }
        self.present();
    }

    fn end_drag(&mut self) {
        self.drag = None;
        if self.app.expanded {
            // O arco pode ter ido para perto de outra borda: recalcula lado e giro.
            let icon = self.icon_pos();
            self.relayout(icon);
            self.present();
        }
        self.save_position();
    }

    /// A escala mudou (o widget foi para um monitor com outro DPI, ou a escala do
    /// Windows foi alterada). Mantém o ícone no lugar, ou sob o cursor se estiver
    /// sendo arrastado, e redesenha no tamanho novo.
    fn on_dpi_changed(&mut self, dpi: u32) {
        let icon = self.icon_pos();
        self.scale = dpi as f32 / 96.0;
        if let Some(drag) = &self.drag {
            self.pos = drag_window_pos(cursor_pos(), drag.grab, self.scale);
        } else if self.app.expanded {
            self.relayout(icon);
        } else {
            self.set_icon_pos(icon);
        }
        self.present();
    }

    fn on_left_down(&mut self, p: (f32, f32)) {
        unsafe { SetCapture(self.hwnd) };
        self.press = Some((p, self.app.hit(p)));
    }

    /// `opener`: com o que abrir uma pasta clicada (Shift: Explorer, Ctrl: terminal).
    fn on_left_up(&mut self, p: (f32, f32), opener: Opener) {
        unsafe { ReleaseCapture() };
        if self.drag.is_some() {
            self.end_drag();
            return;
        }
        if self.app.reorder.is_some() {
            self.end_reorder(true);
            return;
        }
        let Some((_, pressed)) = self.press.take() else { return };
        let target = self.app.hit(p);
        if target.is_some() && target == pressed {
            self.activate(target.unwrap(), opener);
        }
    }

    /// Abre a pasta `idx` no VS Code, no Explorer ou num terminal. Deu certo: recolhe
    /// o arco. Deu erro: marca a bolinha de vermelho e abre o arco, para o erro
    /// aparecer (útil no atalho).
    fn open_folder(&mut self, idx: usize, opener: Opener) {
        let Some(folder) = self.app.config.folders.get(idx).map(|f| f.path.clone()) else { return };
        match opener.open(&folder, self.app.config.reuse_window) {
            Ok(()) => {
                self.app.errors.remove(&folder);
                self.set_expanded(false);
            }
            Err(e) => {
                self.app.errors.insert(folder, e);
                if self.app.expanded {
                    self.present();
                } else {
                    self.set_expanded(true);
                }
            }
        }
    }

    /// Atalho global pressionado (ids em `HOTKEYS`).
    fn on_hotkey(&mut self, id: i32) {
        if self.drag.is_some() || self.app.reorder.is_some() {
            return;
        }
        self.reload_config_if_changed();
        if id == HOTKEY_ARC {
            let expand = !self.app.expanded;
            self.set_expanded(expand);
        } else if (HOTKEY_FOLDER..HOTKEY_FOLDER + HOTKEY_FOLDERS).contains(&id) {
            self.open_folder((id - HOTKEY_FOLDER) as usize, Opener::VsCode);
        }
    }

    fn activate(&mut self, target: Target, opener: Opener) {
        match target {
            Target::Big => {
                let expand = !self.app.expanded;
                self.set_expanded(expand);
            }
            Target::Bubble(i) => match self.app.bubble_kind(i) {
                Some(BubbleKind::Folder(idx)) => self.open_folder(idx, opener),
                Some(BubbleKind::Add) => self.start_picking(PickKind::Folder),
                // O menu roda um loop modal: abre depois, fora deste handler.
                Some(BubbleKind::More) => unsafe {
                    PostMessageW(self.hwnd, WM_APP_MORE, 0, 0);
                },
                None => {}
            },
            Target::Badge(i) => {
                if let Some(BubbleKind::Folder(idx)) = self.app.bubble_kind(i) {
                    self.remove_folder(idx);
                }
            }
        }
    }

    fn remove_folder(&mut self, idx: usize) {
        if idx >= self.app.config.folders.len() {
            return;
        }
        let removed = self.app.config.folders.remove(idx);
        self.app.errors.remove(&removed.path);
        self.save_config();
        self.refresh_arc();
    }

    /// Itens do menu do "…": nome da pasta, o erro (se houver) e o atalho dela.
    fn more_items(&self) -> Vec<MoreItem> {
        self.app
            .overflow()
            .map(|idx| {
                let path = self.app.config.folders[idx].path.clone();
                let mut text = menu_escape(&display_name(&path));
                if let Some(e) = self.app.errors.get(&path) {
                    text += &format!(" ({})", menu_escape(e));
                }
                if (idx as i32) < HOTKEY_FOLDERS {
                    // O tab (\t) alinha o atalho à direita, como nos menus do Windows.
                    text += &format!("\tCtrl+Alt+Shift+{}", idx + 1);
                }
                MoreItem { path, text }
            })
            .collect()
    }

    fn start_picking(&mut self, kind: PickKind) {
        if self.app.picking {
            return;
        }
        self.app.picking = true;
        let (tx, rx) = mpsc::channel();
        self.picker = Some(rx);
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            let folder = match kind {
                PickKind::Folder => rfd::FileDialog::new()
                    .set_title("Escolha uma pasta para o Quick Open")
                    .pick_folder(),
                PickKind::Workspace => rfd::FileDialog::new()
                    .set_title("Escolha um workspace do VS Code para o Quick Open")
                    .add_filter("Workspace do VS Code", &["code-workspace"])
                    .pick_file(),
            };
            let _ = tx.send(folder);
            unsafe { PostMessageW(hwnd as HWND, WM_APP_PICKED, 0, 0) };
        });
        self.present();
    }

    fn on_picked(&mut self) {
        if let Some(rx) = self.picker.take()
            && let Ok(Some(folder)) = rx.try_recv()
            && self.app.config.add_folder(folder)
        {
            self.save_config();
        }
        self.app.picking = false;
        self.refresh_arc();
        unsafe { SetForegroundWindow(self.hwnd) };
    }

    /// Pastas soltas do Explorer no widget. Arquivos são ignorados, assim como
    /// pastas repetidas ou além do limite. Se algo entrou, o arco abre para mostrar.
    fn on_dropped(&mut self, paths: Vec<PathBuf>) {
        self.reload_config_if_changed();
        let mut added = false;
        let accepted = |p: &PathBuf| p.is_dir() || (p.is_file() && is_workspace(p));
        for path in paths.into_iter().filter(accepted) {
            if self.app.config.add_folder(path) {
                added = true;
            }
        }
        if !added {
            return;
        }
        self.save_config();
        // Só expande se conseguir o foco; sem ele, a perda de foco nunca chegaria
        // e o arco ficaria aberto.
        if !self.app.expanded && unsafe { SetForegroundWindow(self.hwnd) } != 0 {
            self.set_expanded(true);
        } else {
            self.refresh_arc();
        }
    }

    fn on_right_up(&mut self, p: (f32, f32)) {
        if self.drag.is_some() || self.app.reorder.is_some() {
            return;
        }
        // Os menus rodam um loop modal que despacha outras mensagens: abrem depois,
        // fora deste handler e sem o estado emprestado.
        let msg = match self.app.hit(p) {
            Some(Target::Big) => WM_APP_MENU,
            Some(Target::Bubble(i)) if self.app.bubble_kind(i) == Some(BubbleKind::Add) && !self.app.picking => {
                WM_APP_ADD_MENU
            }
            _ => return,
        };
        unsafe { PostMessageW(self.hwnd, msg, 0, 0) };
    }

    fn quit(&mut self) {
        self.save_position();
        unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Mostra o menu do botão direito no cursor e devolve o comando escolhido (0 = nenhum).
/// Não toca no estado: durante o menu, outras mensagens podem chegar ao `wndproc`.
/// `hidden`: o widget está escondido (o primeiro item vira "Mostrar o widget").
fn track_menu(hwnd: HWND, hidden: bool, autostart_on: bool, reuse_on: bool) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let visible = wide(if hidden { "Mostrar o widget" } else { "Esconder o widget" });
        let reuse = wide("Reusar a janela do VS Code");
        let autostart = wide("Iniciar com o Windows");
        let config = wide("Abrir config.json");
        let quit = wide("Sair");
        AppendMenuW(menu, MF_STRING, MENU_VISIBLE as usize, visible.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING | check(reuse_on), MENU_REUSE as usize, reuse.as_ptr());
        AppendMenuW(menu, MF_STRING | check(autostart_on), MENU_AUTOSTART as usize, autostart.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_CONFIG as usize, config.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, quit.as_ptr());
        popup_at_cursor(hwnd, menu)
    }
}

/// Menu do botão direito no "+": adicionar pasta ou workspace. Não toca no estado.
fn track_add_menu(hwnd: HWND) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let folder = wide("Adicionar pasta…");
        let workspace = wide("Adicionar workspace (.code-workspace)…");
        AppendMenuW(menu, MF_STRING, MENU_ADD_FOLDER as usize, folder.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_ADD_WORKSPACE as usize, workspace.as_ptr());
        popup_at_cursor(hwnd, menu)
    }
}

/// Uma pasta do menu do "…": caminho (para achá-la de novo depois do menu) e texto.
struct MoreItem {
    path: PathBuf,
    text: String,
}

/// Mostra o menu do "…" com as pastas que não cabem no arco: clicar abre, e o
/// submenu "Remover" tira da lista. Devolve `MENU_OPEN + i` ou `MENU_REMOVE + i`
/// (`i` = posição em `items`), ou 0. Como `track_menu`, não toca no estado.
fn track_more_menu(hwnd: HWND, items: &[MoreItem]) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        let remove = CreatePopupMenu();
        if menu.is_null() || remove.is_null() {
            return 0;
        }
        // As strings precisam viver até o menu fechar.
        let texts: Vec<Vec<u16>> = items.iter().map(|it| wide(&it.text)).collect();
        let names: Vec<Vec<u16>> =
            items.iter().map(|it| wide(&menu_escape(&display_name(&it.path)))).collect();
        for (i, (text, name)) in texts.iter().zip(&names).enumerate() {
            AppendMenuW(menu, MF_STRING, (MENU_OPEN + i as u32) as usize, text.as_ptr());
            AppendMenuW(remove, MF_STRING, (MENU_REMOVE + i as u32) as usize, name.as_ptr());
        }
        let remove_label = wide("Remover");
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_POPUP, remove as usize, remove_label.as_ptr());
        popup_at_cursor(hwnd, menu)
    }
}

/// Mostra o menu no cursor, espera a escolha e o destrói (com os submenus).
unsafe fn popup_at_cursor(hwnd: HWND, menu: HMENU) -> u32 {
    unsafe {
        // Sem isso o menu não fecha ao clicar fora (comportamento documentado do Windows).
        SetForegroundWindow(hwnd);
        let (x, y) = cursor_pos();
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd as u32
    }
}

/// No texto de menu, "&" marca a tecla de atalho; "&&" mostra o "&".
fn menu_escape(s: &str) -> String {
    s.replace('&', "&&")
}

fn show_error(hwnd: HWND, text: &str) {
    let (text, title) = (wide(text), wide("Quick Open"));
    unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// Abre o config.json no programa associado a `.json`.
fn open_config(hwnd: HWND, path: &Path) {
    let (verb, file) = (wide("open"), wide(&path.to_string_lossy()));
    let r = unsafe { ShellExecuteW(hwnd, verb.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Valores até 32 indicam erro.
    if r as isize <= 32 {
        show_error(hwnd, &format!("Não foi possível abrir {}", path.display()));
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_DESTROY {
            tray::remove(hwnd);
            for &(id, _) in HOTKEYS {
                UnregisterHotKey(hwnd, id);
            }
            PostQuitMessage(0);
            return 0;
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
            (*ptr).add_tray_icon();
            return 0;
        }
        // Só acessamos o estado nas mensagens abaixo; as mensagens enviadas de forma
        // síncrona durante elas (posição, captura, ativação) vão direto ao DefWindowProc.
        match msg {
            WM_MOUSEMOVE => {
                let s = &mut *ptr;
                let p = s.to_logical(lp);
                s.on_mouse_move(p, wp & MK_LBUTTON != 0);
                0
            }
            WM_LBUTTONDOWN => {
                let s = &mut *ptr;
                let p = s.to_logical(lp);
                s.on_left_down(p);
                0
            }
            WM_LBUTTONUP => {
                let s = &mut *ptr;
                let p = s.to_logical(lp);
                let opener = Opener::from_modifiers(wp & MK_SHIFT != 0, wp & MK_CONTROL != 0);
                s.on_left_up(p, opener);
                0
            }
            WM_RBUTTONUP => {
                let s = &mut *ptr;
                let p = s.to_logical(lp);
                s.on_right_up(p);
                0
            }
            WM_MOUSELEAVE => {
                let s = &mut *ptr;
                s.tracking_leave = false;
                if s.drag.is_none() {
                    s.app.hover = None;
                    s.redraw_if_changed();
                }
                0
            }
            WM_ACTIVATE => {
                if (wp & 0xFFFF) as u32 == WA_INACTIVE {
                    // Tratado depois, fora de qualquer outro handler.
                    PostMessageW(hwnd, WM_APP_BLUR, 0, 0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_KEYDOWN if wp as u32 == VK_ESCAPE as u32 => {
                // Esc cancela a reordenação em andamento.
                let s = &mut *ptr;
                if s.app.reorder.is_some() {
                    ReleaseCapture();
                    s.end_reorder(false);
                }
                0
            }
            WM_APP_BLUR => {
                let s = &mut *ptr;
                // Perdeu o foco no meio de uma reordenação: volta como estava.
                let was_reordering = s.app.reorder.take().is_some();
                if s.app.expanded && !s.app.picking && s.drag.is_none() && !s.keep_open {
                    s.set_expanded(false);
                } else if was_reordering {
                    s.present();
                }
                0
            }
            WM_APP_MENU => {
                let autostart_on = autostart::is_enabled();
                let reuse_on = (*ptr).app.config.reuse_window;
                let hidden = (*ptr).app.config.hidden;
                // Nenhuma referência ao estado vive durante o menu nem as caixas de erro.
                match track_menu(hwnd, hidden, autostart_on, reuse_on) {
                    MENU_QUIT => (*ptr).quit(),
                    MENU_VISIBLE => (*ptr).set_hidden(!hidden),
                    MENU_REUSE => {
                        let s = &mut *ptr;
                        // Uma edição à mão no config.json não pode ser apagada.
                        s.reload_config_if_changed();
                        s.app.config.reuse_window = !reuse_on;
                        s.save_config();
                        s.present();
                    }
                    MENU_AUTOSTART => {
                        if let Err(e) = autostart::set(!autostart_on) {
                            show_error(hwnd, &e);
                        }
                    }
                    MENU_CONFIG => match config::config_path() {
                        Some(path) => {
                            if !path.exists() {
                                (*ptr).save_config();
                            }
                            open_config(hwnd, &path);
                        }
                        None => show_error(hwnd, "Pasta de configuração não encontrada"),
                    },
                    _ => {}
                }
                0
            }
            WM_APP_TRAY => {
                match (lp as u32) & 0xFFFF {
                    WM_LBUTTONUP => {
                        let s = &mut *ptr;
                        if s.drag.is_none() && !s.app.picking {
                            let hidden = s.app.config.hidden;
                            s.set_hidden(!hidden);
                        }
                    }
                    // O menu roda um loop modal: abre depois, fora deste handler.
                    WM_RBUTTONUP => {
                        PostMessageW(hwnd, WM_APP_MENU, 0, 0);
                    }
                    _ => {}
                }
                0
            }
            WM_APP_ADD_MENU => {
                let kind = match track_add_menu(hwnd) {
                    MENU_ADD_FOLDER => PickKind::Folder,
                    MENU_ADD_WORKSPACE => PickKind::Workspace,
                    _ => return 0,
                };
                (*ptr).start_picking(kind);
                0
            }
            WM_APP_MORE => {
                let items = (*ptr).more_items();
                // Nenhuma referência ao estado vive durante o menu.
                let cmd = track_more_menu(hwnd, &items);
                let pick = |base: u32| {
                    cmd.checked_sub(base).and_then(|i| items.get(i as usize))
                };
                // Acha a pasta pelo caminho: a lista pode ter mudado com o menu aberto.
                let s = &mut *ptr;
                let index_of = |s: &State, it: &MoreItem| s.app.config.folders.iter().position(|f| f.path == it.path);
                if let Some(it) = pick(MENU_REMOVE) {
                    if let Some(idx) = index_of(s, it) {
                        s.remove_folder(idx);
                    }
                } else if let Some(it) = pick(MENU_OPEN) {
                    if let Some(idx) = index_of(s, it) {
                        // Shift ou Ctrl no clique do menu valem como no arco.
                        let opener = Opener::from_modifiers(
                            GetKeyState(VK_SHIFT as i32) < 0,
                            GetKeyState(VK_CONTROL as i32) < 0,
                        );
                        s.open_folder(idx, opener);
                    }
                }
                0
            }
            WM_APP_WARN => {
                // A caixa de mensagem roda um loop modal: o estado não fica emprestado.
                if let Some(text) = (*ptr).pending_warning.take() {
                    show_error(hwnd, &text);
                }
                0
            }
            WM_HOTKEY => {
                (*ptr).on_hotkey(wp as i32);
                0
            }
            WM_DROPFILES => {
                let paths = dropped_paths(wp as HDROP);
                (*ptr).on_dropped(paths);
                0
            }
            WM_APP_PICKED => {
                (*ptr).on_picked();
                0
            }
            WM_DISPLAYCHANGE => {
                (*ptr).ensure_visible();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_DPICHANGED => {
                // Chega de forma síncrona durante o SetWindowPos do arrasto, com o
                // estado em uso: trata depois.
                PostMessageW(hwnd, WM_APP_DPI, wp & 0xFFFF, 0);
                0
            }
            WM_APP_DPI => {
                (*ptr).on_dpi_changed(wp as u32);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// `warning`: aviso para mostrar logo ao abrir (config.json inválido).
pub fn run(app: App, warning: Option<String>) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinstance = GetModuleHandleW(null());
        let class = wide("QuickOpenWidget");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinstance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
        RegisterClassW(&wc);

        let sys_scale = GetDpiForSystem() as f32 / 96.0;
        let pos = app.config.icon_pos_px(sys_scale).unwrap_or((100, 100));

        let title = wide("Quick Open");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            pos.0,
            pos.1,
            1,
            1,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        // Aceita pastas arrastadas do Explorer (WM_DROPFILES).
        DragAcceptFiles(hwnd, 1);
        // Atalhos globais. Se outro programa já usa uma combinação, ela fica sem
        // efeito aqui e as outras continuam valendo.
        for &(id, vk) in HOTKEYS {
            if RegisterHotKey(hwnd, id, HOTKEY_MODS, vk) == 0 {
                eprintln!("atalho Ctrl+Alt+Shift+{} indisponível", char::from_u32(vk).unwrap_or('?'));
            }
        }

        // Ícone da bandeja no tamanho pequeno do sistema (16 px a 100%, 20 a 125%).
        let tray_px = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16);
        let fonts = Fonts::load();
        let tray_icon = match Canvas::new(tray_px as u32, tray_px as u32, tray_px as f32 / TRAY_ICON) {
            Some(mut canvas) => {
                draw_tray_icon(&mut canvas, &fonts);
                tray::icon_from_bgra(&canvas.to_bgra_straight(), tray_px)
            }
            None => null_mut(),
        };
        let taskbar_created = wide("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(taskbar_created.as_ptr()), Ordering::Relaxed);

        let state = Box::new(State {
            app,
            fonts,
            hwnd,
            scale: GetDpiForWindow(hwnd) as f32 / 96.0,
            pos,
            press: None,
            drag: None,
            tracking_leave: false,
            last_key: (None, None),
            picker: None,
            config_mtime: config::modified(),
            pending_warning: warning,
            keep_open: std::env::var_os("QUICK_OPEN_EXPANDED").is_some(),
            tray_icon,
        });
        let ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        (*ptr).ensure_visible();
        (*ptr).present();
        // Para testes e capturas de tela: abre já com o arco expandido.
        if (*ptr).keep_open {
            (*ptr).set_expanded(true);
        }
        (*ptr).sync_visibility();
        (*ptr).add_tray_icon();
        if (*ptr).pending_warning.is_some() {
            PostMessageW(hwnd, WM_APP_WARN, 0, 0);
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let state = Box::from_raw(ptr);
        if !state.tray_icon.is_null() {
            DestroyIcon(state.tray_icon);
        }
    }
}

/// Caminhos de um `WM_DROPFILES`. Libera o `HDROP` no fim.
fn dropped_paths(hdrop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, null_mut(), 0);
            let mut buf = vec![0u16; len as usize + 1];
            let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
            if got > 0 {
                paths.push(PathBuf::from(OsString::from_wide(&buf[..got as usize])));
            }
        }
        DragFinish(hdrop);
        paths
    }
}

/// Posição que mantém um retângulo de tamanho `size` inteiro dentro de `area`
/// (left, top, right, bottom), movendo o mínimo possível.
fn clamp_into(pos: (i32, i32), size: (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32) {
    let x = pos.0.min(area.2 - size.0).max(area.0);
    let y = pos.1.min(area.3 - size.1).max(area.1);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::{clamp_into, drag_window_pos};

    #[test]
    fn arrasto_mantem_o_ponto_de_pega_ao_mudar_de_escala() {
        // Pegou a 125% com o cursor 35 px dentro (28 pt = centro do ícone).
        let grab = (28.0, 28.0);
        assert_eq!(drag_window_pos((1000, 500), grab, 1.25), (965, 465));
        // Passou para um monitor a 150%: o cursor continua no centro (42 px dentro).
        assert_eq!(drag_window_pos((2100, 500), grab, 1.5), (2058, 458));
        // E a 100%, num monitor à esquerda (coordenadas negativas).
        assert_eq!(drag_window_pos((-300, 200), grab, 1.0), (-328, 172));
    }

    const AREA: (i32, i32, i32, i32) = (0, 0, 1920, 1040);
    const SIZE: (i32, i32) = (70, 70);

    #[test]
    fn dentro_da_area_nao_muda() {
        assert_eq!(clamp_into((300, 200), SIZE, AREA), (300, 200));
        assert_eq!(clamp_into((0, 0), SIZE, AREA), (0, 0));
        assert_eq!(clamp_into((1850, 970), SIZE, AREA), (1850, 970));
    }

    #[test]
    fn fora_a_esquerda_e_acima_vai_para_o_canto() {
        assert_eq!(clamp_into((-5000, -5000), SIZE, AREA), (0, 0));
    }

    #[test]
    fn fora_a_direita_e_abaixo_encosta_na_borda() {
        assert_eq!(clamp_into((4000, 3000), SIZE, AREA), (1850, 970));
    }

    #[test]
    fn parcialmente_fora_entra_so_o_necessario() {
        assert_eq!(clamp_into((1900, 500), SIZE, AREA), (1850, 500));
        assert_eq!(clamp_into((500, -20), SIZE, AREA), (500, 0));
    }

    #[test]
    fn monitor_a_esquerda_com_coordenadas_negativas() {
        let left_monitor = (-1920, 0, 0, 1040);
        assert_eq!(clamp_into((-1000, 300), SIZE, left_monitor), (-1000, 300));
        assert_eq!(clamp_into((-30, 300), SIZE, left_monitor), (-70, 300));
    }
}
